use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Mutex;
use std::time::Duration;

use chrono::{Duration as ChronoDuration, Utc};
use tempfile::tempdir;
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

use aethercore_lib::application::backup_service::{run_hot_backup_protocol, HotBackupConsole};
use aethercore_lib::application::staging_service::{
    apply_all_staged_operations, queue_or_apply_file_install, queue_or_apply_remove,
    queue_or_apply_toggle,
};
use aethercore_lib::domain::backup::{BackupFormat, BackupRecord, BackupTrigger};
use aethercore_lib::domain::error::{DomainError, DomainResult};
use aethercore_lib::domain::ports::{ServerRepository, StagingRepository};
use aethercore_lib::domain::security::{
    sanitize_console_command, sanitize_relative_path, sanitize_slug, validate_port,
};
use aethercore_lib::domain::server::{
    CrossPlayConfig, JvmPreset, PerformanceConfig, ServerEngine, ServerInstance,
};
use aethercore_lib::domain::telemetry::ClientPlatform;
use aethercore_lib::infrastructure::backup::archiver::{
    create_backup_archive, extract_archive_safely,
};
use aethercore_lib::infrastructure::backup::retention::select_backups_to_prune;
use aethercore_lib::infrastructure::crossplay::config_patcher::{
    patch_floodgate_yaml, patch_geyser_yaml, patch_paper_global_yaml, patch_properties_content,
};
use aethercore_lib::infrastructure::process::jvm_flags::build_jvm_flags;
use aethercore_lib::infrastructure::storage::sqlite_repo::SqliteRepository;
use aethercore_lib::infrastructure::telemetry::log_parser::{parse_log_signal, ParsedLogSignal};

struct MockHotConsole {
    commands: Mutex<Vec<String>>,
    waited_flush: Mutex<bool>,
}

impl MockHotConsole {
    fn new() -> Self {
        Self {
            commands: Mutex::new(Vec::new()),
            waited_flush: Mutex::new(false),
        }
    }

    fn recorded(&self) -> Vec<String> {
        self.commands.lock().unwrap().clone()
    }
}

impl HotBackupConsole for MockHotConsole {
    fn send_blocking_command(&self, cmd: &str) -> DomainResult<()> {
        self.commands.lock().unwrap().push(cmd.to_string());
        Ok(())
    }

    fn wait_save_flush_blocking(&self, _timeout: Duration) -> bool {
        *self.waited_flush.lock().unwrap() = true;
        true
    }
}

fn make_test_server(server_dir: &std::path::Path) -> ServerInstance {
    let now = Utc::now();
    ServerInstance {
        id: "srv-test-1".to_string(),
        name: "Test Universal".to_string(),
        slug: "test-universal".to_string(),
        engine: ServerEngine::Paper,
        minecraft_version: "1.21.4".to_string(),
        engine_build: Some("paper-1.21.4-100".to_string()),
        server_dir: server_dir.to_string_lossy().into_owned(),
        jar_filename: "server.jar".to_string(),
        active_world: "world".to_string(),
        java_path: None,
        motd: "Test MOTD".to_string(),
        max_players: 20,
        difficulty: "normal".to_string(),
        gamemode: "survival".to_string(),
        whitelist_enabled: false,
        crossplay: CrossPlayConfig::default(),
        performance: PerformanceConfig::default(),
        network: Default::default(),
        reliability: Default::default(),
        created_at: now,
        updated_at: now,
    }
}

#[test]
fn geyser_and_floodgate_yaml_patcher_syncs_ports_and_auth() {
    // 1. Default universal non-Xbox/cracked mode: remote.auth-type MUST be `offline`
    let mut cfg = CrossPlayConfig {
        bedrock_port: 25579,
        floodgate_prefix: ".".to_string(),
        geyser_remote_mode: "auto".to_string(),
        allow_cracked_bedrock: true,
        online_mode: false,
        ..Default::default()
    };

    let geyser_yaml = patch_geyser_yaml("bedrock:\n  compression-level: 6\n", &cfg, 25565, true)
        .expect("patch geyser offline non-xbox mode");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&geyser_yaml).unwrap();

    assert_eq!(parsed["bedrock"]["port"].as_u64(), Some(25579));
    assert_eq!(parsed["bedrock"]["webrtc-port"].as_u64(), Some(25679));
    assert_eq!(parsed["bedrock"]["transport"].as_str(), Some("both"));
    assert_eq!(parsed["bedrock"]["compression-level"].as_u64(), Some(6));
    assert_eq!(parsed["java"]["address"].as_str(), Some("127.0.0.1"));
    assert_eq!(parsed["java"]["port"].as_u64(), Some(25565));
    assert_eq!(parsed["java"]["auth-type"].as_str(), Some("offline"));
    assert_eq!(parsed["motd"]["passthrough-motd"].as_bool(), Some(true));
    assert_eq!(parsed["config-version"].as_u64(), Some(12));

    // 2. Xbox Live Floodgate mode (allow_cracked_bedrock = false)
    cfg.allow_cracked_bedrock = false;
    let fg_mode_yaml = patch_geyser_yaml("", &cfg, 25565, true).expect("patch geyser floodgate");
    let parsed_fg_mode: serde_yaml::Value = serde_yaml::from_str(&fg_mode_yaml).unwrap();
    assert_eq!(
        parsed_fg_mode["java"]["auth-type"].as_str(),
        Some("floodgate")
    );

    // 3. Explicit local-port mode
    cfg.geyser_remote_mode = "local-port".to_string();
    let explicit_yaml = patch_geyser_yaml("", &cfg, 25569, true).expect("patch explicit");
    let parsed_explicit: serde_yaml::Value = serde_yaml::from_str(&explicit_yaml).unwrap();
    assert_eq!(
        parsed_explicit["java"]["address"].as_str(),
        Some("127.0.0.1")
    );
    assert_eq!(parsed_explicit["java"]["port"].as_u64(), Some(25569));

    // 4. Floodgate config
    cfg.floodgate_prefix = "BE_".to_string();
    let fg_yaml = patch_floodgate_yaml("", &cfg).expect("patch floodgate");
    let parsed_fg: serde_yaml::Value = serde_yaml::from_str(&fg_yaml).unwrap();
    assert_eq!(parsed_fg["username-prefix"].as_str(), Some("BE_"));
    assert_eq!(parsed_fg["replace-spaces"].as_bool(), Some(true));
}

#[test]
fn properties_and_paper_chunk_patcher_preserve_comments_and_scale_threads() {
    let original = "# Header Comment\nserver-port=25565\ncustom-key=keep-me\n";
    let mut updates = BTreeMap::new();
    updates.insert("server-port".into(), "25570".into());
    updates.insert("enforce-secure-profile".into(), "false".into());
    updates.insert("view-distance".into(), "14".into());
    updates.insert("simulation-distance".into(), "7".into());

    let patched = patch_properties_content(original, &updates);
    assert!(patched.contains("# Header Comment"));
    assert!(patched.contains("custom-key=keep-me"));
    assert!(patched.contains("server-port=25570"));
    assert!(patched.contains("enforce-secure-profile=false"));

    let perf = PerformanceConfig::default();
    let paper_yaml = patch_paper_global_yaml("", &perf, 12).expect("patch paper global");
    let parsed: serde_yaml::Value = serde_yaml::from_str(&paper_yaml).unwrap();
    assert_eq!(parsed["chunk-system"]["worker-threads"].as_u64(), Some(4));
    assert_eq!(parsed["chunk-system"]["io-threads"].as_u64(), Some(2));
    assert_eq!(
        parsed["chunk-loading-basic"]["player-max-chunk-send-rate"].as_f64(),
        Some(16.0)
    );
    assert_eq!(
        parsed["chunk-loading-basic"]["player-max-chunk-generate-rate"].as_f64(),
        Some(10.0)
    );
    assert_eq!(
        parsed["chunk-loading-advanced"]["player-max-concurrent-chunk-generates"].as_u64(),
        Some(1)
    );
    assert_eq!(parsed["misc"]["compression-level"].as_u64(), Some(7));
}

#[test]
fn hot_backup_protocol_guarantees_save_on_on_success_and_error() {
    // 1. Success path
    let ok_console = MockHotConsole::new();
    let res = run_hot_backup_protocol(&ok_console, Duration::from_secs(1), || Ok(42usize));
    assert_eq!(res.unwrap(), 42);
    assert!(*ok_console.waited_flush.lock().unwrap());
    assert_eq!(
        ok_console.recorded(),
        vec!["save-off", "save-all flush", "save-on"]
    );

    // 2. Error path — SaveOnGuard MUST still emit save-on!
    let fail_console = MockHotConsole::new();
    let err_res: DomainResult<()> =
        run_hot_backup_protocol(&fail_console, Duration::from_secs(1), || {
            Err(DomainError::Backup("simulated disk full".into()))
        });
    assert!(err_res.is_err());
    assert_eq!(
        fail_console.recorded(),
        vec!["save-off", "save-all flush", "save-on"]
    );
}

#[test]
fn staging_queue_defers_while_running_and_applies_atomically_on_restart() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("test.db");
    let repo = SqliteRepository::open(&db_path).unwrap();

    let srv_dir = dir.path().join("srv");
    let plugins_dir = srv_dir.join("plugins");
    std::fs::create_dir_all(&plugins_dir).unwrap();

    // Existing live plugins
    std::fs::write(plugins_dir.join("Existing.jar"), b"live-jar-bytes").unwrap();
    std::fs::write(plugins_dir.join("OldPlugin.jar"), b"old-jar-bytes").unwrap();

    let server = make_test_server(&srv_dir);
    repo.upsert_server(&server).unwrap();

    // New jar downloaded to temp
    let new_jar = dir.path().join("NewMod.jar");
    std::fs::write(&new_jar, b"new-mod-payload").unwrap();

    // Queue 3 operations while server is running
    let staged1 = queue_or_apply_file_install(
        &repo,
        &server,
        true,
        &new_jar,
        "NewMod.jar",
        "Install NewMod".into(),
    )
    .unwrap();
    let staged2 = queue_or_apply_toggle(&repo, &server, true, "Existing.jar").unwrap();
    let staged3 = queue_or_apply_remove(&repo, &server, true, "OldPlugin.jar").unwrap();

    assert!(staged1 && staged2 && staged3);
    // Live plugins directory MUST remain untouched while server is running!
    assert!(!plugins_dir.join("NewMod.jar").exists());
    assert!(plugins_dir.join("Existing.jar").exists());
    assert!(plugins_dir.join("OldPlugin.jar").exists());
    assert_eq!(repo.list_staged(&server.id).unwrap().len(), 3);

    // Apply atomically during Safe Restart
    let applied = apply_all_staged_operations(&repo, &server).unwrap();
    assert_eq!(applied, 3);
    assert_eq!(repo.list_staged(&server.id).unwrap().len(), 0);
    assert!(plugins_dir.join("NewMod.jar").exists());
    assert!(!plugins_dir.join("Existing.jar").exists());
    assert!(plugins_dir.join("Existing.jar.disabled").exists());
    assert!(!plugins_dir.join("OldPlugin.jar").exists());
}

