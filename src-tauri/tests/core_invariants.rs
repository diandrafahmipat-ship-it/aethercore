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
    assert_eq!(parsed["chunk-system"]["worker-threads"].as_u64(), Some(6));
    assert_eq!(parsed["chunk-system"]["io-threads"].as_u64(), Some(3));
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
        Some(1000.0)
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