#[test]
fn path_traversal_and_zip_slip_attacks_are_blocked() {
    assert!(sanitize_relative_path("../../etc/passwd").is_err());
    assert!(sanitize_relative_path("/etc/shadow").is_err());
    assert!(sanitize_relative_path(r"world\..\..\evil.jar").is_err());
    assert!(sanitize_relative_path("C:evil.txt").is_err());
    assert!(sanitize_relative_path("bad\0name").is_err());
    assert!(sanitize_relative_path("world/region/r.0.0.mca").is_ok());

    assert!(sanitize_console_command("say hi\nstop").is_err());
    assert!(validate_port(80, "Java").is_err());
    assert!(validate_port(25565, "Java").is_ok());
    assert_eq!(sanitize_slug("My Epic Server! #1").unwrap(), "my-epic-server-1");

    // Construct a real malicious Zip Slip archive
    let dir = tempdir().unwrap();
    let bad_zip_path = dir.path().join("malicious.zip");
    {
        let file = std::fs::File::create(&bad_zip_path).unwrap();
        let mut zip = ZipWriter::new(file);
        zip.start_file("../escaped.txt", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"pwned").unwrap();
        zip.finish().unwrap();
    }

    let extract_target = dir.path().join("safe_dest");
    let res = extract_archive_safely(&bad_zip_path, &extract_target);
    assert!(res.is_err());
    assert!(!dir.path().join("escaped.txt").exists());
}

#[test]
fn zstd_backup_archiver_skips_session_lock_and_restores_cleanly() {
    let dir = tempdir().unwrap();
    let srv = dir.path().join("server");
    let world = srv.join("world");
    std::fs::create_dir_all(&world).unwrap();
    std::fs::write(world.join("level.dat"), b"world-data-v1").unwrap();
    std::fs::write(world.join("session.lock"), b"locked").unwrap();
    std::fs::write(srv.join("server.properties"), b"motd=Hello\n").unwrap();

    let archive = dir.path().join("backup.tar.zst");
    let artifact = create_backup_archive(&srv, "world", &archive, BackupFormat::TarZst).unwrap();
    assert!(artifact.size_bytes > 0);
    assert_eq!(artifact.sha256.len(), 64);

    let restore_dir = dir.path().join("restored");
    extract_archive_safely(&archive, &restore_dir).unwrap();
    assert_eq!(
        std::fs::read(restore_dir.join("world/level.dat")).unwrap(),
        b"world-data-v1"
    );
    assert!(!restore_dir.join("world/session.lock").exists());
    assert!(restore_dir.join("server.properties").exists());
}

#[test]
fn retention_pruner_enforces_max_count_and_max_size_preserving_newest() {
    let now = Utc::now();
    let mk = |id: &str, mins_ago: i64, mb: u64| BackupRecord {
        id: id.to_string(),
        server_id: "s1".to_string(),
        filename: format!("{id}.tar.zst"),
        file_path: format!("/tmp/{id}.tar.zst"),
        format: BackupFormat::TarZst,
        trigger: BackupTrigger::Scheduled,
        size_bytes: mb * 1024 * 1024,
        sha256: "abc".into(),
        world_name: "world".into(),
        created_at: now - ChronoDuration::minutes(mins_ago),
        gdrive_file_id: None,
        gdrive_synced_at: None,
        notes: None,
    };

    let records = vec![
        mk("b1-newest", 1, 500),
        mk("b2", 10, 500),
        mk("b3", 20, 500),
        mk("b4-oldest", 30, 500),
    ];

    // Max 2 backups -> prune b3, b4
    let pruned_count = select_backups_to_prune(&records, 2, 10 * 1024 * 1024 * 1024);
    assert_eq!(pruned_count.len(), 2);
    assert_eq!(pruned_count[0].id, "b3");
    assert_eq!(pruned_count[1].id, "b4-oldest");

    // Max 600 MB total -> keeps b1-newest (500 MB), prunes b2/b3/b4
    let pruned_size = select_backups_to_prune(&records, 10, 600 * 1024 * 1024);
    assert_eq!(pruned_size.len(), 3);
    assert!(pruned_size.iter().all(|b| b.id != "b1-newest"));
}

#[test]
fn log_parser_and_jvm_flags_behave_accurately() {
    assert_eq!(
        parse_log_signal(
            "[12:00:01 INFO]: Done (4.213s)! For help, type \"help\"",
            ".",
            3000
        ),
        Some(ParsedLogSignal::ServerReady)
    );
    assert_eq!(
        parse_log_signal("[12:00:02 INFO]: .BedrockSteve joined the game", ".", 3000),
        Some(ParsedLogSignal::PlayerJoined {
            username: ".BedrockSteve".into(),
            platform: ClientPlatform::Bedrock,
        })
    );
    assert_eq!(
        parse_log_signal("[12:00:03 INFO]: HorizonPlayer joined the game", ".", 3000),
        Some(ParsedLogSignal::PlayerJoined {
            username: "HorizonPlayer".into(),
            platform: ClientPlatform::JavaOrCustom,
        })
    );
    assert_eq!(
        parse_log_signal("[12:00:04 INFO]: Saved the game", ".", 3000),
        Some(ParsedLogSignal::SaveCompleted)
    );

    let perf = PerformanceConfig {
        min_ram_mb: 2048,
        max_ram_mb: 16384,
        jvm_preset: JvmPreset::LowLatencyZgc,
        ..Default::default()
    };
    let flags_j21 = build_jvm_flags(&perf, 21, 8192).unwrap();
    assert!(flags_j21.contains(&"-Xmx8192M".to_string())); // Clamped to safe host cap
    assert!(flags_j21.contains(&"-XX:+UseZGC".to_string()));
    assert!(flags_j21.contains(&"-XX:+ZGenerational".to_string()));

    let flags_j25 = build_jvm_flags(&perf, 25, 8192).unwrap();
    assert!(flags_j25.contains(&"-XX:+UseZGC".to_string()));
    assert!(
        !flags_j25.contains(&"-XX:+ZGenerational".to_string()),
        "JDK 24/25+ must NOT emit removed -XX:+ZGenerational flag"
    );

    let flags_j17 = build_jvm_flags(&perf, 17, 8192).unwrap();
    assert!(flags_j17.contains(&"-XX:+UseG1GC".to_string())); // Safe fallback
}

#[test]
fn paper_fill_v3_parser_and_version_sorting_handle_classic_and_year_versions() {
    use aethercore_lib::infrastructure::providers::engines::{
        parse_paper_fill_v3_build, parse_paper_fill_v3_versions,
    };

    let project_json = r#"{
        "project": {"id": "paper", "name": "Paper"},
        "versions": {
            "1.20": ["1.20.4", "1.20.6"],
            "1.21": ["1.21.4", "1.21.11"],
            "26.4": ["26.4-rc-1", "26.4", "26.4.1"],
            "1.8": ["1.8.8"]
        }
    }"#;

    let versions = parse_paper_fill_v3_versions(project_json).unwrap();
    assert_eq!(
        versions,
        vec!["26.4.1", "26.4", "1.21.11", "1.21.4", "1.20.6", "1.20.4", "1.8.8"]
    );

    let build_json = r#"{
        "id": 232,
        "downloads": {
            "server:default": {
                "name": "paper-1.21.4-232.jar",
                "url": "https://fill-data.papermc.io/v1/objects/abc123/paper-1.21.4-232.jar",
                "checksums": { "sha256": "abc123" }
            }
        }
    }"#;

    let artifact = parse_paper_fill_v3_build("paper", "1.21.4", build_json).unwrap();
    assert_eq!(artifact.build_label, "paper-1.21.4-232");
    assert_eq!(artifact.sha256.as_deref(), Some("abc123"));
    assert!(artifact.download_url.starts_with("https://fill-data.papermc.io/"));
}

#[test]
fn java_version_resolver_and_deterministic_crash_parser_handle_mc_26_plus() {
    use aethercore_lib::domain::telemetry::JavaRuntimeInfo;
    use aethercore_lib::infrastructure::process::jvm_provisioner::{
        required_java_major, select_best_java,
    };
    use aethercore_lib::infrastructure::telemetry::log_parser::{
        extract_required_java_from_log, is_deterministic_startup_error,
    };

    assert_eq!(required_java_major("26.3"), 25);
    assert_eq!(required_java_major("26.1.1"), 25);
    assert_eq!(required_java_major("1.21.11"), 21);
    assert_eq!(required_java_major("1.20.5"), 21);
    assert_eq!(required_java_major("1.20.4"), 17);

    let runtimes = vec![
        JavaRuntimeInfo {
            path: "/usr/lib/jvm/java-21/bin/java".into(),
            version_raw: "openjdk 21.0.7".into(),
            major_version: 21,
            managed_by_aethercore: false,
        },
        JavaRuntimeInfo {
            path: "/opt/managed/temurin-25/bin/java".into(),
            version_raw: "openjdk 25.0.5".into(),
            major_version: 25,
            managed_by_aethercore: true,
        },
    ];
    assert_eq!(
        select_best_java(&runtimes, 25).unwrap().major_version,
        25
    );
    assert_eq!(
        select_best_java(&runtimes, 21).unwrap().major_version,
        21
    );

    let err_line = "Minecraft 26.1 and newer requires running the server with Java 25 or above.";
    assert!(is_deterministic_startup_error(err_line));
    assert_eq!(extract_required_java_from_log(err_line), Some(25));
    assert_eq!(
        parse_log_signal(err_line, ".", 3000),
        Some(ParsedLogSignal::FatalCrash(err_line.to_string()))
    );
}

#[test]
fn live_os_port_conflict_allocator_avoids_bound_tcp_and_udp_sockets() {
    use std::collections::HashSet;
    use std::net::{TcpListener, UdpSocket};
    use aethercore_lib::infrastructure::networking::port_check::{
        is_tcp_port_free, is_udp_port_free, suggest_conflict_free_ports,
    };

    // Hold real OS TCP and UDP sockets to simulate another Minecraft server running
    let busy_tcp = TcpListener::bind(("0.0.0.0", 0)).unwrap();
    let busy_tcp_port = busy_tcp.local_addr().unwrap().port();
    let busy_udp = UdpSocket::bind(("0.0.0.0", 0)).unwrap();
    let busy_udp_port = busy_udp.local_addr().unwrap().port();

    assert!(!is_tcp_port_free(busy_tcp_port));
    assert!(!is_udp_port_free(busy_udp_port));

    let suggested = suggest_conflict_free_ports(
        busy_tcp_port,
        busy_udp_port,
        &HashSet::new(),
        &HashSet::new(),
    );
    assert!(suggested.java_was_busy);
    assert!(suggested.bedrock_was_busy);
    assert_ne!(suggested.java_port, busy_tcp_port);
    assert_ne!(suggested.bedrock_port, busy_udp_port);
    assert!(is_tcp_port_free(suggested.java_port));
    assert!(is_udp_port_free(suggested.bedrock_port));
}

#[test]
fn playit_v2_stdio_ipc_lifecycle_parser_extracts_subscribe_and_events() {
    use aethercore_lib::infrastructure::networking::playit::extract_playit_lifecycle;

    let sub_line = r#"{"message_kind":"response","data":{"ipc_version":3,"request_id":1,"response":{"type":"subscribe","data":{"snapshot":{"lifecycle":{"state":"waiting_for_secret"}}}}}}"#;
    let lc = extract_playit_lifecycle(sub_line).unwrap();
    assert_eq!(lc.get("state").and_then(|v| v.as_str()), Some("waiting_for_secret"));

    let run_line = r#"{"message_kind":"event","data":{"ipc_version":3,"event":{"type":"lifecycle","data":{"state":"running","data":{"tunnels":[{"display_address":"aether.gl.joinmc.link","destination":"127.0.0.1:25565","is_disabled":false}]}}}}}"#;
    let lc2 = extract_playit_lifecycle(run_line).unwrap();
    assert_eq!(lc2.get("state").and_then(|v| v.as_str()), Some("running"));
}

#[test]
fn parallel_range_splitter_covers_exact_file_bytes() {
    use aethercore_lib::infrastructure::providers::http::split_byte_ranges;

    let ranges = split_byte_ranges(61_180_668, 6);
    assert_eq!(ranges.len(), 6);
    assert_eq!(ranges.first().unwrap().0, 0);
    assert_eq!(ranges.last().unwrap().1, 61_180_667);

    let mut total = 0u64;
    for pair in ranges.windows(2) {
        assert_eq!(pair[0].1 + 1, pair[1].0, "byte ranges must be contiguous");
    }
    for (s, e) in &ranges {
        assert!(e >= s);
        total += e - s + 1;
    }
    assert_eq!(total, 61_180_668);

    // Remainder distribution & edge cases
    assert_eq!(split_byte_ranges(10, 6), vec![(0, 1), (2, 3), (4, 5), (6, 7), (8, 8), (9, 9)]);
    assert!(split_byte_ranges(0, 6).is_empty());
}

#[test]
fn viaversion_and_viabackwards_crafting_crash_patchers_and_modrinth_release_preference() {
    use aethercore_lib::infrastructure::crossplay::config_patcher::{
        patch_viabackwards_yaml, patch_viaversion_yaml,
    };
    use aethercore_lib::infrastructure::providers::modrinth::{
        build_modrinth_facets, pick_preferred_modrinth_version, ModrinthFile, ModrinthHashes,
        ModrinthVersion,
    };

    let vv_yaml = patch_viaversion_yaml("").expect("patch viaversion");
    let vv: serde_yaml::Value = serde_yaml::from_str(&vv_yaml).unwrap();
    assert_eq!(vv["handle-invalid-item-count"].as_bool(), Some(true));
    assert_eq!(vv["ignore-1_20_5-1_21_4-click-items"].as_bool(), Some(true));
    assert_eq!(vv["packet-limiter"]["max-per-second"].as_i64(), Some(-1));
    assert_eq!(
        vv["packet-limiter"]["sustained-max-per-second"].as_i64(),
        Some(-1)
    );

    let vb_yaml = patch_viabackwards_yaml("").expect("patch viabackwards");
    let vb: serde_yaml::Value = serde_yaml::from_str(&vb_yaml).unwrap();
    assert_eq!(
        vb["handle-pings-as-inv-acknowledgements"].as_bool(),
        Some(true)
    );
    assert_eq!(
        vb["fix-formatted-text-display-limit"].as_bool(),
        Some(true)
    );

    let perf = PerformanceConfig::default();
    let paper_yaml = patch_paper_global_yaml("", &perf, 8).unwrap();
    let paper: serde_yaml::Value = serde_yaml::from_str(&paper_yaml).unwrap();
    assert_eq!(
        paper["packet-limiter"]["all-packets"]["max-packet-rate"].as_f64(),
        Some(1500.0)
    );
    assert_eq!(
        paper["chunk-loading-basic"]["player-max-chunk-send-rate"].as_f64(),
        Some(16.0)
    );

    // Modrinth MUST pick stable `release` over newer `beta` SNAPSHOT build
    let mk_ver = |id: &str, vtype: &str, fname: &str| ModrinthVersion {
        id: id.into(),
        name: Some(id.into()),
        version_number: id.into(),
        version_type: Some(vtype.into()),
        game_versions: vec!["26.3".into()],
        loaders: vec!["paper".into()],
        date_published: None,
        files: vec![ModrinthFile {
            url: format!("https://cdn.modrinth.com/{fname}"),
            filename: fname.into(),
            primary: true,
            size: 1024,
            hashes: ModrinthHashes {
                sha512: None,
                sha1: None,
            },
        }],
        dependencies: vec![],
    };
    let candidates = vec![
        mk_ver("5.13.3-SNAPSHOT+1185", "beta", "ViaVersion-5.13.3-SNAPSHOT+1185.jar"),
        mk_ver("5.13.2", "release", "ViaVersion-5.13.2.jar"),
    ];
    let picked = pick_preferred_modrinth_version(&candidates).unwrap();
    assert_eq!(picked.version_number, "5.13.2");

    // Modrinth facet builder: exact version vs all versions + category
    let exact = build_modrinth_facets(ServerEngine::Paper, "26.3", true, Some("optimization"));
    assert!(exact.contains("versions:26.3"));
    assert!(exact.contains("categories:optimization"));
    let all_vers = build_modrinth_facets(ServerEngine::Paper, "26.3", false, None);
    assert!(!all_vers.contains("versions:26.3"));
    assert!(all_vers.contains("project_type:plugin"));
}

#[test]
fn role_repository_seeds_defaults_enforces_owner_admin_survival_and_builds_luckperms_commands() {
    use aethercore_lib::domain::ports::RoleRepository;
    use aethercore_lib::domain::roles::{build_role_sync_commands, ServerRole};

    let dir = tempdir().unwrap();
    let repo = SqliteRepository::open(&dir.path().join("roles.db")).unwrap();
    let server = make_test_server(&dir.path().join("srv"));
    repo.upsert_server(&server).unwrap();

    // Auto-seeds Owner, Admin, Moderator, Survival
    let roles = repo.list_roles(&server.id).unwrap();
    assert_eq!(roles.len(), 4);
    let owner = roles.iter().find(|r| r.is_owner).unwrap();
    let admin = roles.iter().find(|r| r.slug == "admin").unwrap();
    let survival = roles.iter().find(|r| r.is_default).unwrap();

    // Built-in Owner & Survival cannot be deleted
    assert!(repo.delete_role(&server.id, &owner.id).is_err());
    assert!(repo.delete_role(&server.id, &survival.id).is_err());

    // Create custom Builder role & assign players (Java + Bedrock `.Name`)
    let builder = ServerRole {
        id: "role-builder-1".into(),
        server_id: server.id.clone(),
        name: "Builder".into(),
        slug: "builder".into(),
        color: "#A855F7".into(),
        prefix: "[Builder] ".into(),
        is_owner: false,
        is_default: false,
        permissions: vec!["cheats_gamemode".into(), "world_time_weather".into()],
        updated_at: Utc::now(),
    };
    repo.upsert_role(&builder).unwrap();

    repo.assign_player_role(&server.id, "DiandraOwner", &owner.id).unwrap();
    repo.assign_player_role(&server.id, ".BedrockAdmin", &admin.id).unwrap();
    repo.assign_player_role(&server.id, "CraftBuilder", &builder.id).unwrap();

    let all_roles = repo.list_roles(&server.id).unwrap();
    let assignments = repo.list_player_roles(&server.id).unwrap();
    assert_eq!(assignments.len(), 3);

    let cmds = build_role_sync_commands(&all_roles, &assignments, true);
    assert!(cmds.iter().any(|c| c == "lp group owner permission set * true"));
    assert!(cmds.iter().any(|c| c == "op DiandraOwner"));
    assert!(cmds.iter().any(|c| c == "lp user DiandraOwner parent set owner"));
    assert!(cmds.iter().any(|c| c == "deop .BedrockAdmin"));
    assert!(cmds.iter().any(|c| c == "lp user .BedrockAdmin parent set admin"));
    assert!(cmds
        .iter()
        .any(|c| c == "lp group builder permission set minecraft.command.gamemode true"));
    assert!(cmds
        .iter()
        .any(|c| c == "lp group default permission set minecraft.command.gamemode false"));

    // Deleting custom Builder role must safely reassign CraftBuilder back to Survival default!
    repo.delete_role(&server.id, &builder.id).unwrap();
    let after_del = repo.list_player_roles(&server.id).unwrap();
    let reassigned = after_del
        .iter()
        .find(|a| a.username == "CraftBuilder")
        .unwrap();
    assert_eq!(reassigned.role_id, survival.id);
}

#[test]
fn aternos_file_manager_enforces_sandbox_and_hot_stages_jars_while_running() {
    use aethercore_lib::application::file_service;

    let dir = tempdir().unwrap();
    let repo = SqliteRepository::open(&dir.path().join("files.db")).unwrap();
    let srv_dir = dir.path().join("srv");
    std::fs::create_dir_all(srv_dir.join("plugins")).unwrap();
    let server = make_test_server(&srv_dir);
    repo.upsert_server(&server).unwrap();

    // Create folder, write text file, read back, rename, list
    file_service::create_server_directory(&server, "config/custom").unwrap();
    file_service::write_server_text_file(&server, "config/custom/test.yml", "enabled: true\n")
        .unwrap();
    assert_eq!(
        file_service::read_server_text_file(&server, "config/custom/test.yml").unwrap(),
        "enabled: true\n"
    );
    let renamed =
        file_service::rename_server_entry(&server, "config/custom/test.yml", "renamed.yml")
            .unwrap();
    assert_eq!(renamed, "config/custom/renamed.yml");

    let listing = file_service::list_server_files(&server, "config/custom").unwrap();
    assert_eq!(listing.len(), 1);
    assert_eq!(listing[0].name, "renamed.yml");
    assert!(listing[0].editable);

    // Path traversal outside server root MUST be blocked!
    assert!(file_service::list_server_files(&server, "../../etc").is_err());
    assert!(file_service::read_server_text_file(&server, "../escape.txt").is_err());
    assert!(file_service::write_server_text_file(&server, "../../pwn.txt", "no").is_err());
    assert!(file_service::delete_server_entry(&server, "", false).is_err());

    // Uploading .jar to plugins/ while server is ONLINE must route into Hot-Staging!
    let external_jar = dir.path().join("ExternalMod.jar");
    std::fs::write(&external_jar, b"fake-jar").unwrap();
    let res = file_service::upload_files_to_server_dir(
        &repo,
        &server,
        true,
        "plugins",
        &[external_jar],
    )
    .unwrap();
    assert_eq!(res.staged_count, 1);
    assert_eq!(res.uploaded_count, 0);
    assert!(!srv_dir.join("plugins/ExternalMod.jar").exists());
    assert_eq!(repo.list_staged(&server.id).unwrap().len(), 1);
}

#[test]
fn click_guard_plugin_auto_deploys_valid_jar_and_respects_disable_flag() {
    use aethercore_lib::infrastructure::crossplay::installer::{
        ensure_click_guard_plugin, CLICK_GUARD_JAR_NAME,
    };

    let dir = tempdir().unwrap();
    let srv_dir = dir.path().join("paper-srv");
    std::fs::create_dir_all(&srv_dir).unwrap();

    // Non-plugin engines (Fabric, Vanilla) must skip ClickGuard cleanly
    assert!(!ensure_click_guard_plugin(&srv_dir, ServerEngine::Fabric).unwrap());
    assert!(!ensure_click_guard_plugin(&srv_dir, ServerEngine::Vanilla).unwrap());
    assert!(!srv_dir.join("plugins").join(CLICK_GUARD_JAR_NAME).exists());

    // Paper deploys AetherCoreClickGuard.jar on first boot
    assert!(ensure_click_guard_plugin(&srv_dir, ServerEngine::Paper).unwrap());
    let jar_path = srv_dir.join("plugins").join(CLICK_GUARD_JAR_NAME);
    assert!(jar_path.exists());

    // Verify deployed JAR is a valid ZIP archive containing plugin.yml & plugin bytecode
    let file = std::fs::File::open(&jar_path).unwrap();
    let mut zip = zip::ZipArchive::new(file).unwrap();
    assert!(zip.by_name("plugin.yml").is_ok());
    assert!(
        zip.by_name("io/aethercore/clickguard/AetherCoreClickGuardPlugin.class")
            .is_ok()
    );

    // Second call is idempotent (no rewrite)
    assert!(!ensure_click_guard_plugin(&srv_dir, ServerEngine::Paper).unwrap());

    // If user explicitly disables via .jar.disabled, do not recreate active .jar
    let disabled_path = srv_dir
        .join("plugins")
        .join(format!("{CLICK_GUARD_JAR_NAME}.disabled"));
    std::fs::rename(&jar_path, &disabled_path).unwrap();
    assert!(!ensure_click_guard_plugin(&srv_dir, ServerEngine::Paper).unwrap());
    assert!(!jar_path.exists());
}

#[test]
fn stun_nat_pmp_codecs_and_cgnat_ipv6_classifiers() {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use aethercore_lib::infrastructure::networking::nat::{
        build_nat_pmp_map_request, build_stun_binding_request, is_global_unicast_ipv6,
        is_private_or_cgnat_ipv4, parse_nat_pmp_map_response, parse_stun_binding_response,
    };

    // CGNAT & RFC 1918 vs true public IPv4
    assert!(is_private_or_cgnat_ipv4(Ipv4Addr::new(100, 64, 12, 34)));
    assert!(is_private_or_cgnat_ipv4(Ipv4Addr::new(100, 127, 255, 1)));
    assert!(is_private_or_cgnat_ipv4(Ipv4Addr::new(192, 168, 1, 14)));
    assert!(is_private_or_cgnat_ipv4(Ipv4Addr::new(10, 0, 0, 5)));
    assert!(!is_private_or_cgnat_ipv4(Ipv4Addr::new(36, 79, 6, 87)));
    assert!(!is_private_or_cgnat_ipv4(Ipv4Addr::new(1, 1, 1, 1)));

    // Global unicast IPv6 (2000::/3) vs link-local / ULA / loopback
    assert!(is_global_unicast_ipv6("2404:6800:4003:c04::64".parse::<Ipv6Addr>().unwrap()));
    assert!(!is_global_unicast_ipv6("fe80::1".parse::<Ipv6Addr>().unwrap()));
    assert!(!is_global_unicast_ipv6("fd12:3456:789a::1".parse::<Ipv6Addr>().unwrap()));
    assert!(!is_global_unicast_ipv6(Ipv6Addr::LOCALHOST));

    // RFC 5389 STUN Binding Request + XOR-MAPPED-ADDRESS response roundtrip
    let tx_id = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    let req = build_stun_binding_request(tx_id);
    assert_eq!(&req[0..2], &[0x00, 0x01]);
    assert_eq!(&req[4..8], &0x2112_A442u32.to_be_bytes());
    assert_eq!(&req[8..20], &tx_id);

    let magic: u32 = 0x2112_A442;
    let pub_ip = Ipv4Addr::new(36, 79, 6, 87);
    let pub_port: u16 = 19232;
    let xport = pub_port ^ ((magic >> 16) as u16);
    let xip = u32::from(pub_ip) ^ magic;
    let mut resp = Vec::new();
    resp.extend_from_slice(&0x0101u16.to_be_bytes()); // Binding Response
    resp.extend_from_slice(&12u16.to_be_bytes()); // attr total len
    resp.extend_from_slice(&magic.to_be_bytes());
    resp.extend_from_slice(&tx_id);
    resp.extend_from_slice(&0x0020u16.to_be_bytes()); // XOR-MAPPED-ADDRESS
    resp.extend_from_slice(&8u16.to_be_bytes());
    resp.push(0x00);
    resp.push(0x01); // IPv4
    resp.extend_from_slice(&xport.to_be_bytes());
    resp.extend_from_slice(&xip.to_be_bytes());

    let parsed = parse_stun_binding_response(&resp, &tx_id).unwrap();
    assert_eq!(*parsed.ip(), pub_ip);
    assert_eq!(parsed.port(), pub_port);
    assert!(parse_stun_binding_response(&resp, &[0u8; 12]).is_none());

    // RFC 6886 NAT-PMP request & response
    let pmp_req = build_nat_pmp_map_request(2, 25565, 25565, 7200);
    assert_eq!(pmp_req[0], 0);
    assert_eq!(pmp_req[1], 2);
    assert_eq!(u16::from_be_bytes([pmp_req[4], pmp_req[5]]), 25565);

    let mut pmp_resp = [0u8; 16];
    pmp_resp[0] = 0;
    pmp_resp[1] = 2 | 0x80;
    pmp_resp[10..12].copy_from_slice(&25565u16.to_be_bytes());
    assert_eq!(parse_nat_pmp_map_response(&pmp_resp, 2), Some(25565));
    assert_eq!(parse_nat_pmp_map_response(&pmp_resp, 1), None);
}

#[test]
fn quiclime_wire_framing_and_geyser_nethernet_hybrid_tuning() {
    use aethercore_lib::infrastructure::networking::quiclime::{
        decode_control_payload, encode_control_frame, encode_varint, QuiclimeClientbound,
        QuiclimeServerbound,
    };
    use aethercore_lib::infrastructure::process::jvm_flags::build_jvm_flags;
    use aethercore_lib::infrastructure::telemetry::log_parser::{
        parse_log_signal, ParsedLogSignal,
    };

    // QUIClime VarInt & JSON control framing
    assert_eq!(encode_varint(35), vec![35]);
    assert_eq!(encode_varint(300), vec![0xAC, 0x02]);
    let frame = encode_control_frame(&QuiclimeServerbound::RequestDomainAssignment).unwrap();
    let expected_json = r#"{"kind":"request_domain_assignment"}"#;
    assert_eq!(frame[0] as usize, expected_json.len());
    assert_eq!(&frame[1..], expected_json.as_bytes());

    let decoded = decode_control_payload(
        br#"{"kind":"domain_assignment_complete","domain":"silver-falcon.e4mc.link"}"#,
    )
    .unwrap();
    assert_eq!(
        decoded,
        QuiclimeClientbound::DomainAssignmentComplete {
            domain: "silver-falcon.e4mc.link".to_string()
        }
    );

    // Geyser hybrid NXS + bandwidth-efficient compression & MTU + anti-timeout + zero-copy direct connection
    let cfg = CrossPlayConfig::default();
    let geyser_yaml = patch_geyser_yaml("", &cfg, 25565, true).unwrap();
    let gy: serde_yaml::Value = serde_yaml::from_str(&geyser_yaml).unwrap();
    assert_eq!(gy["bedrock"]["signaling"]["mode"].as_str(), Some("hybrid"));
    assert_eq!(gy["bedrock"]["signaling"]["stun-discovery"].as_bool(), Some(true));
    assert_eq!(
        gy["bedrock"]["signaling"]["nxs"]["endpoint"].as_str(),
        Some("https://agent.warden.cloud")
    );
    assert_eq!(gy["gameplay"]["forward-player-ping"].as_bool(), Some(false));
    assert_eq!(gy["gameplay"]["max-visible-custom-skulls"].as_i64(), Some(16));
    assert_eq!(gy["advanced"]["cache-images"].as_i64(), Some(7));
    assert_eq!(gy["advanced"]["scoreboard-packet-threshold"].as_i64(), Some(20));
    assert_eq!(gy["advanced"]["java"]["use-direct-connection"].as_bool(), Some(true));
    assert_eq!(gy["advanced"]["java"]["disable-compression"].as_bool(), Some(true));
    assert_eq!(gy["advanced"]["bedrock"]["compression-level"].as_i64(), Some(6));
    assert_eq!(gy["advanced"]["bedrock"]["mtu"].as_i64(), Some(1280));
    assert_eq!(
        gy["advanced"]["bedrock"]["validate-bedrock-login"].as_bool(),
        Some(false)
    );
    assert_eq!(gy["advanced"]["nxs"]["assisted-joins"].as_bool(), Some(true));
    assert_eq!(gy["advanced"]["nxs"]["deregister-on-shutdown"].as_bool(), Some(false));

    // JVM flags include tolerant 60s Paper keepalive & anti-swap Generational ZGC flags (no AlwaysPreTouch)
    let flags = build_jvm_flags(&PerformanceConfig::default(), 25, 8192).unwrap();
    assert!(flags.iter().any(|f| f == "-Dpaper.playerconnection.keepalive=60"));
    assert!(flags.iter().any(|f| f.starts_with("-XX:SoftMaxHeapSize=")));
    assert!(flags.iter().any(|f| f == "-XX:+ZUncommit"));
    assert!(flags.iter().any(|f| f == "-XX:ZUncommitDelay=30"));
    assert!(!flags.iter().any(|f| f == "-XX:+AlwaysPreTouch"));

    // Log parser captures Geyser external NetherNet Warden registration URL cleanly
    let sig = parse_log_signal(
        "[05:13:31 INFO] Registered with the external signaling service. Players can join at https://gladsunset.wdn.gg (instance gs_a5489fba26424f1da78040e106c6de55).",
        ".",
        3000,
    );
    assert_eq!(
        sig,
        Some(ParsedLogSignal::NetherNetEndpoint {
            host: "gladsunset.wdn.gg".to_string(),
            port: 443,
        })
    );
}

#[tokio::test]
async fn autonomous_network_prioritizes_zero_relay_direct_public_ipv4_over_quic_relay() {
    use std::net::Ipv4Addr;
    use aethercore_lib::infrastructure::networking::autonomous::start_autonomous_network;
    use aethercore_lib::infrastructure::networking::nat::{DirectNetworkReport, NatTopology};
    use aethercore_lib::infrastructure::providers::http::HttpClient;

    let report = DirectNetworkReport {
        local_lan_ip: Some(Ipv4Addr::new(192, 168, 1, 31)),
        stun_public_ip: Some(Ipv4Addr::new(36, 75, 43, 80)),
        router_wan_ip: Some(Ipv4Addr::new(36, 75, 43, 80)),
        global_ipv6: None,
        nat_topology: NatTopology::DirectPublic,
        mapper_used: Some("UPnP IGD".into()),
        java_tcp_mapped: true,
        bedrock_udp_mapped: true,
        bedrock_tcp_mapped: true,
        webrtc_udp_mapped: true,
        is_cgnat: false,
        stun_endpoint_independent: Some(true),
    };

    let http = HttpClient::new().unwrap();
    let handle = start_autonomous_network(
        "srv-direct".into(),
        http,
        25566,
        Some(19133),
        Some(report),
        vec!["36.75.43.80:19233".into()],
        |_| {},
        |_, _| {},
    );

    let snap = handle.status.read().await.clone();
    assert!(snap.active);
    assert_eq!(snap.lan_ip.as_deref(), Some("192.168.1.31"));
    assert_eq!(snap.java_endpoint.as_deref(), Some("36.75.43.80:25566"));
    assert_eq!(snap.direct_java_endpoint.as_deref(), Some("36.75.43.80:25566"));
    assert!(snap.bedrock_verified);
    assert!(snap.relay_region.as_deref().unwrap_or("").contains("0 Relay"));
    handle.stop().await;

    // Also verify Warden NXS verification clears any prior warning and protects against stale warnings
    let cgnat_cone_report = DirectNetworkReport {
        local_lan_ip: Some(Ipv4Addr::new(192, 168, 1, 31)),
        stun_public_ip: Some(Ipv4Addr::new(36, 73, 32, 165)),
        router_wan_ip: Some(Ipv4Addr::new(100, 64, 12, 5)),
        global_ipv6: Some("2001:448a:40b0:6f01::1".parse().unwrap()),
        nat_topology: NatTopology::CgnatConeP2p,
        mapper_used: Some("UPnP IGD".into()),
        java_tcp_mapped: true,
        bedrock_udp_mapped: true,
        bedrock_tcp_mapped: true,
        webrtc_udp_mapped: true,
        is_cgnat: true,
        stun_endpoint_independent: Some(true),
    };
    let http2 = HttpClient::new().unwrap();
    let handle2 = start_autonomous_network(
        "srv-cone".into(),
        http2,
        25566,
        Some(19133),
        Some(cgnat_cone_report),
        Vec::new(),
        |_| {},
        |_, _| {},
    );
    let snap2 = handle2.status.read().await.clone();
    assert!(
        snap2.bedrock_nat_warning.is_none(),
        "Cone CGNAT + IPv6 must never show a premature yellow warning"
    );
    handle2.set_nethernet_verified("IPv4".into()).await;
    handle2
        .set_bedrock_nat_warning(Some("stale warning".into()))
        .await;
    let snap2_after = handle2.status.read().await.clone();
    assert!(snap2_after.bedrock_verified);
    assert!(snap2_after.bedrock_nat_warning.is_none());
    assert!(snap2_after
        .bedrock_transport
        .as_deref()
        .unwrap_or("")
        .contains("Verified Global"));
    handle2.stop().await;
}

#[test]
fn app_service_migrates_legacy_playit_servers_to_aether_direct_once() {
    use std::sync::Arc;
    use aethercore_lib::application::app_service::AppService;
    use aethercore_lib::application::events::NoopEventSink;
    use aethercore_lib::domain::server::{NetworkConfig, NetworkMode};

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("aethercore.db");
    let repo = SqliteRepository::open(&db_path).unwrap();

    let mut legacy = make_test_server(&dir.path().join("srv"));
    legacy.network = NetworkConfig {
        mode: NetworkMode::PlayitTunnel,
        ..NetworkConfig::default()
    };
    legacy.performance.view_distance = 14;
    legacy.crossplay.network_compression_threshold = 256;
    repo.upsert_server(&legacy).unwrap();
    drop(repo);

    // First AppService::initialize migrates PlayitTunnel -> AetherDirect + v1.0.11/v1.0.13 WAN anti-lag defaults
    let svc = AppService::initialize(dir.path().to_path_buf(), Arc::new(NoopEventSink)).unwrap();
    let migrated = svc.repo.get_server(&legacy.id).unwrap().unwrap();
    assert_eq!(migrated.network.mode, NetworkMode::AetherDirect);
    assert_eq!(migrated.performance.view_distance, 8);
    assert_eq!(migrated.performance.simulation_distance, 5);
    assert_eq!(migrated.crossplay.network_compression_threshold, 64);

    // If user later explicitly opts back into PlayitTunnel, subsequent startups MUST respect it
    let mut opted_back = migrated;
    opted_back.network.mode = NetworkMode::PlayitTunnel;
    svc.repo.upsert_server(&opted_back).unwrap();
    drop(svc);

    let svc2 = AppService::initialize(dir.path().to_path_buf(), Arc::new(NoopEventSink)).unwrap();
    let preserved = svc2.repo.get_server(&legacy.id).unwrap().unwrap();
    assert_eq!(preserved.network.mode, NetworkMode::PlayitTunnel);
}

#[tokio::test]
#[ignore = "Live internet test — run explicitly with -- --ignored --nocapture"]
async fn live_quiclime_and_stun_end_to_end_verification() {
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::{TcpListener, TcpStream};
    use tokio::sync::oneshot;

    use aethercore_lib::infrastructure::networking::nat::probe_stun_nat;
    use aethercore_lib::infrastructure::networking::quiclime::{
        encode_varint, start_quiclime_tunnel,
    };
    use aethercore_lib::infrastructure::providers::http::HttpClient;

    // 1. Live RFC 5389 STUN probe against Cloudflare & Google
    let stun = probe_stun_nat()
        .await
        .expect("STUN probe should discover external IPv4");
    println!(
        "[LIVE STUN] external_ip={} port1={} port2={:?} cone={}",
        stun.external_ip, stun.mapped_port_primary, stun.mapped_port_secondary, stun.endpoint_independent
    );

    // 2. Spin up a real local mock Minecraft TCP server speaking Status Handshake + JSON MOTD
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let local_port = listener.local_addr().unwrap().port();
    let server_task = tokio::spawn(async move {
        if let Ok((mut sock, _)) = listener.accept().await {
            let mut buf = [0u8; 512];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            if n > 0 {
                let motd_json = r#"{"description":{"text":"AetherNet Live E2E OK"}}"#;
                let mut payload = vec![0x00u8]; // Status Response packet ID
                payload.extend(encode_varint(motd_json.len() as u32));
                payload.extend_from_slice(motd_json.as_bytes());
                let mut packet = encode_varint(payload.len() as u32);
                packet.extend(payload);
                let _ = sock.write_all(&packet).await;
                let _ = sock.flush().await;
            }
        }
    });

    // 3. Start our embedded pure-Rust QUIClime client (ZERO website, ZERO login!)
    let http = HttpClient::new().unwrap();
    let (dom_tx, dom_rx) = oneshot::channel::<(String, String, Option<u32>)>();
    let dom_tx = Arc::new(tokio::sync::Mutex::new(Some(dom_tx)));
    let dom_tx_c = Arc::clone(&dom_tx);

    let handle = start_quiclime_tunnel(http, local_port, move |upd| {
        if upd.active {
            if let Some(domain) = upd.domain.clone() {
                let tx_holder = Arc::clone(&dom_tx_c);
                let edge = upd.edge_label.clone().unwrap_or_default();
                let rtt = upd.rtt_ms;
                tokio::spawn(async move {
                    if let Some(tx) = tx_holder.lock().await.take() {
                        let _ = tx.send((domain, edge, rtt));
                    }
                });
            }
        }
    });

    let (public_domain, edge_label, rtt_ms) = tokio::time::timeout(Duration::from_secs(20), dom_rx)
        .await
        .expect("Timed out waiting for live QUIClime domain")
        .expect("Domain channel closed");

    println!(
        "[LIVE QUICLIME] Assigned public domain={} edge={} rtt={:?}ms",
        public_domain, edge_label, rtt_ms
    );
    assert!(public_domain.contains('.'));

    // 4. Connect from outside via public_domain:25565 with a real Minecraft Java Status Ping!
    let t0 = Instant::now();
    let mut client = TcpStream::connect((public_domain.as_str(), 25565))
        .await
        .expect("Should connect to live public QUIClime domain on port 25565");
    client.set_nodelay(true).unwrap();

    // Handshake packet (ID 0x00, protocol 777, server_address=public_domain, port=25565, next_state=1)
    let mut hs = vec![0x00u8];
    hs.extend(encode_varint(777));
    hs.extend(encode_varint(public_domain.len() as u32));
    hs.extend_from_slice(public_domain.as_bytes());
    hs.extend_from_slice(&25565u16.to_be_bytes());
    hs.extend(encode_varint(1)); // Status state
    let mut hs_pkt = encode_varint(hs.len() as u32);
    hs_pkt.extend(hs);
    // Status Request packet (len=1, id=0x00)
    hs_pkt.extend_from_slice(&[0x01, 0x00]);
    client.write_all(&hs_pkt).await.unwrap();
    client.flush().await.unwrap();

    let mut resp_buf = vec![0u8; 512];
    let n = tokio::time::timeout(Duration::from_secs(8), client.read(&mut resp_buf))
        .await
        .expect("Timed out waiting for end-to-end Minecraft status response")
        .expect("Read failed");
    let resp_str = String::from_utf8_lossy(&resp_buf[..n]);
    println!(
        "[LIVE E2E PASS] Roundtrip {}ms | Received through global QUIC tunnel: {}",
        t0.elapsed().as_millis(),
        resp_str
    );
    assert!(resp_str.contains("AetherNet Live E2E OK"));

    handle.stop().await;
    let _ = server_task.await;
}

#[test]
fn geyser_advertise_addresses_nat_policy_nxs_warning_and_bedrock_booster_selector() {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use aethercore_lib::infrastructure::crossplay::config_patcher::patch_geyser_yaml_with_advertise;
    use aethercore_lib::infrastructure::networking::nat::{
        build_bedrock_nat_warning, build_geyser_advertise_addresses, DirectNetworkReport,
        NatTopology,
    };
    use aethercore_lib::infrastructure::networking::playit::extract_webrtc_udp_endpoint_from_lifecycle;

    let cfg = CrossPlayConfig::default();

    // 1. Non-empty advertise-addresses sets list and disables stun-discovery (per Geyser/Warden spec)
    let adv_list = vec!["147.185.221.25:51234".to_string()];
    let yaml_adv = patch_geyser_yaml_with_advertise("", &cfg, 25565, true, &adv_list).unwrap();
    let parsed_adv: serde_yaml::Value = serde_yaml::from_str(&yaml_adv).unwrap();
    assert_eq!(parsed_adv["bedrock"]["signaling"]["stun-discovery"].as_bool(), Some(false));
    assert_eq!(
        parsed_adv["bedrock"]["signaling"]["advertise-addresses"][0].as_str(),
        Some("147.185.221.25:51234")
    );

    // 2. Switching back to Auto P2P clears stale advertise-addresses and re-enables stun-discovery
    let yaml_cleared = patch_geyser_yaml_with_advertise(&yaml_adv, &cfg, 25565, true, &[]).unwrap();
    let parsed_cleared: serde_yaml::Value = serde_yaml::from_str(&yaml_cleared).unwrap();
    assert_eq!(parsed_cleared["bedrock"]["signaling"]["stun-discovery"].as_bool(), Some(true));
    assert!(parsed_cleared["bedrock"]["signaling"]["advertise-addresses"].is_null());

    // 3. Non-CGNAT UPnP mapped WebRTC port advertises Public IPv4 + Global IPv6 cleanly
    let direct_rep = DirectNetworkReport {
        local_lan_ip: Some(Ipv4Addr::new(192, 168, 1, 31)),
        stun_public_ip: Some(Ipv4Addr::new(36, 73, 32, 55)),
        router_wan_ip: Some(Ipv4Addr::new(36, 73, 32, 55)),
        global_ipv6: Some("2001:db8::1".parse::<Ipv6Addr>().unwrap()),
        nat_topology: NatTopology::DirectPublic,
        mapper_used: Some("UPnP IGD".into()),
        java_tcp_mapped: true,
        bedrock_udp_mapped: true,
        bedrock_tcp_mapped: true,
        webrtc_udp_mapped: true,
        is_cgnat: false,
        stun_endpoint_independent: Some(true),
    };
    let direct_adv = build_geyser_advertise_addresses(Some(&direct_rep), 19232, None);
    assert_eq!(
        direct_adv,
        vec!["36.73.32.55:19232".to_string(), "[2001:db8::1]:19232".to_string()]
    );
    assert!(build_bedrock_nat_warning(&direct_rep, 19232, &direct_adv).is_none());

    // 4a. Endpoint-Independent Cone CGNAT (e.g. IndiHome FiberHome) must NOT emit a premature yellow Door warning
    let cone_cgnat_rep = DirectNetworkReport {
        local_lan_ip: Some(Ipv4Addr::new(192, 168, 1, 31)),
        stun_public_ip: Some(Ipv4Addr::new(36, 73, 32, 165)),
        router_wan_ip: Some(Ipv4Addr::new(100, 64, 10, 2)),
        global_ipv6: Some("2001:448a:40b0:6f01::1".parse::<Ipv6Addr>().unwrap()),
        nat_topology: NatTopology::CgnatConeP2p,
        mapper_used: Some("UPnP IGD".into()),
        java_tcp_mapped: true,
        bedrock_udp_mapped: true,
        bedrock_tcp_mapped: true,
        webrtc_udp_mapped: true,
        is_cgnat: true,
        stun_endpoint_independent: Some(true),
    };
    let cone_adv = build_geyser_advertise_addresses(Some(&cone_cgnat_rep), 19232, None);
    assert!(cone_adv.is_empty());
    assert!(build_bedrock_nat_warning(&cone_cgnat_rep, 19232, &cone_adv).is_none());

    // 4b. Strict Symmetric CGNAT without IPv6/relay keeps STUN open and warns about Door error
    let cgnat_rep = DirectNetworkReport {
        local_lan_ip: Some(Ipv4Addr::new(192, 168, 1, 31)),
        stun_public_ip: Some(Ipv4Addr::new(36, 73, 32, 55)),
        router_wan_ip: Some(Ipv4Addr::new(100, 64, 10, 2)),
        global_ipv6: None,
        nat_topology: NatTopology::SymmetricOrCgnat,
        mapper_used: Some("UPnP IGD".into()),
        java_tcp_mapped: true,
        bedrock_udp_mapped: true,
        bedrock_tcp_mapped: true,
        webrtc_udp_mapped: true,
        is_cgnat: true,
        stun_endpoint_independent: Some(false),
    };
    let cgnat_adv = build_geyser_advertise_addresses(Some(&cgnat_rep), 19232, None);
    assert!(cgnat_adv.is_empty());
    let warn = build_bedrock_nat_warning(&cgnat_rep, 19232, &cgnat_adv).unwrap();
    assert!(warn.contains("CGNAT") && warn.contains("Door"));

    // 5. Explicit Bedrock UDP Booster endpoint overrides Strict Symmetric CGNAT & clears Door warning
    let relay_adv = build_geyser_advertise_addresses(
        Some(&cgnat_rep),
        19232,
        Some("udp://147.185.221.25:51234/"),
    );
    assert_eq!(relay_adv, vec!["147.185.221.25:51234".to_string()]);
    assert!(build_bedrock_nat_warning(&cgnat_rep, 19232, &relay_adv).is_none());

    // 6. Real Warden NXS assisted connection check failure & success logs parse cleanly
    let nxs_warn_line = "[12:51:19 WARN]: [Geyser-Spigot] NXS: IPv4 assisted connection check from vin1 failed. Some players may still be able to connect. Check UDP port 23363 in your firewall.";
    assert_eq!(
        parse_log_signal(nxs_warn_line, ".", 3000),
        Some(ParsedLogSignal::NetherNetCheckWarning {
            region: "vin1".into(),
            port: Some(23363),
        })
    );
    let nxs_ok_v4 = "[16:21:58 INFO]: [Geyser-Spigot] NXS: IPv4 is available for player connections.";
    assert_eq!(
        parse_log_signal(nxs_ok_v4, ".", 3000),
        Some(ParsedLogSignal::NetherNetCheckVerified {
            protocol: "IPv4".into(),
        })
    );
    let nxs_ok_v6 = "[16:21:58 INFO]: [Geyser-Spigot] NXS: IPv6 is available for player connections.";
    assert_eq!(
        parse_log_signal(nxs_ok_v6, ".", 3000),
        Some(ParsedLogSignal::NetherNetCheckVerified {
            protocol: "IPv6".into(),
        })
    );

    // 6b. Zero-traffic NetworkFingerprint capture works safely
    let fp = aethercore_lib::infrastructure::networking::nat::NetworkFingerprint::capture();
    assert!(!fp.describe().is_empty());

    // 7. Hybrid Bedrock UDP Booster prefers exact `:19232` tunnel over Java `:25565` tunnel
    let lifecycle_json = serde_json::json!({
        "state": "running",
        "data": {
            "tunnels": [
                {
                    "display_address": "java-srv.gl.joinmc.link",
                    "destination": "127.0.0.1:25565",
                    "is_disabled": false
                },
                {
                    "display_address": "147.185.221.25:51234",
                    "destination": "127.0.0.1:19232",
                    "is_disabled": false
                }
            ]
        }
    });
    assert_eq!(
        extract_webrtc_udp_endpoint_from_lifecycle(&lifecycle_json, 25565, 19232).as_deref(),
        Some("147.185.221.25:51234")
    );
}

#[test]
fn mc26_datapack_healer_upgrades_worldpainter_zip_and_preserves_custom_height() {
    use std::fs::File;
    use std::io::{Read, Write};
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipArchive, ZipWriter};

    use aethercore_lib::infrastructure::crossplay::datapack_healer::{
        heal_world_datapacks_for_mc26, is_mc26_3_or_newer, requires_mc26_dimension_type_schema,
        upgrade_dimension_type_json_for_mc26,
    };
    use aethercore_lib::infrastructure::telemetry::log_parser::{
        is_deterministic_startup_error, parse_log_signal, ParsedLogSignal,
    };

    assert!(requires_mc26_dimension_type_schema("26.1"));
    assert!(requires_mc26_dimension_type_schema("26.3"));
    assert!(requires_mc26_dimension_type_schema("26.4.1"));
    assert!(!requires_mc26_dimension_type_schema("1.21.11"));
    assert!(!requires_mc26_dimension_type_schema("1.20.4"));

    assert!(!is_mc26_3_or_newer("26.1"));
    assert!(!is_mc26_3_or_newer("26.2"));
    assert!(is_mc26_3_or_newer("26.3"));
    assert!(is_mc26_3_or_newer("26.4"));

    // 1. Exact legacy JSON from WorldPainter `worldpainter.zip` (height 1024, min_y 0)
    let legacy_wp_json = r##"{
  "logical_height": 1024,
  "infiniburn": "#minecraft:infiniburn_overworld",
  "ambient_light": 0.0,
  "respawn_anchor_works": false,
  "has_raids": true,
  "min_y": 0,
  "height": 1024,
  "natural": true,
  "coordinate_scale": 1.0,
  "piglin_safe": false,
  "bed_works": true,
  "has_skylight": true,
  "has_ceiling": false,
  "ultrawarm": false,
  "effects": "#minecraft:overworld",
  "monster_spawn_block_light_limit": 0,
  "monster_spawn_light_level": {
    "type": "minecraft:uniform",
    "min_inclusive": 0,
    "max_inclusive": 7
  }
}"##;

    let tmp = tempdir().unwrap();
    let world_dir = tmp.path().join("imported-9423");
    let dp_dir = world_dir.join("datapacks");
    std::fs::create_dir_all(&dp_dir).unwrap();
    let wp_zip = dp_dir.join("worldpainter.zip");

    {
        let f = File::create(&wp_zip).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file("pack.mcmeta", opts).unwrap();
        zw.write_all(
            br#"{"pack":{"pack_format":15,"description":"WorldPainter custom world height"}}"#,
        )
        .unwrap();
        zw.start_file("data/minecraft/dimension_type/overworld.json", opts)
            .unwrap();
        zw.write_all(legacy_wp_json.as_bytes()).unwrap();
        zw.finish().unwrap();
    }

    // 2. Non-26.x server must be a clean no-op
    let noop_121 = heal_world_datapacks_for_mc26(&world_dir, "1.21.4").unwrap();
    assert!(noop_121.is_empty());

    // 3. MC 26.3 server upgrades `worldpainter.zip` cleanly while preserving height=1024
    let healed = heal_world_datapacks_for_mc26(&world_dir, "26.3").unwrap();
    assert_eq!(healed.len(), 1);
    assert_eq!(healed[0].pack_name, "worldpainter.zip");
    assert_eq!(healed[0].min_y, 0);
    assert_eq!(healed[0].height, 1024);
    assert_eq!(healed[0].logical_height, 1024);

    // Backup MUST exist outside `datapacks/` so Minecraft never attempts to load it
    let backup_path = std::path::PathBuf::from(healed[0].backup_path.as_ref().unwrap());
    assert!(backup_path.exists());
    assert!(!backup_path.starts_with(&dp_dir));
    let dp_entries: Vec<_> = std::fs::read_dir(&dp_dir).unwrap().collect();
    assert_eq!(dp_entries.len(), 1);

    // Verify upgraded JSON inside the rewritten ZIP archive
    {
        let mut archive = ZipArchive::new(File::open(&wp_zip).unwrap()).unwrap();
        // pack.mcmeta preserved
        let mut mcmeta = String::new();
        archive
            .by_name("pack.mcmeta")
            .unwrap()
            .read_to_string(&mut mcmeta)
            .unwrap();
        assert!(mcmeta.contains("WorldPainter"));

        // overworld.json upgraded to exact MC 26.3 schema
        let mut ow_str = String::new();
        archive
            .by_name("data/minecraft/dimension_type/overworld.json")
            .unwrap()
            .read_to_string(&mut ow_str)
            .unwrap();
        let ow: serde_json::Value = serde_json::from_str(&ow_str).unwrap();
        assert_eq!(ow["has_ender_dragon_fight"].as_bool(), Some(false));
        assert_eq!(ow["min_y"].as_i64(), Some(0));
        assert_eq!(ow["height"].as_i64(), Some(1024));
        assert_eq!(ow["logical_height"].as_i64(), Some(1024));
        assert_eq!(ow["default_clock"].as_str(), Some("minecraft:overworld"));
        assert_eq!(ow["timelines"].as_str(), Some("#minecraft:in_overworld"));
        assert!(ow["attributes"]["minecraft:gameplay/bed_rule"].is_object());
        assert!(ow["attributes"]["minecraft:gameplay/straw_bed_rule"].is_object());
        assert_eq!(
            ow["attributes"]["minecraft:visual/sky_color"].as_str(),
            Some("#78a7ff")
        );
        // Obsolete pre-26.1 root keys stripped
        assert!(ow.get("effects").is_none());
        assert!(ow.get("bed_works").is_none());
        assert!(ow.get("ultrawarm").is_none());
        assert!(ow.get("natural").is_none());
    }

    // 4. Second run is 100% idempotent (returns empty, no needless rewrites)
    let second = heal_world_datapacks_for_mc26(&world_dir, "26.3").unwrap();
    assert!(second.is_empty());

    // 5. Nether & End templates respect MC 26.1 (`explodes`) vs MC 26.3 (`destroy_on_use` + `straw_bed_rule`)
    let legacy_nether = r##"{"min_y":0,"height":512,"logical_height":256,"ultrawarm":true,"bed_works":false,"respawn_anchor_works":true,"has_skylight":false,"has_ceiling":true,"piglin_safe":true,"has_raids":false,"coordinate_scale":8.0,"ambient_light":0.1,"infiniburn":"minecraft:infiniburn_nether","effects":"minecraft:the_nether","fixed_time":18000,"monster_spawn_block_light_limit":15,"monster_spawn_light_level":{"type":"minecraft:uniform","value":{"min_inclusive":0,"max_inclusive":7}}}"##;

    let nether_26_1: serde_json::Value = serde_json::from_str(
        &upgrade_dimension_type_json_for_mc26(
            "data/minecraft/dimension_type/the_nether.json",
            legacy_nether,
            "26.1",
        )
        .unwrap()
        .unwrap(),
    )
    .unwrap();
    assert_eq!(nether_26_1["height"].as_i64(), Some(512));
    assert_eq!(nether_26_1["has_fixed_time"].as_bool(), Some(true));
    assert_eq!(nether_26_1["infiniburn"].as_str(), Some("#minecraft:infiniburn_nether"));
    assert_eq!(
        nether_26_1["attributes"]["minecraft:gameplay/bed_rule"]["explodes"].as_bool(),
        Some(true)
    );
    assert!(nether_26_1["attributes"]
        .get("minecraft:gameplay/straw_bed_rule")
        .is_none());
    assert_eq!(
        nether_26_1["monster_spawn_light_level"]["max_inclusive"].as_i64(),
        Some(7)
    );
    assert!(nether_26_1["monster_spawn_light_level"].get("value").is_none());

    let nether_26_3: serde_json::Value = serde_json::from_str(
        &upgrade_dimension_type_json_for_mc26(
            "data/minecraft/dimension_type/the_nether.json",
            legacy_nether,
            "26.3",
        )
        .unwrap()
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        nether_26_3["attributes"]["minecraft:gameplay/bed_rule"]["destroy_on_use"].as_bool(),
        Some(true)
    );
    assert!(nether_26_3["attributes"]["minecraft:gameplay/straw_bed_rule"].is_object());

    // 6. Unzipped folder datapack for `the_end.json` gets `has_ender_dragon_fight: true`
    let folder_dim = dp_dir
        .join("custom-end")
        .join("data")
        .join("minecraft")
        .join("dimension_type");
    std::fs::create_dir_all(&folder_dim).unwrap();
    std::fs::write(
        folder_dim.join("the_end.json"),
        r##"{"min_y":0,"height":384,"logical_height":384,"has_skylight":true,"has_ceiling":false,"coordinate_scale":1.0,"ambient_light":0.25,"infiniburn":"#minecraft:infiniburn_end","effects":"minecraft:the_end","monster_spawn_block_light_limit":0,"monster_spawn_light_level":15}"##,
    )
    .unwrap();
    let folder_healed = heal_world_datapacks_for_mc26(&world_dir, "26.3").unwrap();
    assert_eq!(folder_healed.len(), 1);
    let end_after: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(folder_dim.join("the_end.json")).unwrap())
            .unwrap();
    assert_eq!(end_after["has_ender_dragon_fight"].as_bool(), Some(true));
    assert_eq!(end_after["default_clock"].as_str(), Some("minecraft:the_end"));
    assert_eq!(end_after["height"].as_i64(), Some(384));

    // 7. Log parser catches datapack failure as deterministic startup crash
    let dp_err = "[18:22:30 ERROR]: Failed to load datapacks, can't proceed with server load. You can either fix your datapacks or reset to vanilla with --safeMode";
    assert_eq!(
        parse_log_signal(dp_err, ".", 3000),
        Some(ParsedLogSignal::FatalCrash(dp_err.to_string()))
    );
    assert!(is_deterministic_startup_error(dp_err));
}

#[test]
fn v13_zero_lag_tall_world_spigot_bukkit_paper_and_migration_invariants() {
    use std::fs::File;
    use std::io::Write;
    use std::sync::Arc;
    use zip::write::SimpleFileOptions;
    use zip::{CompressionMethod, ZipWriter};

    use aethercore_lib::application::app_service::AppService;
    use aethercore_lib::application::events::NoopEventSink;
    use aethercore_lib::domain::ports::ServerRepository;
    use aethercore_lib::domain::server::{
        CrossPlayConfig, NetworkConfig, RuntimeReliabilityConfig, ServerEngine, ServerInstance,
    };
    use aethercore_lib::infrastructure::crossplay::config_patcher::{
        patch_bukkit_yaml, patch_paper_global_yaml_for_height, patch_paper_world_defaults_yaml,
        patch_spigot_yaml, sync_all_server_configs,
    };
    use aethercore_lib::infrastructure::crossplay::datapack_healer::detect_world_max_height;
    use aethercore_lib::infrastructure::storage::sqlite_repo::SqliteRepository;

    let tmp = tempdir().unwrap();
    let server_dir = tmp.path().join("luxyn");
    let world_dir = server_dir.join("imported-8423");
    let dp_dir = world_dir.join("datapacks");
    std::fs::create_dir_all(&dp_dir).unwrap();

    // 1. Standard world defaults to 384 height
    assert_eq!(detect_world_max_height(&world_dir), 384);

    // 2. WorldPainter 1024-block ZIP datapack is detected accurately
    let wp_zip = dp_dir.join("worldpainter.zip");
    {
        let f = File::create(&wp_zip).unwrap();
        let mut zw = ZipWriter::new(f);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zw.start_file("data/minecraft/dimension_type/overworld.json", opts)
            .unwrap();
        zw.write_all(br#"{"min_y":0,"height":1024,"logical_height":1024}"#)
            .unwrap();
        zw.finish().unwrap();
    }
    assert_eq!(detect_world_max_height(&world_dir), 1024);

    // 3. Adaptive Paper global pacing: 16.0 normal vs 9.0 tall (>384 blocks)
    let perf = PerformanceConfig::default();
    let normal_global: serde_yaml::Value =
        serde_yaml::from_str(&patch_paper_global_yaml_for_height("", &perf, 12, 384).unwrap())
            .unwrap();
    assert_eq!(
        normal_global["chunk-loading-basic"]["player-max-chunk-send-rate"].as_f64(),
        Some(16.0)
    );
    let tall_global: serde_yaml::Value =
        serde_yaml::from_str(&patch_paper_global_yaml_for_height("", &perf, 12, 1024).unwrap())
            .unwrap();
    assert_eq!(
        tall_global["chunk-loading-basic"]["player-max-chunk-send-rate"].as_f64(),
        Some(9.0)
    );
    assert_eq!(
        tall_global["chunk-loading-basic"]["player-max-chunk-generate-rate"].as_f64(),
        Some(8.0)
    );
    assert_eq!(tall_global["misc"]["compression-level"].as_u64(), Some(7));

    // 4. Official Paper 26.x paper-world-defaults.yml schema: nested despawn-ranges, tracking-range-y, container-update=1
    let pwd: serde_yaml::Value =
        serde_yaml::from_str(&patch_paper_world_defaults_yaml("").unwrap()).unwrap();
    assert_eq!(
        pwd["entities"]["spawning"]["despawn-ranges"]["monster"]["soft"]["horizontal"].as_u64(),
        Some(28)
    );
    assert_eq!(
        pwd["entities"]["spawning"]["despawn-ranges"]["monster"]["soft"]["vertical"].as_u64(),
        Some(32)
    );
    assert_eq!(
        pwd["entities"]["spawning"]["despawn-ranges"]["monster"]["hard"]["horizontal"].as_u64(),
        Some(80)
    );
    assert_eq!(
        pwd["entities"]["spawning"]["despawn-ranges"]["monster"]["hard"]["vertical"].as_u64(),
        Some(128)
    );
    assert_eq!(
        pwd["entities"]["tracking-range-y"]["enabled"].as_bool(),
        Some(true)
    );
    assert_eq!(
        pwd["entities"]["tracking-range-y"]["monster"].as_u64(),
        Some(48)
    );
    assert_eq!(
        pwd["entities"]["tracking-range-y"]["player"].as_u64(),
        Some(64)
    );
    assert_eq!(
        pwd["entities"]["behavior"]["inactive-mob-goal-selector-throttle-rate"].as_u64(),
        Some(4)
    );
    assert_eq!(
        pwd["entities"]["spawning"]["alt-item-despawn-rate"]["items"]["cobblestone"].as_u64(),
        Some(300)
    );
    assert_eq!(pwd["hopper"]["cooldown-when-full"].as_bool(), Some(true));
    assert_eq!(pwd["tick-rates"]["container-update"].as_u64(), Some(1));

    // 5. Spigot & Bukkit entity/mob anti-flood tuning
    let spigot: serde_yaml::Value = serde_yaml::from_str(&patch_spigot_yaml("").unwrap()).unwrap();
    assert_eq!(
        spigot["world-settings"]["default"]["merge-radius"]["item"].as_f64(),
        Some(4.0)
    );
    assert_eq!(
        spigot["world-settings"]["default"]["entity-activation-range"]["monsters"].as_u64(),
        Some(24)
    );
    assert_eq!(
        spigot["world-settings"]["default"]["entity-activation-range"]["tick-inactive-villagers"]
            .as_bool(),
        Some(false)
    );
    assert_eq!(
        spigot["world-settings"]["default"]["entity-tracking-range"]["players"].as_u64(),
        Some(48)
    );
    assert_eq!(
        spigot["world-settings"]["default"]["mob-spawn-range"].as_u64(),
        Some(5)
    );
    assert_eq!(
        spigot["world-settings"]["default"]["nerf-spawner-mobs"].as_bool(),
        Some(true)
    );

    let bukkit: serde_yaml::Value = serde_yaml::from_str(&patch_bukkit_yaml("").unwrap()).unwrap();
    assert_eq!(bukkit["spawn-limits"]["monsters"].as_u64(), Some(35));
    assert_eq!(bukkit["spawn-limits"]["animals"].as_u64(), Some(8));
    assert_eq!(bukkit["ticks-per"]["monster-spawns"].as_u64(), Some(4));

    // 6. Full sync_all_server_configs writes server.properties, bukkit.yml, spigot.yml, paper-global.yml (9.0 tall!) & paper-world-defaults.yml
    let now = chrono::Utc::now();
    let srv = ServerInstance {
        id: "srv-luxyn".into(),
        name: "Luxyn".into(),
        slug: "luxyn".into(),
        engine: ServerEngine::Paper,
        minecraft_version: "26.3".into(),
        jar_filename: "paper-26.3.jar".into(),
        server_dir: server_dir.to_string_lossy().to_string(),
        active_world: "imported-8423".into(),
        motd: "Luxyn".into(),
        max_players: 20,
        difficulty: "normal".into(),
        gamemode: "survival".into(),
        whitelist_enabled: false,
        engine_build: Some("278".into()),
        java_path: None,
        crossplay: CrossPlayConfig::default(),
        network: NetworkConfig::default(),
        performance: PerformanceConfig {
            view_distance: 10,
            simulation_distance: 6,
            ..PerformanceConfig::default()
        },
        reliability: RuntimeReliabilityConfig::default(),
        created_at: now,
        updated_at: now,
    };
    sync_all_server_configs(&srv, 12).unwrap();
    let props = std::fs::read_to_string(server_dir.join("server.properties")).unwrap();
    assert!(props.contains("entity-broadcast-range-percentage=50"));
    assert!(props.contains("rate-limit=0"));
    assert!(server_dir.join("bukkit.yml").exists());
    assert!(server_dir.join("spigot.yml").exists());
    let written_global: serde_yaml::Value = serde_yaml::from_str(
        &std::fs::read_to_string(server_dir.join("config").join("paper-global.yml")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        written_global["chunk-loading-basic"]["player-max-chunk-send-rate"].as_f64(),
        Some(9.0)
    );

    // 7. One-time v1.0.13 migration clamps legacy 10/6 servers to 8/5 once, then respects user overrides
    let app_dir = tmp.path().join("appdata");
    std::fs::create_dir_all(&app_dir).unwrap();
    {
        let repo = SqliteRepository::open(&app_dir.join("aethercore.db")).unwrap();
        repo.upsert_server(&srv).unwrap();
    }
    let svc1 = AppService::initialize(app_dir.clone(), Arc::new(NoopEventSink)).unwrap();
    let migrated = svc1.repo.get_server("srv-luxyn").unwrap().unwrap();
    assert_eq!(migrated.performance.view_distance, 8);
    assert_eq!(migrated.performance.simulation_distance, 5);

    // User manually raises view_distance to 10 later — second initialize must NOT overwrite it
    let mut customized = migrated;
    customized.performance.view_distance = 10;
    svc1.repo.upsert_server(&customized).unwrap();
    drop(svc1);

    let svc2 = AppService::initialize(app_dir, Arc::new(NoopEventSink)).unwrap();
    let after_second = svc2.repo.get_server("srv-luxyn").unwrap().unwrap();
    assert_eq!(after_second.performance.view_distance, 10);
}


