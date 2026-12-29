use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use chrono::{Local, Utc};
use tokio::sync::{Mutex, RwLock};
use uuid::Uuid;

use crate::application::backup_service::{
    backups_dir_for, perform_backup, restore_archive_into_server, upload_backup_record_to_gdrive,
};
use crate::application::events::{
    DownloadProgressEvent, EventSink, PendingChangesEvent, ServerStatusEvent, TaskStepState,
    TaskStepStatus, ThermalAlertEvent,
};
use crate::application::file_service::{self, FileUploadResult, ServerFileEntry};
use crate::application::staging_service::{
    addon_dir_for, apply_all_staged_operations, queue_or_apply_file_install,
    queue_or_apply_remove, queue_or_apply_toggle,
};
use crate::application::world_service;
use crate::domain::backup::{BackupRecord, BackupTrigger, CloudBackupItem, GoogleDriveConfig};
use crate::domain::error::{DomainError, DomainResult};
use crate::domain::mods::{
    AddonSource, InstalledAddon, RemoteAddon, RemoteAddonVersion, StagedOperation,
};
use crate::domain::ports::{
    BackupRepository, RoleRepository, SecretStore, ServerRepository, StagingRepository,
};
use crate::domain::roles::{
    build_role_sync_commands, permission_catalog, sanitize_mc_username, RoleSyncReport,
    ServerRole, ServerRolesState, UpsertRoleRequest,
};
use crate::domain::security::{
    ensure_contained_path, sanitize_console_command, sanitize_filename, sanitize_slug, validate_port,
};
use crate::domain::server::{
    BedrockRelayMode, CreateServerRequest, NetworkMode, ServerEngine, ServerInstance, ServerStatus,
    ServerSummary,
};
use crate::domain::telemetry::{
    ConsoleLogLine, HostTelemetry, JavaRuntimeInfo, LogLevel, ServerMetrics, TunnelStatus,
};
use crate::domain::worlds::{CreateWorldRequest, DimensionKind, WorldInfo};
use crate::infrastructure::backup::gdrive::{
    begin_pkce_oauth_flow, clear_gdrive_tokens, complete_pkce_oauth_flow, download_remote_backup,
    ensure_drive_folder, get_valid_access_token, list_remote_backups,
};
use crate::infrastructure::backup::secret_store::HybridSecretStore;
use crate::infrastructure::crossplay::config_patcher::{
    sync_all_server_configs, sync_all_server_configs_with_advertise,
    sync_geyser_config_with_advertise, write_eula,
};
use crate::infrastructure::crossplay::datapack_healer::{
    detect_world_max_height, heal_world_datapacks_for_mc26,
};
use crate::infrastructure::crossplay::installer::{
    ensure_click_guard_plugin, has_luckperms_installed, heal_unstable_via_snapshots,
    install_crossplay_suite, install_curated_addon,
};
use crate::infrastructure::networking::autonomous::{
    start_autonomous_network, AutonomousNetworkHandle,
};
use crate::infrastructure::networking::nat::{
    build_bedrock_nat_warning, build_geyser_advertise_addresses, detect_local_firewall_warning,
    discover_and_map_direct, resolve_advertise_endpoint, unmap_nat_pmp_ports, DirectNetworkReport,
};
use crate::infrastructure::networking::playit::{
    ensure_playit_binary, start_playit_agent, start_playit_bedrock_udp_booster, PlayitHandle,
};
use crate::infrastructure::networking::port_check::{
    check_ports_and_latency, find_free_tcp_port, find_free_udp_port, is_tcp_port_free,
    is_udp_port_free, suggest_conflict_free_ports, PortCheckReport, SuggestedPorts,
};
use crate::infrastructure::networking::upnp::{
    compute_webrtc_port, detect_local_ipv4, unmap_upnp_ports,
};
use crate::infrastructure::process::anti_sleep::AntiSleepController;
use crate::infrastructure::process::jvm_flags::build_jvm_flags;
use crate::infrastructure::process::jvm_provisioner::{
    detect_java_runtimes, probe_java_binary, provision_temurin_jdk, required_java_major,
    select_best_java,
};
use crate::infrastructure::process::runner::{
    spawn_jvm_server, ConsoleLogStore, RunnerObserver, RunningServerHandle,
};
use crate::infrastructure::providers::engines::{
    download_engine_artifact, fetch_engine_versions, resolve_engine_artifact,
};
use crate::infrastructure::providers::hangar::{
    list_hangar_versions, resolve_hangar_latest, search_hangar,
};
use crate::infrastructure::providers::http::HttpClient;
use crate::infrastructure::providers::modrinth::{
    list_modrinth_versions, resolve_modrinth_latest_version, resolve_modrinth_version_by_id,
    search_modrinth,
};
use crate::infrastructure::providers::spiget::{
    list_spiget_versions, resolve_spiget_latest, search_spiget,
};
use crate::infrastructure::storage::sqlite_repo::SqliteRepository;
use crate::infrastructure::telemetry::hardware::HardwareMonitor;
use crate::infrastructure::telemetry::log_parser::{
    extract_required_java_from_log, is_deterministic_startup_error,
};

const CORE_CROSSPLAY_PREFIXES: &[&str] = &[
    "geyser",
    "floodgate",
    "viaversion",
    "viabackwards",
    "viarewind",
    "skinsrestorer",
    "chunky",
    "authme",
    "luckperms",
];

/// Central application orchestrator uniting all repositories, process runners, tunnels, backups, and telemetry.
pub struct AppService {
    pub app_data_dir: PathBuf,
    pub repo: Arc<SqliteRepository>,
    pub secrets: Arc<HybridSecretStore>,
    pub http: HttpClient,
    pub hardware: Arc<HardwareMonitor>,
    pub anti_sleep: Arc<AntiSleepController>,
    pub logs: Arc<ConsoleLogStore>,
    pub events: Arc<dyn EventSink>,

    running: Arc<RwLock<HashMap<String, Arc<RunningServerHandle>>>>,
    autonomous_tunnels: Arc<RwLock<HashMap<String, Arc<AutonomousNetworkHandle>>>>,
    tunnels: RwLock<HashMap<String, Arc<PlayitHandle>>>,
    bedrock_relays: RwLock<HashMap<String, Arc<PlayitHandle>>>,
    tunnel_snapshots: Arc<RwLock<HashMap<String, TunnelStatus>>>,
    nxs_warning_logged: Arc<Mutex<HashSet<String>>>,
    watchdog_restarts: Mutex<HashMap<String, u32>>,
    last_backup_at: Mutex<HashMap<String, Instant>>,
    last_scheduled_restart_day: Mutex<HashMap<String, String>>,
    last_thermal_alert: Mutex<Option<Instant>>,
}

struct ServiceRunnerObserver {
    service: Weak<AppService>,
}

impl RunnerObserver for ServiceRunnerObserver {
    fn on_log(&self, line: ConsoleLogLine) {
        if let Some(svc) = self.service.upgrade() {
            if line.clean.contains("joined the game") {
                if let Some(
                    crate::infrastructure::telemetry::log_parser::ParsedLogSignal::PlayerJoined {
                        username,
                        ..
                    },
                ) = crate::infrastructure::telemetry::log_parser::parse_log_signal(
                    &line.clean,
                    ".",
                    3000,
                ) {
                    let svc_c = Arc::clone(&svc);
                    let sid = line.server_id.clone();
                    tokio::spawn(async move {
                        tokio::time::sleep(Duration::from_millis(450)).await;
                        let Ok(assignments) = svc_c.repo.list_player_roles(&sid) else {
                            return;
                        };
                        let Some(matched) = assignments
                            .into_iter()
                            .find(|a| a.username.eq_ignore_ascii_case(&username))
                        else {
                            return;
                        };
                        let Some(handle) = svc_c.running.read().await.get(&sid).cloned() else {
                            return;
                        };
                        let Ok(Some(srv)) = svc_c.repo.get_server(&sid) else {
                            return;
                        };
                        let has_lp =
                            has_luckperms_installed(Path::new(&srv.server_dir), srv.engine);
                        let op_cmd = if matched.is_owner {
                            format!("op {username}")
                        } else {
                            format!("deop {username}")
                        };
                        let _ = handle.send_command(&op_cmd).await;
                        if has_lp && !matched.role_slug.trim().is_empty() {
                            tokio::time::sleep(Duration::from_millis(40)).await;
                            let _ = handle
                                .send_command(&format!(
                                    "lp user {username} parent set {}",
                                    matched.role_slug.trim()
                                ))
                                .await;
                        }
                    });
                }
            }
            svc.events.emit_console_log(line);
        }
    }

    fn on_status_change(&self, server_id: &str, status: ServerStatus) {
        if let Some(svc) = self.service.upgrade() {
            svc.events.emit_server_status(ServerStatusEvent {
                server_id: server_id.to_string(),
                status,
            });
            if status == ServerStatus::Online {
                let sid = server_id.to_string();
                tokio::spawn(async move {
                    // Wait briefly for LuckPerms & plugins to complete onEnable before pushing role rules
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    let has_assignments = svc
                        .repo
                        .list_player_roles(&sid)
                        .map(|list| !list.is_empty())
                        .unwrap_or(false);
                    if has_assignments {
                        if let Ok(report) = svc.sync_server_roles(&sid).await {
                            if report.applied_live && report.commands_dispatched > 0 {
                                let line = svc
                                    .logs
                                    .push(
                                        &sid,
                                        LogLevel::System,
                                        format!(
                                            "[AetherCore Roles] {}",
                                            report.message
                                        ),
                                    )
                                    .await;
                                svc.events.emit_console_log(line);
                            }
                        }
                    }
                });
            }
        }
    }

    fn on_nethernet_endpoint(&self, server_id: &str, host: String, port: u16) {
        let Some(svc) = self.service.upgrade() else {
            return;
        };
        let sid = server_id.to_string();
        tokio::spawn(async move {
            let has_advertised = if let Some(auto_handle) =
                svc.autonomous_tunnels.read().await.get(&sid).cloned()
            {
                auto_handle
                    .set_nethernet_bedrock_endpoint(host.clone(), port)
                    .await;
                !auto_handle
                    .status
                    .read()
                    .await
                    .bedrock_advertised_endpoints
                    .is_empty()
            } else {
                let updated = {
                    let mut snaps = svc.tunnel_snapshots.write().await;
                    if let Some(snap) = snaps.get_mut(&sid) {
                        snap.bedrock_host = Some(host.clone());
                        snap.bedrock_port = Some(port);
                        snap.bedrock_transport =
                            Some("NetherNet Direct WebRTC P2P (HTTPS :443)".to_string());
                        snap.active = true;
                        Some(snap.clone())
                    } else {
                        None
                    }
                };
                if let Some(snap) = updated {
                    let adv = !snap.bedrock_advertised_endpoints.is_empty();
                    svc.events.emit_tunnel_status(snap);
                    adv
                } else {
                    false
                }
            };
            let note = svc
                .logs
                .push(
                    &sid,
                    LogLevel::System,
                    if has_advertised {
                        format!(
                            "[AetherNet Bedrock 4G/5G Ready] Alamat Bedrock aktif: {host} (Port {port}) — jalur UDP publik terverifikasi, aman dari error 'Door'!"
                        )
                    } else {
                        format!(
                            "[AetherNet Bedrock P2P] Alamat publik Bedrock aktif: {host} (Port {port}) — Direct WebRTC P2P tanpa website/relay!"
                        )
                    },
                )
                .await;
            svc.events.emit_console_log(note);
        });
    }

    fn on_nethernet_warning(&self, server_id: &str, region: String, port: Option<u16>) {
        let Some(svc) = self.service.upgrade() else {
            return;
        };
        let sid = server_id.to_string();
        tokio::spawn(async move {
            let webrtc_port = svc
                .repo
                .get_server(&sid)
                .ok()
                .flatten()
                .map(|s| compute_webrtc_port(s.crossplay.bedrock_port))
                .unwrap_or(19232);
            let port_desc = port
                .map(|p| format!("UDP {p} (lokal {webrtc_port})"))
                .unwrap_or_else(|| format!("UDP {webrtc_port}"));
            let warning_msg = format!(
                "Uji koneksi Bedrock Warden ({region}) gagal menjangkau {port_desc} dari internet (ISP CGNAT / port tertutup). Pemain 1 Wi-Fi lancar, namun HP data seluler 4G/5G dapat terkena error 'Door (InitialConnection-83)'. Buka tab Network untuk aktifkan 1-Klik Bedrock CGNAT Booster atau UPnP/IPv6 router."
            );

            let already_verified = if let Some(auto_handle) =
                svc.autonomous_tunnels.read().await.get(&sid).cloned()
            {
                let st = auto_handle.status.read().await;
                let verified = st.bedrock_verified || !st.bedrock_advertised_endpoints.is_empty();
                drop(st);
                if !verified {
                    auto_handle
                        .set_bedrock_nat_warning(Some(warning_msg.clone()))
                        .await;
                }
                verified
            } else {
                let (updated, verified) = {
                    let mut snaps = svc.tunnel_snapshots.write().await;
                    if let Some(snap) = snaps.get_mut(&sid) {
                        let v = snap.bedrock_verified
                            || !snap.bedrock_advertised_endpoints.is_empty();
                        if !v {
                            snap.bedrock_nat_warning = Some(warning_msg.clone());
                            (Some(snap.clone()), false)
                        } else {
                            (None, true)
                        }
                    } else {
                        (None, false)
                    }
                };
                if let Some(snap) = updated {
                    svc.events.emit_tunnel_status(snap);
                }
                verified
            };

            if !already_verified {
                let should_log = svc.nxs_warning_logged.lock().await.insert(sid.clone());
                if should_log {
                    let line = svc
                        .logs
                        .push(
                            &sid,
                            LogLevel::Warn,
                            format!("[AetherNet Bedrock Diagnostik] {warning_msg}"),
                        )
                        .await;
                    svc.events.emit_console_log(line);
                }
            }
        });
    }

    fn on_nethernet_verified(&self, server_id: &str, protocol: String) {
        let Some(svc) = self.service.upgrade() else {
            return;
        };
        let sid = server_id.to_string();
        tokio::spawn(async move {
            if let Some(auto_handle) = svc.autonomous_tunnels.read().await.get(&sid).cloned() {
                auto_handle.set_nethernet_verified(protocol.clone()).await;
            } else {
                let updated = {
                    let mut snaps = svc.tunnel_snapshots.write().await;
                    if let Some(snap) = snaps.get_mut(&sid) {
                        snap.bedrock_verified = true;
                        snap.bedrock_nat_warning = None;
                        if snap.bedrock_advertised_endpoints.is_empty() {
                            snap.bedrock_transport = Some(format!(
                                "NetherNet Verified Global ({protocol} P2P ✓)"
                            ));
                        }
                        Some(snap.clone())
                    } else {
                        None
                    }
                };
                if let Some(snap) = updated {
                    svc.events.emit_tunnel_status(snap);
                }
            }

            let line = svc
                .logs
                .push(
                    &sid,
                    LogLevel::System,
                    format!(
                        "[AetherNet Bedrock Verified ✓] Warden mengonfirmasi jalur {protocol} terbuka untuk pemain global & data seluler 4G/5G!"
                    ),
                )
                .await;
            svc.events.emit_console_log(line);
        });
    }

    fn on_process_exit(
        &self,
        server_id: &str,
        exit_code: Option<i32>,
        manual_stop: bool,
        fatal_reason: Option<String>,
    ) {
        let Some(svc) = self.service.upgrade() else {
            return;
        };
        let sid = server_id.to_string();
        tokio::spawn(async move {
            svc.handle_server_exit(&sid, exit_code, manual_stop, fatal_reason)
                .await;
        });
    }
}

impl AppService {
    pub fn initialize(
        app_data_dir: PathBuf,
        events: Arc<dyn EventSink>,
    ) -> DomainResult<Arc<Self>> {
        std::fs::create_dir_all(&app_data_dir)?;
        let db_path = app_data_dir.join("aethercore.db");
        let repo = Arc::new(SqliteRepository::open(&db_path)?);
        let secrets = Arc::new(HybridSecretStore::new(&app_data_dir));
        let http = HttpClient::new()?;
        let hardware = Arc::new(HardwareMonitor::new());
        let anti_sleep = Arc::new(AntiSleepController::new());
        let logs = Arc::new(ConsoleLogStore::new());

        // One-time v1.0.8 migration: move existing legacy Playit.gg servers to zero-website
        // AetherNet Mandiri (`aether-direct`) and apply anti-bufferbloat WAN defaults.
        if repo
            .get_setting_json("migration.v8_aether_direct_default")?
            .is_none()
        {
            if let Ok(servers) = repo.list_servers() {
                for mut srv in servers {
                    let mut changed = false;
                    if srv.network.mode == NetworkMode::PlayitTunnel {
                        srv.network.mode = NetworkMode::AetherDirect;
                        srv.network.upnp_enabled = true;
                        changed = true;
                    }
                    if srv.performance.view_distance > 12 {
                        srv.performance.view_distance = 10;
                        srv.performance.simulation_distance =
                            srv.performance.simulation_distance.min(6);
                        changed = true;
                    }
                    if srv.crossplay.network_compression_threshold == 256 {
                        srv.crossplay.network_compression_threshold = 128;
                        changed = true;
                    }
                    if changed {
                        srv.updated_at = Utc::now();
                        let _ = repo.upsert_server(&srv);
                    }
                }
            }
            let _ = repo.set_setting_json("migration.v8_aether_direct_default", "true");
        }

        // One-time v1.0.11 anti-lag migration: tighten residential WAN packet compression (64B)
        // and prevent existing servers from exceeding laptop anti-swap safe RAM bounds.
        if repo
            .get_setting_json("migration.v11_anti_lag_network_ram")?
            .is_none()
        {
            let (_rec_mb, safe_max_mb) = hardware.recommended_ram_bounds_mb();
            if let Ok(servers) = repo.list_servers() {
                for mut srv in servers {
                    let mut changed = false;
                    if srv.crossplay.network_compression_threshold >= 128 {
                        srv.crossplay.network_compression_threshold = 64;
                        changed = true;
                    }
                    if srv.performance.max_ram_mb > safe_max_mb {
                        srv.performance.max_ram_mb = safe_max_mb;
                        srv.performance.min_ram_mb = srv.performance.min_ram_mb.min(safe_max_mb);
                        changed = true;
                    }
                    if changed {
                        srv.updated_at = Utc::now();
                        let _ = repo.upsert_server(&srv);
                    }
                }
            }
            let _ = repo.set_setting_json("migration.v11_anti_lag_network_ram", "true");
        }

        // One-time v1.0.13 zero-lag migration: clamp legacy heavy view/simulation distances
        // (e.g. 10/6 on older servers or 1024-block tall maps) to snappy 8/5 residential WAN bounds.
        if repo
            .get_setting_json("migration.v13_zero_lag_world_tuning")?
            .is_none()
        {
            if let Ok(servers) = repo.list_servers() {
                for mut srv in servers {
                    let mut changed = false;
                    if srv.performance.view_distance > 8 {
                        srv.performance.view_distance = 8;
                        changed = true;
                    }
                    if srv.performance.simulation_distance > 5 {
                        srv.performance.simulation_distance = 5;
                        changed = true;
                    }
                    if changed {
                        srv.updated_at = Utc::now();
                        let _ = repo.upsert_server(&srv);
                    }
                }
            }
            let _ = repo.set_setting_json("migration.v13_zero_lag_world_tuning", "true");
        }

        let svc = Arc::new(Self {
            app_data_dir,
            repo,
            secrets,
            http,
            hardware,
            anti_sleep,
            logs,
            events,
            running: Arc::new(RwLock::new(HashMap::new())),
            autonomous_tunnels: Arc::new(RwLock::new(HashMap::new())),
            tunnels: RwLock::new(HashMap::new()),
            bedrock_relays: RwLock::new(HashMap::new()),
            tunnel_snapshots: Arc::new(RwLock::new(HashMap::new())),
            nxs_warning_logged: Arc::new(Mutex::new(HashSet::new())),
            watchdog_restarts: Mutex::new(HashMap::new()),
            last_backup_at: Mutex::new(HashMap::new()),
            last_scheduled_restart_day: Mutex::new(HashMap::new()),
            last_thermal_alert: Mutex::new(None),
        });

        Ok(svc)
    }

    pub fn runtimes_dir(&self) -> PathBuf {
        self.app_data_dir.join("runtimes")
    }

    pub fn servers_root_dir(&self) -> PathBuf {
        self.app_data_dir.join("servers")
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.app_data_dir.join("bin")
    }

    /// Launches background telemetry, auto-backup, TPS poller, and scheduled maintenance restart loops.
    pub fn start_background_tasks(self: &Arc<Self>) {
        // 1. Telemetry loop (every 3 seconds; disk/thermal polling throttled internally inside HardwareMonitor)
        {
            let svc = Arc::downgrade(self);
            tokio::spawn(async move {
                let mut tick_count: u64 = 0;
                loop {
                    tokio::time::sleep(Duration::from_secs(3)).await;
                    let Some(svc) = svc.upgrade() else {
                        break;
                    };
                    tick_count = tick_count.wrapping_add(1);

                    let host = svc.hardware.sample(
                        &svc.app_data_dir,
                        85.0,
                        svc.anti_sleep.is_active(),
                    );
                    if host.thermal_warning {
                        if let Some(temp) = host.cpu_temp_celsius {
                            let mut last = svc.last_thermal_alert.lock().await;
                            let should_emit = last
                                .map(|t| t.elapsed() >= Duration::from_secs(60))
                                .unwrap_or(true);
                            if should_emit {
                                *last = Some(Instant::now());
                                svc.events.emit_thermal_alert(ThermalAlertEvent {
                                    temp_celsius: temp,
                                    threshold_celsius: 85.0,
                                    message: format!(
                                        "CPU temperature reached {temp:.1}°C — verify laptop cooling for 24/7 hosting."
                                    ),
                                });
                            }
                        }
                    }
                    svc.events.emit_host_telemetry(host);

                    let handles: Vec<Arc<RunningServerHandle>> = {
                        svc.running.read().await.values().cloned().collect()
                    };
                    for handle in handles {
                        let (cpu, ram) = svc.hardware.sample_process(handle.pid);
                        let metrics = handle.snapshot_metrics(cpu, ram).await;
                        svc.events.emit_server_metrics(metrics);

                        // Poll TPS every 30s on Paper/Purpur/Folia while online
                        if tick_count % 10 == 0 {
                            let status = *handle.status.read().await;
                            if status == ServerStatus::Online {
                                if let Ok(Some(srv)) = svc.repo.get_server(&handle.server_id) {
                                    if matches!(
                                        srv.engine,
                                        ServerEngine::Paper
                                            | ServerEngine::Purpur
                                            | ServerEngine::Folia
                                    ) {
                                        let _ = handle.send_command("tps").await;
                                    }
                                }
                            }
                        }
                    }
                }
            });
        }

        // 2. Maintenance & Auto-backup scheduler loop (every 30 seconds)
        {
            let svc = Arc::downgrade(self);
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    let Some(svc) = svc.upgrade() else {
                        break;
                    };
                    svc.tick_schedulers().await;
                }
            });
        }
    }

    async fn tick_schedulers(self: &Arc<Self>) {
        let Ok(servers) = self.repo.list_servers() else {
            return;
        };
        let now_local = Local::now();
        let current_hhmm = now_local.format("%H:%M").to_string();
        let today_key = now_local.format("%Y-%m-%d").to_string();

        for server in servers {
            let handle = self.running.read().await.get(&server.id).cloned();
            let Some(running_handle) = handle else {
                continue;
            };
            if *running_handle.status.read().await != ServerStatus::Online {
                continue;
            }

            // Auto-backup interval check
            if server.reliability.auto_backup_enabled
                && server.reliability.auto_backup_interval_mins > 0
            {
                let interval =
                    Duration::from_secs(u64::from(server.reliability.auto_backup_interval_mins) * 60);
                let due = {
                    let map = self.last_backup_at.lock().await;
                    map.get(&server.id)
                        .map(|t| t.elapsed() >= interval)
                        .unwrap_or_else(|| running_handle.started_at.elapsed() >= interval)
                };
                if due {
                    self.last_backup_at
                        .lock()
                        .await
                        .insert(server.id.clone(), Instant::now());
                    let svc_c = Arc::clone(self);
                    let sid = server.id.clone();
                    tokio::spawn(async move {
                        let _ = svc_c
                            .create_backup(
                                &sid,
                                BackupTrigger::Scheduled,
                                Some("Scheduled automatic hot-backup".into()),
                            )
                            .await;
                    });
                }
            }

            // Scheduled daily maintenance restart
            if server.reliability.scheduled_restart_enabled
                && server.reliability.scheduled_restart_time == current_hhmm
            {
                let already_ran_today = {
                    let map = self.last_scheduled_restart_day.lock().await;
                    map.get(&server.id).map(String::as_str) == Some(today_key.as_str())
                };
                if !already_ran_today {
                    self.last_scheduled_restart_day
                        .lock()
                        .await
                        .insert(server.id.clone(), today_key.clone());
                    let svc_c = Arc::clone(self);
                    let sid = server.id.clone();
                    tokio::spawn(async move {
                        let _ = svc_c.run_graceful_scheduled_restart(&sid).await;
                    });
                }
            }
        }
    }

    async fn run_graceful_scheduled_restart(self: &Arc<Self>, server_id: &str) -> DomainResult<()> {
        let Some(handle) = self.running.read().await.get(server_id).cloned() else {
            return Ok(());
        };
        let _ = handle
            .send_command("say [AetherCore] Scheduled maintenance restart in 5 minutes.")
            .await;
        tokio::time::sleep(Duration::from_secs(240)).await;
        if self.running.read().await.contains_key(server_id) {
            let _ = handle
                .send_command("say [AetherCore] Server restarting in 1 minute. Please reach safety!")
                .await;
            tokio::time::sleep(Duration::from_secs(50)).await;
        }
        if self.running.read().await.contains_key(server_id) {
            let _ = handle
                .send_command("say [AetherCore] Server restarting in 10 seconds...")
                .await;
            tokio::time::sleep(Duration::from_secs(10)).await;
            let _ = self.restart_server(server_id).await;
        }
        Ok(())
    }

    async fn handle_server_exit(
        self: &Arc<Self>,
        server_id: &str,
        exit_code: Option<i32>,
        manual_stop: bool,
        fatal_reason: Option<String>,
    ) {
        self.running.write().await.remove(server_id);
        self.anti_sleep.release();

        let Ok(Some(server)) = self.repo.get_server(server_id) else {
            return;
        };

        if manual_stop || (exit_code == Some(0) && fatal_reason.is_none()) {
            self.watchdog_restarts.lock().await.remove(server_id);
            let line = self
                .logs
                .push(
                    server_id,
                    LogLevel::System,
                    "[AetherCore] Server stopped cleanly.".into(),
                )
                .await;
            self.events.emit_console_log(line);
            return;
        }

        // Write crash diagnostics report
        let crash_dir = Path::new(&server.server_dir).join("crash-reports");
        let _ = tokio::fs::create_dir_all(&crash_dir).await;
        let ts = Utc::now().format("%Y%m%d-%H%M%S");
        let report_path = crash_dir.join(format!("aethercore-watchdog-{ts}.log"));
        let report = format!(
            "AetherCore Watchdog Crash Report\nTimestamp: {}\nServer: {} ({})\nExit Code: {:?}\nReason: {}\n",
            Utc::now().to_rfc3339(),
            server.name,
            server.id,
            exit_code,
            fatal_reason
                .clone()
                .unwrap_or_else(|| "Unexpected JVM termination".into())
        );
        let _ = tokio::fs::write(&report_path, report).await;

        if !server.reliability.watchdog_enabled {
            return;
        }

        // Prevent pointless 5x crash loops on deterministic startup errors (Java mismatch, invalid VM flags, port collision)
        if let Some(reason) = &fatal_reason {
            if is_deterministic_startup_error(reason) {
                let attempt = {
                    let mut map = self.watchdog_restarts.lock().await;
                    let count = map.entry(server_id.to_string()).or_insert(0);
                    *count += 1;
                    *count
                };

                if attempt == 1 {
                    if let Some(req_java) = extract_required_java_from_log(reason) {
                        if matches!(req_java, 17 | 21 | 22 | 25) {
                            let msg = format!(
                                "[AetherCore Auto-Fix] Server membutuhkan Java {req_java}+ — mengunduh Eclipse Temurin JDK {req_java} secara otomatis dan mencoba start ulang..."
                            );
                            let line = self.logs.push(server_id, LogLevel::System, msg).await;
                            self.events.emit_console_log(line);

                            if let Ok(info) = self.provision_java(req_java).await {
                                let mut fixed = server.clone();
                                fixed.java_path = Some(info.path);
                                let _ = self.repo.upsert_server(&fixed);
                                if let Err(e) = self.start_server(server_id).await {
                                    let err_line = self
                                        .logs
                                        .push(
                                            server_id,
                                            LogLevel::Error,
                                            format!("[AetherCore Auto-Fix] Gagal start ulang setelah install JDK {req_java}: {e}"),
                                        )
                                        .await;
                                    self.events.emit_console_log(err_line);
                                }
                                return;
                            }
                        }
                    }
                }

                let msg = format!(
                    "[AetherCore Watchdog] Error startup terdeteksi ({reason}). Auto-restart dihentikan agar tidak mengulang crash. Lihat laporan: {}",
                    report_path.display()
                );
                let line = self.logs.push(server_id, LogLevel::Error, msg).await;
                self.events.emit_console_log(line);
                return;
            }
        }

        let attempt = {
            let mut map = self.watchdog_restarts.lock().await;
            let count = map.entry(server_id.to_string()).or_insert(0);
            *count += 1;
            *count
        };

        if attempt > server.reliability.watchdog_max_restarts {
            let msg = format!(
                "[AetherCore Watchdog] Crash limit reached ({}/{}). Auto-restart paused. See {}",
                attempt - 1,
                server.reliability.watchdog_max_restarts,
                report_path.display()
            );
            let line = self.logs.push(server_id, LogLevel::Error, msg).await;
            self.events.emit_console_log(line);
            return;
        }

        let backoff_secs = (5u64 * (1u64 << (attempt - 1).min(4))).min(60);
        let msg = format!(
            "[AetherCore Watchdog] Abnormal exit ({exit_code:?}). Restarting in {backoff_secs}s (attempt {attempt}/{})...",
            server.reliability.watchdog_max_restarts
        );
        let line = self.logs.push(server_id, LogLevel::Warn, msg).await;
        self.events.emit_console_log(line);

        tokio::time::sleep(Duration::from_secs(backoff_secs)).await;
        if let Err(e) = self.start_server(server_id).await {
            let err_line = self
                .logs
                .push(
                    server_id,
                    LogLevel::Error,
                    format!("[AetherCore Watchdog] Restart failed: {e}"),
                )
                .await;
            self.events.emit_console_log(err_line);
        }
    }

    // =========================================================================
    // System, Telemetry & Java Runtime Provisioning
    // =========================================================================

    pub fn get_host_telemetry(&self) -> HostTelemetry {
        self.hardware
            .sample(&self.app_data_dir, 85.0, self.anti_sleep.is_active())
    }

    pub fn get_recommended_ram(&self) -> (u32, u32) {
        self.hardware.recommended_ram_bounds_mb()
    }

    pub fn detect_java(&self) -> Vec<JavaRuntimeInfo> {
        detect_java_runtimes(&self.runtimes_dir())
    }

    pub async fn provision_java(&self, major_version: u32) -> DomainResult<JavaRuntimeInfo> {
        let task_id = format!("jdk-{major_version}");
        let events = Arc::clone(&self.events);
        let stage = format!("Java Runtime (JRE {major_version} · 6x Parallel CDN)");
        let label = format!("Mengunduh Java {major_version} JRE (~58 MB · 6 koneksi paralel)...");

        self.events.emit_download_progress(DownloadProgressEvent {
            task_id: task_id.clone(),
            server_id: None,
            stage: stage.clone(),
            label: format!("Memilih mirror CDN tercepat untuk Java {major_version} JRE..."),
            next_goal: "Berikutnya: Unduh JRE ringan (~58 MB) secara 6x paralel, verifikasi SHA256, dan ekstrak."
                .into(),
            current_step: 1,
            total_steps: 3,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 5.0,
            steps: vec![
                TaskStepStatus {
                    title: "Pilih Mirror CDN Tercepat (Zulu / Temurin JRE)".into(),
                    state: TaskStepState::Active,
                    detail: Some(format!("JRE {major_version}")),
                },
                TaskStepStatus {
                    title: "Unduh 6x Paralel & Verifikasi SHA256".into(),
                    state: TaskStepState::Pending,
                    detail: None,
                },
                TaskStepStatus {
                    title: "Ekstrak Runtime Java".into(),
                    state: TaskStepState::Pending,
                    detail: None,
                },
            ],
            done: false,
        });

        let task_id_c = task_id.clone();
        let stage_c = stage.clone();
        let label_c = label.clone();
        let res = provision_temurin_jdk(
            &self.http,
            &self.runtimes_dir(),
            major_version,
            move |downloaded, total, speed_bps| {
                let pct = total
                    .filter(|&t| t > 0)
                    .map(|t| 10.0 + (downloaded as f32 / t as f32) * 80.0)
                    .unwrap_or(25.0);
                events.emit_download_progress(DownloadProgressEvent {
                    task_id: task_id_c.clone(),
                    server_id: None,
                    stage: stage_c.clone(),
                    label: label_c.clone(),
                    next_goal: "Berikutnya: Verifikasi SHA256 & ekstrak runtime Java agar server bisa langsung dijalankan.".into(),
                    current_step: 2,
                    total_steps: 3,
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    speed_bps,
                    progress_pct: pct,
                    steps: vec![
                        TaskStepStatus {
                            title: "Pilih Mirror CDN Tercepat (Zulu / Temurin JRE)".into(),
                            state: TaskStepState::Done,
                            detail: None,
                        },
                        TaskStepStatus {
                            title: "Unduh 6x Paralel & Verifikasi SHA256".into(),
                            state: TaskStepState::Active,
                            detail: Some(format!("{:.1} MB", downloaded as f64 / 1_048_576.0)),
                        },
                        TaskStepStatus {
                            title: "Ekstrak Runtime Java".into(),
                            state: TaskStepState::Pending,
                            detail: None,
                        },
                    ],
                    done: false,
                });
            },
        )
        .await;

        let info = match res {
            Ok(info) => info,
            Err(err) => {
                self.events.emit_download_progress(DownloadProgressEvent {
                    task_id,
                    server_id: None,
                    stage,
                    label: format!("Gagal mengunduh Java {major_version} JRE"),
                    next_goal: "Silakan coba klik Start lagi — potongan file yang sudah terunduh akan dilanjutkan otomatis.".into(),
                    current_step: 2,
                    total_steps: 3,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    speed_bps: 0,
                    progress_pct: 100.0,
                    steps: vec![],
                    done: true,
                });
                return Err(err);
            }
        };

        self.events.emit_download_progress(DownloadProgressEvent {
            task_id,
            server_id: None,
            stage,
            label: format!("Java {major_version} JRE siap digunakan!"),
            next_goal: "Runtime Java siap dipakai untuk menjalankan server Minecraft.".into(),
            current_step: 3,
            total_steps: 3,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 100.0,
            steps: vec![
                TaskStepStatus {
                    title: "Pilih Mirror CDN Tercepat (Zulu / Temurin JRE)".into(),
                    state: TaskStepState::Done,
                    detail: None,
                },
                TaskStepStatus {
                    title: "Unduh 6x Paralel & Verifikasi SHA256".into(),
                    state: TaskStepState::Done,
                    detail: None,
                },
                TaskStepStatus {
                    title: "Ekstrak Runtime Java".into(),
                    state: TaskStepState::Done,
                    detail: Some(info.version_raw.clone()),
                },
            ],
            done: true,
        });
        Ok(info)
    }

    // =========================================================================
    // Engine Catalog & Server CRUD
    // =========================================================================

    pub async fn fetch_versions(&self, engine: ServerEngine) -> DomainResult<Vec<String>> {
        fetch_engine_versions(&self.http, engine).await
    }

    pub async fn list_servers(&self) -> DomainResult<Vec<ServerSummary>> {
        let servers = self.repo.list_servers()?;
        let running = self.running.read().await;
        let tunnel_map = self.tunnel_snapshots.read().await;
        let mut summaries = Vec::with_capacity(servers.len());

        for inst in servers {
            let (status, online_players, tps, mspt) = if let Some(h) = running.get(&inst.id) {
                let st = *h.status.read().await;
                let players = h.players.read().await.len() as u32;
                let tps = *h.tps.read().await;
                let mspt = *h.mspt.read().await;
                (st, players, tps, mspt)
            } else {
                (ServerStatus::Offline, 0, None, None)
            };
            let pending = self
                .repo
                .list_staged(&inst.id)
                .map(|v| v.len())
                .unwrap_or(0);
            let tunnel_connected = tunnel_map
                .get(&inst.id)
                .map(|t| t.active)
                .unwrap_or(false);

            summaries.push(ServerSummary {
                instance: inst,
                status,
                online_players,
                tps,
                mspt,
                pending_changes_count: pending,
                tunnel_connected,
            });
        }
        Ok(summaries)
    }

    pub async fn create_server(&self, req: CreateServerRequest) -> DomainResult<ServerInstance> {
        if !req.accept_eula {
            return Err(DomainError::Validation(
                "You must accept the Minecraft EULA to create a server".into(),
            ));
        }
        validate_port(req.java_port, "Java TCP")?;
        if req.crossplay.enabled && req.crossplay.install_geyser {
            validate_port(req.crossplay.bedrock_port, "Bedrock UDP")?;
        }

        let base_slug = sanitize_slug(&req.name)?;
        let existing = self.repo.list_servers()?;
        let mut slug = base_slug.clone();
        let mut suffix = 2u32;
        while existing.iter().any(|s| s.slug == slug) {
            slug = format!("{base_slug}-{suffix}");
            suffix += 1;
        }

        let server_dir = self.servers_root_dir().join(&slug);
        tokio::fs::create_dir_all(&server_dir).await?;

        let server_id = Uuid::new_v4().to_string();
        let task_id = format!("create-{server_id}");
        let total_steps: u32 = if req.crossplay.enabled { 4 } else { 3 };
        let engine_title = format!("Core Engine ({} {})", req.engine.as_str(), req.minecraft_version);
        let stage_name = format!("Membuat Server \"{}\"", req.name.trim());
        let crossplay_enabled = req.crossplay.enabled;

        // Step 1a: Resolve engine artifact metadata
        self.events.emit_download_progress(DownloadProgressEvent {
            task_id: task_id.clone(),
            server_id: Some(server_id.clone()),
            stage: stage_name.clone(),
            label: format!("Mencari build terbaru {engine_title}..."),
            next_goal: if crossplay_enabled {
                "Berikutnya: Unduh file core engine, lalu unduh seluruh plugin Cross-Play secara paralel.".into()
            } else {
                "Berikutnya: Unduh core engine lalu tulis konfigurasi server.".into()
            },
            current_step: 1,
            total_steps,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 3.0,
            steps: make_create_server_steps(
                &engine_title,
                crossplay_enabled,
                [
                    (TaskStepState::Active, Some("Menghubungi API resmi...".into())),
                    (TaskStepState::Pending, None),
                    (TaskStepState::Pending, None),
                    (TaskStepState::Pending, None),
                ],
            ),
            done: false,
        });

        let artifact =
            resolve_engine_artifact(&self.http, req.engine, &req.minecraft_version).await?;

        // Step 1b: Download engine jar (with local cache reuse & throttled speed reporting)
        let events_c = Arc::clone(&self.events);
        let sid_c = server_id.clone();
        let task_id_c = task_id.clone();
        let stage_c = stage_name.clone();
        let engine_title_c = engine_title.clone();
        let engine_weight: f32 = if crossplay_enabled { 52.0 } else { 80.0 };
        let engine_cache = self.app_data_dir.join("cache").join("engines");

        download_engine_artifact(
            &self.http,
            &artifact,
            &server_dir,
            &engine_cache,
            move |dl, total, speed_bps| {
                let frac = total
                    .filter(|&t| t > 0)
                    .map(|t| (dl as f32 / t as f32).clamp(0.0, 1.0))
                    .unwrap_or(0.2);
                let pct = 5.0 + frac * engine_weight;
                let detail = match total {
                    Some(t) if t > 0 => Some(format!(
                        "{:.1} / {:.1} MB",
                        dl as f64 / 1_048_576.0,
                        t as f64 / 1_048_576.0
                    )),
                    _ => Some(format!("{:.1} MB", dl as f64 / 1_048_576.0)),
                };
                events_c.emit_download_progress(DownloadProgressEvent {
                    task_id: task_id_c.clone(),
                    server_id: Some(sid_c.clone()),
                    stage: stage_c.clone(),
                    label: format!("Mengunduh {engine_title_c}..."),
                    next_goal: if crossplay_enabled {
                        "Berikutnya: Unduh paket Cross-Play (GeyserMC, Floodgate, ViaVersion, SkinsRestorer, Chunky) secara paralel.".into()
                    } else {
                        "Berikutnya: Tulis server.properties, EULA, dan optimasi Paper.".into()
                    },
                    current_step: 1,
                    total_steps,
                    downloaded_bytes: dl,
                    total_bytes: total,
                    speed_bps,
                    progress_pct: pct,
                    steps: make_create_server_steps(
                        &engine_title_c,
                        crossplay_enabled,
                        [
                            (TaskStepState::Active, detail),
                            (TaskStepState::Pending, None),
                            (TaskStepState::Pending, None),
                            (TaskStepState::Pending, None),
                        ],
                    ),
                    done: false,
                });
            },
        )
        .await?;

        // Write EULA
        write_eula(&server_dir, true)?;

        // Step 2: Install Universal Cross-Play stack concurrently (up to 4 parallel downloads + cache reuse)
        let mut crossplay_summary: Option<String> = None;
        if req.crossplay.enabled {
            let events_c = Arc::clone(&self.events);
            let sid_c = server_id.clone();
            let task_id_c = task_id.clone();
            let stage_c = stage_name.clone();
            let engine_title_c = engine_title.clone();
            let engine_build_c = artifact.build_label.clone();
            let crossplay_cache = self.app_data_dir.join("cache").join("crossplay");

            let outcome = install_crossplay_suite(
                &self.http,
                &server_dir,
                &crossplay_cache,
                req.engine,
                &req.minecraft_version,
                &req.crossplay,
                move |upd| {
                    let frac = if upd.total > 0 {
                        (upd.completed as f32 / upd.total as f32).clamp(0.0, 1.0)
                    } else {
                        1.0
                    };
                    let pct = 57.0 + frac * 33.0;
                    events_c.emit_download_progress(DownloadProgressEvent {
                        task_id: task_id_c.clone(),
                        server_id: Some(sid_c.clone()),
                        stage: stage_c.clone(),
                        label: upd.current_item.clone(),
                        next_goal: "Berikutnya: Sinkronkan konfigurasi GeyserMC (non-Xbox/offline), Floodgate, server.properties, dan thread chunk.".into(),
                        current_step: 2,
                        total_steps,
                        downloaded_bytes: 0,
                        total_bytes: None,
                        speed_bps: upd.speed_bps,
                        progress_pct: pct,
                        steps: make_create_server_steps(
                            &engine_title_c,
                            crossplay_enabled,
                            [
                                (TaskStepState::Done, Some(engine_build_c.clone())),
                                (
                                    TaskStepState::Active,
                                    Some(format!("{}/{} plugin selesai", upd.completed, upd.total)),
                                ),
                                (TaskStepState::Pending, None),
                                (TaskStepState::Pending, None),
                            ],
                        ),
                        done: false,
                    });
                },
            )
            .await?;

            crossplay_summary = Some(if outcome.warnings.is_empty() {
                format!("{} plugin terpasang", outcome.installed.len())
            } else {
                format!(
                    "{} terpasang ({} dilewati)",
                    outcome.installed.len(),
                    outcome.warnings.len()
                )
            });
        }

        // Step 3: Write & synchronize all server configs (Cross-Play, Non-Premium/Non-Xbox, Paper chunks)
        self.events.emit_download_progress(DownloadProgressEvent {
            task_id: task_id.clone(),
            server_id: Some(server_id.clone()),
            stage: stage_name.clone(),
            label: "Menyinkronkan server.properties, GeyserMC, Floodgate & Paper chunk threads...".into(),
            next_goal: "Berikutnya: Simpan server ke database AetherCore dan buka dashboard siap Start!".into(),
            current_step: if crossplay_enabled { 3 } else { 2 },
            total_steps,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 94.0,
            steps: make_create_server_steps(
                &engine_title,
                crossplay_enabled,
                [
                    (TaskStepState::Done, Some(artifact.build_label.clone())),
                    (TaskStepState::Done, crossplay_summary.clone()),
                    (TaskStepState::Active, Some("Sync YAML & properties".into())),
                    (TaskStepState::Pending, None),
                ],
            ),
            done: false,
        });

        let now = Utc::now();
        let reserved_tcp: HashSet<u16> = existing.iter().map(|s| s.network.java_port).collect();
        let reserved_udp: HashSet<u16> = existing
            .iter()
            .map(|s| s.crossplay.bedrock_port)
            .collect();
        let safe_ports = suggest_conflict_free_ports(
            req.java_port,
            req.crossplay.bedrock_port,
            &reserved_tcp,
            &reserved_udp,
        );

        let mut crossplay_cfg = req.crossplay;
        crossplay_cfg.bedrock_port = safe_ports.bedrock_port;

        let net = crate::domain::server::NetworkConfig {
            mode: req.network_mode,
            java_port: safe_ports.java_port,
            bedrock_port: safe_ports.bedrock_port,
            upnp_enabled: matches!(
                req.network_mode,
                NetworkMode::AetherDirect | NetworkMode::DirectUpnp
            ),
            ..Default::default()
        };

        let instance = ServerInstance {
            id: server_id.clone(),
            name: req.name.trim().to_string(),
            slug,
            engine: req.engine,
            minecraft_version: req.minecraft_version,
            engine_build: Some(artifact.build_label.clone()),
            server_dir: server_dir.to_string_lossy().into_owned(),
            jar_filename: artifact.filename,
            active_world: "world".to_string(),
            java_path: None,
            motd: req
                .motd
                .filter(|m| !m.trim().is_empty())
                .unwrap_or_else(|| "AetherCore Universal Cross-Play Server".to_string()),
            max_players: req.max_players.unwrap_or(20).clamp(1, 500),
            difficulty: "normal".to_string(),
            gamemode: "survival".to_string(),
            whitelist_enabled: false,
            crossplay: crossplay_cfg,
            performance: req.performance,
            network: net,
            reliability: Default::default(),
            created_at: now,
            updated_at: now,
        };

        let cpu_cores = self.get_host_telemetry().cpu_cores;
        sync_all_server_configs(&instance, cpu_cores)?;
        self.repo.upsert_server(&instance)?;

        // Step 4: Completed
        self.events.emit_download_progress(DownloadProgressEvent {
            task_id,
            server_id: Some(server_id),
            stage: stage_name,
            label: "Server berhasil dibuat dan siap dijalankan!".into(),
            next_goal: "Klik tombol Start di header atas untuk menyalakan server & Playit.gg tunnel.".into(),
            current_step: total_steps,
            total_steps,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 100.0,
            steps: make_create_server_steps(
                &engine_title,
                crossplay_enabled,
                [
                    (TaskStepState::Done, Some(artifact.build_label)),
                    (TaskStepState::Done, crossplay_summary),
                    (TaskStepState::Done, Some("Offline/Non-Xbox & Cross-Play aktif".into())),
                    (TaskStepState::Done, Some("Siap Start".into())),
                ],
            ),
            done: true,
        });

        Ok(instance)
    }

    pub async fn duplicate_server(
        &self,
        source_server_id: &str,
        new_name: &str,
    ) -> DomainResult<ServerInstance> {
        if self.running.read().await.contains_key(source_server_id) {
            return Err(DomainError::Conflict(
                "Stop the server before duplicating to ensure consistent world files".into(),
            ));
        }
        let source = self.require_server(source_server_id)?;
        let base_slug = sanitize_slug(new_name)?;
        let existing = self.repo.list_servers()?;
        let mut slug = base_slug.clone();
        let mut n = 2u32;
        while existing.iter().any(|s| s.slug == slug) {
            slug = format!("{base_slug}-{n}");
            n += 1;
        }

        let dst_dir = self.servers_root_dir().join(&slug);
        let src_dir = PathBuf::from(&source.server_dir);
        let dst_clone = dst_dir.clone();
        tokio::task::spawn_blocking(move || copy_server_tree(&src_dir, &dst_clone))
            .await
            .map_err(|e| DomainError::Internal(format!("Duplicate join error: {e}")))??;

        let reserved_tcp: HashSet<u16> = existing.iter().map(|s| s.network.java_port).collect();
        let reserved_udp: HashSet<u16> = existing
            .iter()
            .map(|s| s.crossplay.bedrock_port)
            .collect();
        let free_ports = suggest_conflict_free_ports(
            source.network.java_port.saturating_add(1),
            source.crossplay.bedrock_port.saturating_add(1),
            &reserved_tcp,
            &reserved_udp,
        );

        let now = Utc::now();
        let mut clone = source;
        clone.id = Uuid::new_v4().to_string();
        clone.name = new_name.trim().to_string();
        clone.slug = slug;
        clone.server_dir = dst_dir.to_string_lossy().into_owned();
        clone.network.java_port = free_ports.java_port;
        clone.network.bedrock_port = free_ports.bedrock_port;
        clone.crossplay.bedrock_port = free_ports.bedrock_port;
        clone.created_at = now;
        clone.updated_at = now;

        let cores = self.get_host_telemetry().cpu_cores;
        sync_all_server_configs(&clone, cores)?;
        self.repo.upsert_server(&clone)?;
        Ok(clone)
    }

    pub async fn delete_server(&self, server_id: &str, delete_files: bool) -> DomainResult<()> {
        if self.running.read().await.contains_key(server_id) {
            return Err(DomainError::Conflict(
                "Stop the server before deleting it".into(),
            ));
        }
        let _ = self.stop_tunnel(server_id).await;
        let server = self.require_server(server_id)?;
        self.repo.delete_server(server_id)?;
        if delete_files {
            let dir = Path::new(&server.server_dir);
            if dir.exists() {
                tokio::fs::remove_dir_all(dir).await?;
            }
        }
        Ok(())
    }

    pub async fn update_server_config(
        &self,
        mut updated: ServerInstance,
    ) -> DomainResult<ServerInstance> {
        validate_port(updated.network.java_port, "Java TCP")?;
        validate_port(updated.crossplay.bedrock_port, "Bedrock UDP")?;
        updated.network.bedrock_port = updated.crossplay.bedrock_port;
        updated.updated_at = Utc::now();

        let previous_net = self.repo.get_server(&updated.id)?.map(|s| s.network);

        // Normalize & resolve explicit Bedrock UDP relay endpoint if configured
        if let Some(raw_ep) = updated
            .network
            .bedrock_relay_endpoint
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let resolved = resolve_advertise_endpoint(raw_ep).await;
            updated.network.bedrock_relay_endpoint = Some(resolved);
        } else {
            updated.network.bedrock_relay_endpoint = None;
        }

        let explicit_advertise = self.resolve_explicit_bedrock_advertise(&updated).await;
        let cores = self.get_host_telemetry().cpu_cores;
        sync_all_server_configs_with_advertise(&updated, cores, &explicit_advertise)?;
        self.repo.upsert_server(&updated)?;

        let is_running = self.running.read().await.contains_key(&updated.id);
        let mode_changed = previous_net
            .as_ref()
            .is_some_and(|n| n.mode != updated.network.mode);
        let bedrock_relay_changed = previous_net.as_ref().is_some_and(|n| {
            n.bedrock_relay_mode != updated.network.bedrock_relay_mode
                || n.bedrock_relay_endpoint != updated.network.bedrock_relay_endpoint
        });

        if mode_changed || bedrock_relay_changed {
            let _ = self.stop_tunnel(&updated.id).await;
            if is_running {
                let _ = self
                    .start_tunnel_for_server_with_preflight(&updated, None, explicit_advertise)
                    .await;
                if updated.crossplay.enabled && updated.crossplay.install_geyser {
                    if let Some(handle) = self.running.read().await.get(&updated.id).cloned() {
                        let _ = handle.send_command("geyser reload").await;
                    }
                }
            } else {
                let idle = build_idle_tunnel_status(&updated);
                self.tunnel_snapshots
                    .write()
                    .await
                    .insert(updated.id.clone(), idle.clone());
                self.events.emit_tunnel_status(idle);
            }
        } else if !is_running {
            let idle = build_idle_tunnel_status(&updated);
            self.tunnel_snapshots
                .write()
                .await
                .insert(updated.id.clone(), idle.clone());
            self.events.emit_tunnel_status(idle);
        }

        // Hot-reload notice if server is running
        if is_running {
            let note = self
                .logs
                .push(
                    &updated.id,
                    LogLevel::System,
                    if mode_changed || bedrock_relay_changed {
                        "[AetherCore] Pengaturan jaringan & Bedrock Relay diperbarui live (geyser reload dikirim).".into()
                    } else {
                        "[AetherCore] Configuration synced to disk. Some settings (ports, RAM, world) apply on next restart.".into()
                    },
                )
                .await;
            self.events.emit_console_log(note);
        }

        Ok(updated)
    }

    // =========================================================================
    // Server Runtime Lifecycle (Start, Stop, Safe Restart, Kill, Console, Players)
    // =========================================================================

    pub async fn start_server(self: &Arc<Self>, server_id: &str) -> DomainResult<()> {
        if self.running.read().await.contains_key(server_id) {
            return Err(DomainError::Conflict("Server is already running".into()));
        }

        self.nxs_warning_logged.lock().await.remove(server_id);
        let mut server = self.require_server(server_id)?;

        // 1. Apply any pending staged mod/plugin operations atomically before JVM boots
        let applied = apply_all_staged_operations(self.repo.as_ref(), &server)?;
        if applied > 0 {
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server.id.clone(),
                count: 0,
            });
            let line = self
                .logs
                .push(
                    server_id,
                    LogLevel::System,
                    format!("[AetherCore] Applied {applied} staged mod/plugin change(s) atomically."),
                )
                .await;
            self.events.emit_console_log(line);
        }

        // 2. Pre-Flight Live OS Port Guard: detect external Minecraft/process conflicts before JVM boots!
        let mut ports_reassigned = false;
        let all_servers = self.repo.list_servers().unwrap_or_default();
        let other_tcp: HashSet<u16> = all_servers
            .iter()
            .filter(|s| s.id != server.id)
            .map(|s| s.network.java_port)
            .collect();
        let other_udp: HashSet<u16> = all_servers
            .iter()
            .filter(|s| s.id != server.id)
            .map(|s| s.crossplay.bedrock_port)
            .collect();

        if !is_tcp_port_free(server.network.java_port) {
            let old_port = server.network.java_port;
            if let Some(new_port) = find_free_tcp_port(old_port.saturating_add(1), &other_tcp) {
                server.network.java_port = new_port;
                ports_reassigned = true;
                let line = self
                    .logs
                    .push(
                        server_id,
                        LogLevel::Warn,
                        format!(
                            "[AetherCore Port Guard] TCP port {old_port} sedang dipakai server/aplikasi lain — otomatis dipindah ke port bebas {new_port}!"
                        ),
                    )
                    .await;
                self.events.emit_console_log(line);
            } else {
                return Err(DomainError::Conflict(format!(
                    "TCP port {old_port} is already in use and no fallback port could be allocated"
                )));
            }
        }

        if server.crossplay.enabled
            && server.crossplay.install_geyser
            && !is_udp_port_free(server.crossplay.bedrock_port)
        {
            let old_port = server.crossplay.bedrock_port;
            if let Some(new_port) = find_free_udp_port(old_port.saturating_add(1), &other_udp) {
                server.crossplay.bedrock_port = new_port;
                server.network.bedrock_port = new_port;
                ports_reassigned = true;
                let line = self
                    .logs
                    .push(
                        server_id,
                        LogLevel::Warn,
                        format!(
                            "[AetherCore Port Guard] Bedrock UDP port {old_port} sedang dipakai proses lain — otomatis dipindah ke port bebas {new_port}!"
                        ),
                    )
                    .await;
                self.events.emit_console_log(line);
            }
        }

        if ports_reassigned {
            server.updated_at = Utc::now();
            self.repo.upsert_server(&server)?;
        }

        // 3. Resolve or auto-provision the exact Eclipse Temurin JDK required by this Minecraft version
        let java_info = self.resolve_java_for_server(&server).await?;

        // 3b. Auto-Heal unstable ViaVersion/ViaBackwards/ViaRewind SNAPSHOT builds on existing servers
        // to prevent `DecoderException: Failed to decode packet 'serverbound/minecraft:container_click'` crafting crashes!
        if server.crossplay.enabled && server.crossplay.install_viaversion {
            let crossplay_cache = self.app_data_dir.join("cache").join("crossplay");
            match heal_unstable_via_snapshots(
                &self.http,
                Path::new(&server.server_dir),
                &crossplay_cache,
                server.engine,
                &server.minecraft_version,
            )
            .await
            {
                Ok(healed) if !healed.is_empty() => {
                    let msg = format!(
                        "[AetherCore Auto-Fix] Mengganti plugin Via SNAPSHOT ke rilis STABLE (anti-crash crafting): {}",
                        healed.join(", ")
                    );
                    let line = self.logs.push(server_id, LogLevel::System, msg).await;
                    self.events.emit_console_log(line);
                }
                Ok(_) => {}
                Err(e) => {
                    tracing::warn!("Via snapshot auto-heal skipped: {e}");
                }
            }
        }

        // 3c. Auto-Deploy bundled AetherCoreClickGuard.jar on all plugin-capable servers
        // (Paper/Purpur/Folia/Spigot/CraftBukkit) so malformed `serverbound/minecraft:container_click`
        // packets from any client (Java/Bedrock/Rust/modded) are rescued cleanly into authoritative
        // server clicks instead of disconnecting players with DecoderException.
        if server.engine.supports_plugins() {
            match ensure_click_guard_plugin(Path::new(&server.server_dir), server.engine) {
                Ok(true) => {
                    let msg = "[AetherCore ClickGuard] Memasang proteksi anti-crash crafting (AetherCoreClickGuard v1.0.0) agar pemain tidak terpental saat menaruh stick/blok di crafting table maupun inventory.".to_string();
                    let line = self.logs.push(server_id, LogLevel::System, msg).await;
                    self.events.emit_console_log(line);
                }
                Ok(false) => {}
                Err(e) => {
                    tracing::warn!("AetherCoreClickGuard auto-deploy skipped: {e}");
                }
            }
        }

        // 3d. Auto-Heal legacy pre-26.1 world datapacks (e.g. WorldPainter `worldpainter.zip` custom height)
        // to valid Minecraft 26.1–26.4+ `dimension_type` JSON before JVM boots so Paper/Vanilla never crashes
        // with `No key has_ender_dragon_fight in MapLike` / `Failed to load datapacks`.
        let active_world_dir = Path::new(&server.server_dir).join(&server.active_world);
        self.heal_world_datapacks_with_logs(
            server_id,
            &active_world_dir,
            &server.minecraft_version,
        )
        .await;

        // 4. Pre-Flight NAT / UPnP / NAT-PMP BEFORE writing Geyser config & booting JVM!
        // Ensures router port mappings (especially Bedrock WebRTC UDP `19232`) exist BEFORE
        // Geyser binds UDP `19232` and registers with Warden NXS, preventing `Door (InitialConnection-83)`.
        let bedrock_port_opt = server
            .crossplay
            .enabled
            .then_some(server.crossplay.bedrock_port);
        let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);
        let preflight_nat: Option<DirectNetworkReport> = if matches!(
            server.network.mode,
            NetworkMode::AetherDirect | NetworkMode::DirectUpnp
        ) {
            tokio::time::timeout(
                Duration::from_secs(5),
                discover_and_map_direct(server.network.java_port, bedrock_port_opt),
            )
            .await
            .ok()
        } else {
            None
        };

        let explicit_relay = self.resolve_explicit_bedrock_relay_str(&server).await;
        let advertised_endpoints = build_geyser_advertise_addresses(
            preflight_nat.as_ref(),
            webrtc_port,
            explicit_relay.as_deref(),
        );

        if let Some(ref rep) = preflight_nat {
            self.emit_nat_diagnostic_logs(server_id, rep, webrtc_port, &advertised_endpoints)
                .await;
        }

        // 5. Sync configs (including exact Geyser `advertise-addresses`) + generate optimized JVM flags
        let telemetry = self.get_host_telemetry();
        sync_all_server_configs_with_advertise(&server, telemetry.cpu_cores, &advertised_endpoints)?;
        let world_max_height = detect_world_max_height(&active_world_dir);
        if world_max_height > 384 {
            let line = self
                .logs
                .push(
                    server_id,
                    LogLevel::System,
                    format!(
                        "[AetherCore Anti-Lag] Dunia tinggi ({world_max_height} blok) terdeteksi pada '{}' — mengaktifkan chunk pacing adaptif (9 chunks/dtk), kompresi libdeflate lvl 7, vertical entity tracking-range-y, & mob-cap anti-flood (Java & Bedrock).",
                        server.active_world
                    ),
                )
                .await;
            self.events.emit_console_log(line);
        }
        let (_rec, safe_max_mb) = self.hardware.recommended_ram_bounds_mb();
        let jvm_args = build_jvm_flags(&server.performance, java_info.major_version, safe_max_mb)?;

        // 6. Acquire OS anti-sleep if enabled
        if server.reliability.anti_sleep_enabled {
            self.anti_sleep.acquire();
        }

        // 7. Start networking stack (AetherNet Mandiri + optional Bedrock CGNAT Booster / Playit / UPnP)
        if let Err(e) = self
            .start_tunnel_for_server_with_preflight(&server, preflight_nat, advertised_endpoints)
            .await
        {
            let warn = self
                .logs
                .push(
                    server_id,
                    LogLevel::Warn,
                    format!("[AetherCore Tunnel] Gagal menyalakan tunnel otomatis: {e}"),
                )
                .await;
            self.events.emit_console_log(warn);
        }

        let boot_line = self
            .logs
            .push(
                server_id,
                LogLevel::System,
                format!(
                    "[AetherCore] Booting {} ({} {}) on TCP :{} / UDP :{} with Java {} [{}]...",
                    server.name,
                    server.engine.as_str(),
                    server.minecraft_version,
                    server.network.java_port,
                    server.crossplay.bedrock_port,
                    java_info.major_version,
                    jvm_args.join(" ")
                ),
            )
            .await;
        self.events.emit_console_log(boot_line);

        let observer: Arc<dyn RunnerObserver> = Arc::new(ServiceRunnerObserver {
            service: Arc::downgrade(self),
        });

        let handle = spawn_jvm_server(
            server.id.clone(),
            PathBuf::from(&server.server_dir),
            java_info.path,
            jvm_args,
            server.jar_filename.clone(),
            server.crossplay.floodgate_prefix.clone(),
            Arc::clone(&self.logs),
            observer,
        )
        .await;

        match handle {
            Ok(h) => {
                self.running.write().await.insert(server.id.clone(), h);
                Ok(())
            }
            Err(e) => {
                if server.reliability.anti_sleep_enabled {
                    self.anti_sleep.release();
                }
                Err(e)
            }
        }
    }

    async fn resolve_java_for_server(&self, server: &ServerInstance) -> DomainResult<JavaRuntimeInfo> {
        let required_major = required_java_major(&server.minecraft_version);

        if let Some(custom_path) = &server.java_path {
            if let Some(info) = probe_java_binary(Path::new(custom_path), false) {
                if info.major_version >= required_major {
                    return Ok(info);
                }
                let warn = self
                    .logs
                    .push(
                        &server.id,
                        LogLevel::Warn,
                        format!(
                            "[AetherCore] Java kustom ({}) adalah Java {}, sedangkan Minecraft {} wajib Java {}+ — otomatis memilih Java {}+...",
                            custom_path,
                            info.major_version,
                            server.minecraft_version,
                            required_major,
                            required_major
                        ),
                    )
                    .await;
                self.events.emit_console_log(warn);
            }
        }

        let detected = self.detect_java();
        if let Some(best) = select_best_java(&detected, required_major) {
            return Ok(best);
        }

        // Automatically download matching Eclipse Temurin LTS JDK (e.g. JDK 25 for MC 26.1+, JDK 21 for 1.20.5-1.21.x)
        let line = self
            .logs
            .push(
                &server.id,
                LogLevel::System,
                format!(
                    "[AetherCore] Minecraft {} membutuhkan Java {}+ — mengunduh Eclipse Temurin JDK {} secara otomatis...",
                    server.minecraft_version, required_major, required_major
                ),
            )
            .await;
        self.events.emit_console_log(line);
        self.provision_java(required_major).await
    }

    pub async fn stop_server(&self, server_id: &str) -> DomainResult<()> {
        let Some(handle) = self.running.read().await.get(server_id).cloned() else {
            return Ok(());
        };
        handle.manual_stop_requested.store(true, Ordering::SeqCst);
        *handle.status.write().await = ServerStatus::Stopping;
        self.events.emit_server_status(ServerStatusEvent {
            server_id: server_id.to_string(),
            status: ServerStatus::Stopping,
        });

        let _ = handle.send_command("stop").await;

        // Wait up to 30 seconds for clean save & exit
        for _ in 0..60 {
            tokio::time::sleep(Duration::from_millis(500)).await;
            if !self.running.read().await.contains_key(server_id) {
                let _ = self.stop_tunnel(server_id).await;
                return Ok(());
            }
        }

        // Fallback force kill if hung
        handle.request_kill().await;
        let _ = self.stop_tunnel(server_id).await;
        Ok(())
    }

    pub async fn restart_server(self: &Arc<Self>, server_id: &str) -> DomainResult<()> {
        self.events.emit_server_status(ServerStatusEvent {
            server_id: server_id.to_string(),
            status: ServerStatus::Restarting,
        });
        if self.running.read().await.contains_key(server_id) {
            self.stop_server(server_id).await?;
            // Give OS file descriptors a short beat to release cleanly on Windows/Linux
            tokio::time::sleep(Duration::from_millis(750)).await;
        }
        self.start_server(server_id).await
    }

    pub async fn kill_server(&self, server_id: &str) -> DomainResult<()> {
        if let Some(handle) = self.running.read().await.get(server_id).cloned() {
            handle.request_kill().await;
        }
        let _ = self.stop_tunnel(server_id).await;
        Ok(())
    }

    pub async fn send_console_command(&self, server_id: &str, command: &str) -> DomainResult<()> {
        let clean = sanitize_console_command(command)?;
        let handle = self
            .running
            .read()
            .await
            .get(server_id)
            .cloned()
            .ok_or_else(|| DomainError::Conflict("Server is offline".into()))?;

        let echo = self
            .logs
            .push(server_id, LogLevel::System, format!("> {clean}"))
            .await;
        self.events.emit_console_log(echo);
        handle.send_command(&clean).await
    }

    pub async fn get_console_logs(&self, server_id: &str, limit: usize) -> Vec<ConsoleLogLine> {
        self.logs.get_recent(server_id, limit).await
    }

    pub async fn export_console_logs(&self, server_id: &str, dest_path: &Path) -> DomainResult<usize> {
        let lines = self.logs.get_recent(server_id, 5000).await;
        let content = lines
            .iter()
            .map(|l| format!("[{}] [{:?}] {}", l.timestamp.to_rfc3339(), l.level, l.clean))
            .collect::<Vec<_>>()
            .join("\n");
        tokio::fs::write(dest_path, content).await?;
        Ok(lines.len())
    }

    pub async fn player_action(
        &self,
        server_id: &str,
        action: &str,
        player: &str,
        extra: Option<&str>,
    ) -> DomainResult<()> {
        let safe_player = sanitize_console_command(player)?;
        if safe_player.contains(char::is_whitespace) {
            return Err(DomainError::Validation("Invalid player username".into()));
        }
        let cmd = match action {
            "kick" => match extra.filter(|s| !s.trim().is_empty()) {
                Some(reason) => format!("kick {safe_player} {}", sanitize_console_command(reason)?),
                None => format!("kick {safe_player} Kicked by AetherCore operator"),
            },
            "ban" => match extra.filter(|s| !s.trim().is_empty()) {
                Some(reason) => format!("ban {safe_player} {}", sanitize_console_command(reason)?),
                None => format!("ban {safe_player} Banned by AetherCore operator"),
            },
            "op" => format!("op {safe_player}"),
            "deop" => format!("deop {safe_player}"),
            "whitelist-add" => format!("whitelist add {safe_player}"),
            "whitelist-remove" => format!("whitelist remove {safe_player}"),
            "tp" => {
                let target = sanitize_console_command(extra.unwrap_or("0 100 0"))?;
                format!("tp {safe_player} {target}")
            }
            _ => {
                return Err(DomainError::Validation(format!(
                    "Unsupported player action: {action}"
                )))
            }
        };
        self.send_console_command(server_id, &cmd).await
    }

    // =========================================================================
    // Role & Permission System (Owner, Admin, Moderator, Survival & Custom)
    // =========================================================================

    pub fn get_server_roles_state(&self, server_id: &str) -> DomainResult<ServerRolesState> {
        let server = self.require_server(server_id)?;
        let roles = self.repo.list_roles(server_id)?;
        let assignments = self.repo.list_player_roles(server_id)?;
        let luckperms_installed =
            has_luckperms_installed(Path::new(&server.server_dir), server.engine);
        Ok(ServerRolesState {
            luckperms_installed,
            catalog: permission_catalog(),
            roles,
            assignments,
        })
    }

    pub async fn upsert_server_role(
        &self,
        server_id: &str,
        req: UpsertRoleRequest,
    ) -> DomainResult<ServerRole> {
        let _server = self.require_server(server_id)?;
        let name = req.name.trim();
        if name.is_empty() || name.len() > 32 {
            return Err(DomainError::Validation(
                "Nama role harus 1–32 karakter".into(),
            ));
        }

        let existing = self.repo.list_roles(server_id)?;
        let existing_match = req
            .id
            .as_deref()
            .and_then(|id| existing.iter().find(|r| r.id == id));

        let valid_keys: HashSet<String> =
            permission_catalog().into_iter().map(|p| p.key).collect();

        let (id, slug, is_owner, is_default, permissions) = if let Some(prev) = existing_match {
            let perms = if prev.is_owner {
                // Owner always retains full unrestricted permissions
                permission_catalog().into_iter().map(|p| p.key).collect()
            } else {
                req.permissions
                    .into_iter()
                    .filter(|k| valid_keys.contains(k))
                    .collect()
            };
            (
                prev.id.clone(),
                prev.slug.clone(),
                prev.is_owner,
                prev.is_default,
                perms,
            )
        } else {
            let base_slug = sanitize_slug(name)?;
            let mut candidate = base_slug.clone();
            let mut n = 2u32;
            while existing.iter().any(|r| r.slug == candidate) {
                candidate = format!("{base_slug}-{n}");
                n += 1;
            }
            let perms = req
                .permissions
                .into_iter()
                .filter(|k| valid_keys.contains(k))
                .collect();
            (Uuid::new_v4().to_string(), candidate, false, false, perms)
        };

        let color = {
            let trimmed = req.color.trim();
            if trimmed.starts_with('#') && (trimmed.len() == 7 || trimmed.len() == 4) {
                trimmed.to_string()
            } else {
                "#38BDF8".to_string()
            }
        };

        let role = ServerRole {
            id,
            server_id: server_id.to_string(),
            name: name.to_string(),
            slug,
            color,
            prefix: req.prefix.chars().take(24).collect(),
            is_owner,
            is_default,
            permissions,
            updated_at: Utc::now(),
        };

        self.repo.upsert_role(&role)?;
        let _ = self.sync_server_roles(server_id).await;
        Ok(role)
    }

    pub async fn delete_server_role(&self, server_id: &str, role_id: &str) -> DomainResult<()> {
        let _server = self.require_server(server_id)?;
        self.repo.delete_role(server_id, role_id)?;
        let _ = self.sync_server_roles(server_id).await;
        Ok(())
    }

    pub async fn assign_player_role(
        &self,
        server_id: &str,
        username: &str,
        role_id: &str,
    ) -> DomainResult<RoleSyncReport> {
        let _server = self.require_server(server_id)?;
        let clean_name = sanitize_mc_username(username).ok_or_else(|| {
            DomainError::Validation(
                "Username Minecraft tidak valid (gunakan huruf, angka, _, ., atau - maks 32 karakter)".into(),
            )
        })?;
        // Ensure default roles exist before assigning
        let _ = self.repo.list_roles(server_id)?;
        self.repo
            .assign_player_role(server_id, &clean_name, role_id)?;
        self.sync_server_roles(server_id).await
    }

    pub async fn remove_player_role(
        &self,
        server_id: &str,
        username: &str,
    ) -> DomainResult<RoleSyncReport> {
        let server = self.require_server(server_id)?;
        let clean_name = sanitize_mc_username(username)
            .ok_or_else(|| DomainError::Validation("Username Minecraft tidak valid".into()))?;
        self.repo.remove_player_role(server_id, &clean_name)?;

        let luckperms_installed =
            has_luckperms_installed(Path::new(&server.server_dir), server.engine);

        if let Some(handle) = self.running.read().await.get(server_id).cloned() {
            let _ = handle.send_command(&format!("deop {clean_name}")).await;
            if luckperms_installed {
                tokio::time::sleep(Duration::from_millis(40)).await;
                let _ = handle
                    .send_command(&format!("lp user {clean_name} parent set default"))
                    .await;
            }
            Ok(RoleSyncReport {
                applied_live: true,
                luckperms_installed,
                commands_dispatched: if luckperms_installed { 2 } else { 1 },
                message: format!("{clean_name} dikembalikan ke role Survival biasa secara live."),
            })
        } else {
            Ok(RoleSyncReport {
                applied_live: false,
                luckperms_installed,
                commands_dispatched: 0,
                message: format!(
                    "{clean_name} dihapus dari daftar role khusus (akan aktif saat server berjalan)."
                ),
            })
        }
    }

    pub async fn sync_server_roles(&self, server_id: &str) -> DomainResult<RoleSyncReport> {
        let server = self.require_server(server_id)?;
        let roles = self.repo.list_roles(server_id)?;
        let assignments = self.repo.list_player_roles(server_id)?;
        let luckperms_installed =
            has_luckperms_installed(Path::new(&server.server_dir), server.engine);

        let commands = build_role_sync_commands(&roles, &assignments, luckperms_installed);

        let Some(handle) = self.running.read().await.get(server_id).cloned() else {
            return Ok(RoleSyncReport {
                applied_live: false,
                luckperms_installed,
                commands_dispatched: 0,
                message: "Konfigurasi role tersimpan. Akan otomatis diterapkan saat server dinyalakan."
                    .into(),
            });
        };

        let mut dispatched = 0usize;
        for cmd in &commands {
            if handle.send_command(cmd).await.is_ok() {
                dispatched += 1;
            }
            tokio::time::sleep(Duration::from_millis(35)).await;
        }

        let message = if luckperms_installed {
            format!(
                "Sinkronisasi selesai: {} role & {} pemain diterapkan live via LuckPerms + OP.",
                roles.len(),
                assignments.len()
            )
        } else {
            format!(
                "Sinkronisasi OP/De-OP selesai untuk {} pemain. Pasang LuckPerms 1-klik agar izin granular Admin/Moderator aktif penuh!",
                assignments.len()
            )
        };

        Ok(RoleSyncReport {
            applied_live: true,
            luckperms_installed,
            commands_dispatched: dispatched,
            message,
        })
    }

    pub async fn install_luckperms(&self, server_id: &str) -> DomainResult<bool> {
        self.install_curated_tool(server_id, "luckperms").await
    }

    // =========================================================================
    // Networking, Playit.gg Tunnel, UPnP IGD & Port Diagnostics
    // =========================================================================

    pub async fn get_tunnel_status(&self, server_id: &str) -> DomainResult<TunnelStatus> {
        if let Some(snap) = self.tunnel_snapshots.read().await.get(server_id).cloned() {
            return Ok(snap);
        }
        let server = self.require_server(server_id)?;
        Ok(build_idle_tunnel_status(&server))
    }

    pub async fn start_tunnel(&self, server_id: &str) -> DomainResult<TunnelStatus> {
        let server = self.require_server(server_id)?;
        let explicit_advertise = self.resolve_explicit_bedrock_advertise(&server).await;
        self.start_tunnel_for_server_with_preflight(&server, None, explicit_advertise)
            .await
    }

    async fn resolve_explicit_bedrock_relay_str(&self, server: &ServerInstance) -> Option<String> {
        match server.network.bedrock_relay_mode {
            BedrockRelayMode::AutoP2p => None,
            BedrockRelayMode::PlayitUdpHybrid | BedrockRelayMode::CustomUdp => {
                let raw = server
                    .network
                    .bedrock_relay_endpoint
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())?;
                Some(resolve_advertise_endpoint(raw).await)
            }
        }
    }

    async fn resolve_explicit_bedrock_advertise(&self, server: &ServerInstance) -> Vec<String> {
        let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);
        let relay = self.resolve_explicit_bedrock_relay_str(server).await;
        build_geyser_advertise_addresses(None, webrtc_port, relay.as_deref())
    }

    async fn emit_nat_diagnostic_logs(
        &self,
        server_id: &str,
        report: &DirectNetworkReport,
        webrtc_port: u16,
        advertised: &[String],
    ) {
        let pub_ip = report
            .stun_public_ip
            .or(report.router_wan_ip)
            .map(|ip| ip.to_string())
            .unwrap_or_else(|| "tidak terdeteksi".into());
        let mapper = report
            .mapper_used
            .as_deref()
            .unwrap_or("tidak ada respon UPnP/NAT-PMP");
        let ipv6_str = report
            .global_ipv6
            .map(|v6| v6.to_string())
            .unwrap_or_else(|| "tidak aktif".into());
        let adv_str = if advertised.is_empty() {
            "STUN otomatis (P2P)".to_string()
        } else {
            advertised.join(", ")
        };
        let summary = format!(
            "[AetherNet NAT] Topologi: {} | IP Publik: {} | Mapper: {} (WebRTC UDP {}: {}) | IPv6: {} | Geyser Advertise: {}",
            report.nat_topology.display_label(),
            pub_ip,
            mapper,
            webrtc_port,
            if report.webrtc_udp_mapped { "Mapped ✓" } else { "Belum terbuka" },
            ipv6_str,
            adv_str,
        );
        let level = if build_bedrock_nat_warning(report, webrtc_port, advertised).is_some() {
            LogLevel::Warn
        } else {
            LogLevel::System
        };
        let line = self.logs.push(server_id, level, summary).await;
        self.events.emit_console_log(line);

        if let Some(fw) = detect_local_firewall_warning(webrtc_port) {
            let fw_line = self
                .logs
                .push(server_id, LogLevel::Warn, format!("[AetherNet Firewall] {fw}"))
                .await;
            self.events.emit_console_log(fw_line);
        }
    }

    async fn start_bedrock_udp_booster_sidecar(
        &self,
        server: &ServerInstance,
        auto_handle: Arc<AutonomousNetworkHandle>,
    ) -> DomainResult<()> {
        if let Some(old_relay) = self.bedrock_relays.write().await.remove(&server.id) {
            old_relay.stop().await;
        }
        let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);
        let task_id = format!("playit-bedrock-{}", server.id);
        let events_dl = Arc::clone(&self.events);
        let sid_dl = server.id.clone();
        let task_id_c = task_id.clone();

        let bin = ensure_playit_binary(&self.http, &self.bin_dir(), move |dl, total, speed_bps| {
            let pct = total
                .filter(|&t| t > 0)
                .map(|t| (dl as f32 / t as f32) * 100.0)
                .unwrap_or(40.0);
            events_dl.emit_download_progress(DownloadProgressEvent {
                task_id: task_id_c.clone(),
                server_id: Some(sid_dl.clone()),
                stage: "Bedrock CGNAT UDP Booster".into(),
                label: "Mengunduh agen UDP ringan untuk Bedrock 4G/5G...".into(),
                next_goal: format!(
                    "Berikutnya: Menyalakan forward UDP ke port lokal {webrtc_port} agar HP seluler bebas error Door."
                ),
                current_step: 1,
                total_steps: 2,
                downloaded_bytes: dl,
                total_bytes: total,
                speed_bps,
                progress_pct: pct,
                steps: vec![
                    TaskStepStatus {
                        title: "Unduh Binary Agen UDP".into(),
                        state: TaskStepState::Active,
                        detail: Some(format!("{:.1} MB", dl as f64 / 1_048_576.0)),
                    },
                    TaskStepStatus {
                        title: format!("Hubungkan Bedrock WebRTC UDP :{webrtc_port}"),
                        state: TaskStepState::Pending,
                        detail: None,
                    },
                ],
                done: false,
            });
        })
        .await?;

        self.events.emit_download_progress(DownloadProgressEvent {
            task_id,
            server_id: Some(server.id.clone()),
            stage: "Bedrock CGNAT UDP Booster".into(),
            label: "Bedrock CGNAT UDP Booster siap!".into(),
            next_goal: "Menghubungkan jalur UDP publik untuk Bedrock...".into(),
            current_step: 2,
            total_steps: 2,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 100.0,
            steps: vec![],
            done: true,
        });

        let secret_path = Path::new(&server.server_dir)
            .join(".aethercore")
            .join("playit.toml");
        let repo_c = Arc::clone(&self.repo);
        let logs_c = Arc::clone(&self.logs);
        let events_c = Arc::clone(&self.events);
        let running_c = Arc::clone(&self.running);
        let sid_cb = server.id.clone();
        let last_applied = Arc::new(Mutex::new(
            server
                .network
                .bedrock_relay_endpoint
                .clone()
                .unwrap_or_default(),
        ));

        let relay_handle = start_playit_bedrock_udp_booster(
            server.id.clone(),
            self.http.clone(),
            &bin,
            &secret_path,
            server.network.java_port,
            webrtc_port,
            move |upd| {
                let auto_h = Arc::clone(&auto_handle);
                let repo = Arc::clone(&repo_c);
                let logs = Arc::clone(&logs_c);
                let events = Arc::clone(&events_c);
                let running = Arc::clone(&running_c);
                let sid = sid_cb.clone();
                let applied_guard = Arc::clone(&last_applied);
                tokio::spawn(async move {
                    if let Some(raw_ep) = upd.public_udp_endpoint {
                        let resolved = resolve_advertise_endpoint(&raw_ep).await;
                        auto_h
                            .set_bedrock_advertised_endpoints(
                                vec![resolved.clone()],
                                Some(format!("Bedrock CGNAT Booster Aktif ({resolved})")),
                            )
                            .await;

                        let changed = {
                            let mut prev = applied_guard.lock().await;
                            if *prev != resolved {
                                *prev = resolved.clone();
                                true
                            } else {
                                false
                            }
                        };

                        if let Ok(Some(mut srv)) = repo.get_server(&sid) {
                            if srv.network.bedrock_relay_endpoint.as_deref() != Some(&resolved) {
                                srv.network.bedrock_relay_endpoint = Some(resolved.clone());
                                srv.updated_at = Utc::now();
                                let _ = repo.upsert_server(&srv);
                            }
                            let _ = sync_geyser_config_with_advertise(
                                &srv,
                                std::slice::from_ref(&resolved),
                            );
                            if changed {
                                let msg = format!(
                                    "[AetherNet Bedrock Booster] Jalur UDP publik aktif ({resolved} -> lokal :{webrtc_port}). Menerapkan ke Geyser (geyser reload) — Bedrock 4G/5G siap masuk tanpa error 'Door'!"
                                );
                                let line = logs.push(&sid, LogLevel::System, msg).await;
                                events.emit_console_log(line);
                                if let Some(run_h) = running.read().await.get(&sid).cloned() {
                                    let _ = run_h.send_command("geyser reload").await;
                                }
                            }
                        }
                    } else if upd.claim_url.is_some() {
                        auto_h
                            .set_bedrock_booster_claim(upd.claim_url.clone(), Some(upd.message))
                            .await;
                    }
                });
            },
        )
        .await?;

        self.bedrock_relays
            .write()
            .await
            .insert(server.id.clone(), relay_handle);
        Ok(())
    }

    async fn start_tunnel_for_server_with_preflight(
        &self,
        server: &ServerInstance,
        preflight_nat: Option<DirectNetworkReport>,
        initial_advertised: Vec<String>,
    ) -> DomainResult<TunnelStatus> {
        match server.network.mode {
            NetworkMode::AetherDirect => {
                if let Some(old_playit) = self.tunnels.write().await.remove(&server.id) {
                    old_playit.stop().await;
                }
                if let Some(existing) = self.autonomous_tunnels.read().await.get(&server.id).cloned()
                {
                    if server.crossplay.enabled
                        && server.network.bedrock_relay_mode == BedrockRelayMode::PlayitUdpHybrid
                        && !self.bedrock_relays.read().await.contains_key(&server.id)
                    {
                        let _ = self
                            .start_bedrock_udp_booster_sidecar(server, Arc::clone(&existing))
                            .await;
                    }
                    return Ok(existing.status.read().await.clone());
                }

                let bedrock = server
                    .crossplay
                    .enabled
                    .then_some(server.crossplay.bedrock_port);
                let events_c = Arc::clone(&self.events);
                let snapshots_c = Arc::clone(&self.tunnel_snapshots);
                let logs_c = Arc::clone(&self.logs);
                let repo_net = Arc::clone(&self.repo);
                let running_net = Arc::clone(&self.running);
                let auto_net = Arc::clone(&self.autonomous_tunnels);
                let nxs_warn_net = Arc::clone(&self.nxs_warning_logged);
                let events_net = Arc::clone(&self.events);
                let logs_net = Arc::clone(&self.logs);
                let sid_c = server.id.clone();
                let sid_cb = server.id.clone();
                let sid_net = server.id.clone();
                let announced = Arc::new(std::sync::atomic::AtomicBool::new(false));
                let announced_c = Arc::clone(&announced);

                let handle = start_autonomous_network(
                    server.id.clone(),
                    self.http.clone(),
                    server.network.java_port,
                    bedrock,
                    preflight_nat,
                    initial_advertised,
                    move |status| {
                        events_c.emit_tunnel_status(status.clone());
                        let snaps = Arc::clone(&snapshots_c);
                        let logs = Arc::clone(&logs_c);
                        let events = Arc::clone(&events_c);
                        let sid = sid_cb.clone();
                        let announced_flag = Arc::clone(&announced_c);
                        tokio::spawn(async move {
                            snaps.write().await.insert(sid.clone(), status.clone());
                            if status.active
                                && status.java_endpoint.is_some()
                                && !announced_flag.swap(true, std::sync::atomic::Ordering::SeqCst)
                            {
                                let ep = status.java_endpoint.as_deref().unwrap_or("-");
                                let region = status
                                    .relay_region
                                    .as_deref()
                                    .unwrap_or("Direct / Auto");
                                let ping = status
                                    .latency_ms
                                    .map(|m| format!(" ({m} ms)"))
                                    .unwrap_or_default();
                                let line = logs
                                    .push(
                                        &sid,
                                        LogLevel::System,
                                        format!(
                                            "[AetherNet Mandiri] Publik aktif tanpa website! Java/TLauncher/Rust: {ep} via {region}{ping}"
                                        ),
                                    )
                                    .await;
                                events.emit_console_log(line);
                            }
                        });
                    },
                    move |fresh_report, reason| {
                        let repo = Arc::clone(&repo_net);
                        let running = Arc::clone(&running_net);
                        let auto_map = Arc::clone(&auto_net);
                        let nxs_warn = Arc::clone(&nxs_warn_net);
                        let events = Arc::clone(&events_net);
                        let logs = Arc::clone(&logs_net);
                        let sid = sid_net.clone();
                        tokio::spawn(async move {
                            nxs_warn.lock().await.remove(&sid);
                            let Ok(Some(srv)) = repo.get_server(&sid) else {
                                return;
                            };
                            let webrtc_port = compute_webrtc_port(srv.crossplay.bedrock_port);
                            let explicit_relay = match srv.network.bedrock_relay_mode {
                                BedrockRelayMode::AutoP2p => None,
                                BedrockRelayMode::PlayitUdpHybrid | BedrockRelayMode::CustomUdp => {
                                    match srv
                                        .network
                                        .bedrock_relay_endpoint
                                        .as_deref()
                                        .map(str::trim)
                                        .filter(|s| !s.is_empty())
                                    {
                                        Some(raw) => Some(resolve_advertise_endpoint(raw).await),
                                        None => None,
                                    }
                                }
                            };
                            let advertised = build_geyser_advertise_addresses(
                                Some(&fresh_report),
                                webrtc_port,
                                explicit_relay.as_deref(),
                            );

                            if !advertised.is_empty() {
                                if let Some(h) = auto_map.read().await.get(&sid).cloned() {
                                    let label = format!(
                                        "NetherNet 4G/5G Ready (UDP -> {})",
                                        advertised.join(", ")
                                    );
                                    h.set_bedrock_advertised_endpoints(
                                        advertised.clone(),
                                        Some(label),
                                    )
                                    .await;
                                }
                            }

                            let pub_ip = fresh_report
                                .stun_public_ip
                                .or(fresh_report.router_wan_ip)
                                .map(|ip| ip.to_string())
                                .unwrap_or_else(|| "belum terdeteksi".into());
                            let ipv6_str = fresh_report
                                .global_ipv6
                                .map(|ip| ip.to_string())
                                .unwrap_or_else(|| "tidak aktif".into());
                            let mapper = fresh_report
                                .mapper_used
                                .as_deref()
                                .unwrap_or("STUN Auto");
                            let line = logs
                                .push(
                                    &sid,
                                    LogLevel::System,
                                    format!(
                                        "[AetherNet Auto-Sync] {reason} — diperbarui otomatis! Topologi: {} | IPv4: {pub_ip} | IPv6: {ipv6_str} | {mapper} (UDP {webrtc_port}: {})",
                                        fresh_report.nat_topology.display_label(),
                                        if fresh_report.webrtc_udp_mapped { "Mapped ✓" } else { "STUN P2P" }
                                    ),
                                )
                                .await;
                            events.emit_console_log(line);

                            if srv.crossplay.enabled && srv.crossplay.install_geyser {
                                let _ = sync_geyser_config_with_advertise(&srv, &advertised);
                                if let Some(proc_handle) = running.read().await.get(&sid).cloned() {
                                    let _ = proc_handle.send_command("geyser reload").await;
                                }
                            }
                        });
                    },
                );

                let snap = handle.status.read().await.clone();
                self.autonomous_tunnels
                    .write()
                    .await
                    .insert(sid_c.clone(), Arc::clone(&handle));
                self.tunnel_snapshots
                    .write()
                    .await
                    .insert(sid_c, snap.clone());

                if server.crossplay.enabled
                    && server.network.bedrock_relay_mode == BedrockRelayMode::PlayitUdpHybrid
                {
                    if let Err(e) = self
                        .start_bedrock_udp_booster_sidecar(server, handle)
                        .await
                    {
                        let warn = self
                            .logs
                            .push(
                                &server.id,
                                LogLevel::Warn,
                                format!("[AetherNet Bedrock Booster] Gagal menyalakan booster UDP: {e}"),
                            )
                            .await;
                        self.events.emit_console_log(warn);
                    }
                }

                Ok(snap)
            }
            NetworkMode::PlayitTunnel => {
                if let Some(old_auto) = self.autonomous_tunnels.write().await.remove(&server.id) {
                    old_auto.stop().await;
                }
                if let Some(old_relay) = self.bedrock_relays.write().await.remove(&server.id) {
                    old_relay.stop().await;
                }
                if let Some(existing) = self.tunnels.read().await.get(&server.id) {
                    return Ok(existing.status.read().await.clone());
                }
                let playit_task = format!("playit-{}", server.id);
                let events_dl = Arc::clone(&self.events);
                let sid_dl = server.id.clone();
                let playit_task_c = playit_task.clone();
                let bin = ensure_playit_binary(&self.http, &self.bin_dir(), move |dl, total, speed_bps| {
                    let pct = total
                        .filter(|&t| t > 0)
                        .map(|t| (dl as f32 / t as f32) * 100.0)
                        .unwrap_or(40.0);
                    events_dl.emit_download_progress(DownloadProgressEvent {
                        task_id: playit_task_c.clone(),
                        server_id: Some(sid_dl.clone()),
                        stage: "Playit.gg Public Tunnel".into(),
                        label: "Mengunduh binary agen Playit.gg (TCP + UDP)...".into(),
                        next_goal: "Berikutnya: Menyalakan tunnel publik & menampilkan Claim Link pertama kali.".into(),
                        current_step: 1,
                        total_steps: 2,
                        downloaded_bytes: dl,
                        total_bytes: total,
                        speed_bps,
                        progress_pct: pct,
                        steps: vec![
                            TaskStepStatus {
                                title: "Unduh Binary Playit.gg".into(),
                                state: TaskStepState::Active,
                                detail: Some(format!("{:.1} MB", dl as f64 / 1_048_576.0)),
                            },
                            TaskStepStatus {
                                title: "Jalankan Agen Tunnel TCP & UDP".into(),
                                state: TaskStepState::Pending,
                                detail: None,
                            },
                        ],
                        done: false,
                    });
                })
                .await?;
                self.events.emit_download_progress(DownloadProgressEvent {
                    task_id: playit_task,
                    server_id: Some(server.id.clone()),
                    stage: "Playit.gg Public Tunnel".into(),
                    label: "Playit.gg siap dijalankan!".into(),
                    next_goal: "Tunnel publik mulai aktif.".into(),
                    current_step: 2,
                    total_steps: 2,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    speed_bps: 0,
                    progress_pct: 100.0,
                    steps: vec![],
                    done: true,
                });
                let secret_path = Path::new(&server.server_dir)
                    .join(".aethercore")
                    .join("playit.toml");

                let events_c = Arc::clone(&self.events);
                let snapshots_c = Arc::clone(&self.tunnel_snapshots);
                let repo_c = Arc::clone(&self.repo);
                let sid_c = server.id.clone();
                let sid_cb = server.id.clone();
                let handle = start_playit_agent(
                    server.id.clone(),
                    self.http.clone(),
                    &bin,
                    &secret_path,
                    server.network.java_port,
                    server.crossplay.bedrock_port,
                    server.network.playit_java_address.clone(),
                    server.network.playit_bedrock_address.clone(),
                    server.network.playit_bedrock_port,
                    move |status| {
                        events_c.emit_tunnel_status(status.clone());
                        let snaps = Arc::clone(&snapshots_c);
                        let repo = Arc::clone(&repo_c);
                        let sid = sid_cb.clone();
                        tokio::spawn(async move {
                            snaps.write().await.insert(sid.clone(), status.clone());
                            // Persist newly discovered public Playit.gg endpoints to SQLite cleanly
                            if status.java_endpoint.is_some() || status.bedrock_host.is_some() {
                                if let Ok(Some(mut srv)) = repo.get_server(&sid) {
                                    let mut dirty = false;
                                    if status.java_endpoint.is_some()
                                        && srv.network.playit_java_address != status.java_endpoint
                                    {
                                        srv.network.playit_java_address =
                                            status.java_endpoint.clone();
                                        dirty = true;
                                    }
                                    if status.bedrock_host.is_some()
                                        && srv.network.playit_bedrock_address != status.bedrock_host
                                    {
                                        srv.network.playit_bedrock_address =
                                            status.bedrock_host.clone();
                                        dirty = true;
                                    }
                                    if status.bedrock_port.is_some()
                                        && srv.network.playit_bedrock_port != status.bedrock_port
                                    {
                                        srv.network.playit_bedrock_port = status.bedrock_port;
                                        dirty = true;
                                    }
                                    if dirty {
                                        srv.updated_at = Utc::now();
                                        let _ = repo.upsert_server(&srv);
                                    }
                                }
                            }
                        });
                    },
                )
                .await?;

                let snap = handle.status.read().await.clone();
                self.tunnels.write().await.insert(sid_c.clone(), handle);
                self.tunnel_snapshots
                    .write()
                    .await
                    .insert(sid_c, snap.clone());
                Ok(snap)
            }
            NetworkMode::DirectUpnp => {
                if let Some(old_auto) = self.autonomous_tunnels.write().await.remove(&server.id) {
                    old_auto.stop().await;
                }
                if let Some(old_playit) = self.tunnels.write().await.remove(&server.id) {
                    old_playit.stop().await;
                }
                if let Some(old_relay) = self.bedrock_relays.write().await.remove(&server.id) {
                    old_relay.stop().await;
                }
                let bedrock = server
                    .crossplay
                    .enabled
                    .then_some(server.crossplay.bedrock_port);
                let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);
                let report = match preflight_nat {
                    Some(rep) => rep,
                    None => discover_and_map_direct(server.network.java_port, bedrock).await,
                };
                let pub_ip = report
                    .stun_public_ip
                    .or(report.router_wan_ip)
                    .map(|ip| ip.to_string());
                let ipv6_ep = report
                    .global_ipv6
                    .map(|ip| format!("[{ip}]:{}", server.network.java_port));
                let java_ep = pub_ip
                    .as_ref()
                    .map(|ip| format!("{ip}:{}", server.network.java_port))
                    .or_else(|| ipv6_ep.clone());
                let active = (report.java_tcp_mapped && !report.is_cgnat) || ipv6_ep.is_some();
                let advertised = if initial_advertised.is_empty() {
                    build_geyser_advertise_addresses(Some(&report), webrtc_port, None)
                } else {
                    initial_advertised
                };
                let nat_warn = build_bedrock_nat_warning(&report, webrtc_port, &advertised);
                let fw_warn = detect_local_firewall_warning(webrtc_port);
                let msg = if report.is_cgnat {
                    "ISP Anda menggunakan CGNAT (IP publik berbagi). Gunakan mode AetherNet Mandiri + Bedrock CGNAT Booster agar bisa diakses dari mana saja!".into()
                } else if report.java_tcp_mapped {
                    let mapper = report.mapper_used.as_deref().unwrap_or("UPnP/NAT-PMP");
                    format!("Direct Public IPv4 aktif via {mapper} (0 Relay · Latensi minimum)")
                } else if ipv6_ep.is_some() {
                    "Direct Global IPv6 terdeteksi (0 Relay). Untuk dukungan IPv4 penuh, aktifkan UPnP di router atau pilih AetherNet Mandiri.".into()
                } else {
                    "Router tidak merespons UPnP/NAT-PMP. Aktifkan UPnP di router atau pindah ke mode AetherNet Mandiri.".into()
                };
                let snap = TunnelStatus {
                    server_id: server.id.clone(),
                    mode: NetworkMode::DirectUpnp,
                    active,
                    claim_url: None,
                    java_endpoint: java_ep.clone(),
                    bedrock_host: pub_ip.clone(),
                    bedrock_port: bedrock,
                    latency_ms: Some(0),
                    public_ip: pub_ip.clone(),
                    upnp_mapped: report.java_tcp_mapped
                        || report.bedrock_udp_mapped
                        || report.webrtc_udp_mapped,
                    message: msg,
                    relay_region: Some("Direct 0-Relay".into()),
                    nat_type: Some(report.nat_topology.display_label().to_string()),
                    direct_java_endpoint: java_ep,
                    direct_ipv6_endpoint: ipv6_ep,
                    bedrock_transport: bedrock.map(|_| "Direct UDP + NetherNet P2P".into()),
                    direct_bedrock_host: pub_ip,
                    direct_bedrock_port: bedrock,
                    bedrock_nat_warning: nat_warn,
                    bedrock_verified: !advertised.is_empty(),
                    bedrock_advertised_endpoints: advertised,
                    bedrock_webrtc_port: Some(webrtc_port),
                    firewall_warning: fw_warn,
                    lan_ip: report
                        .local_lan_ip
                        .or_else(|| detect_local_ipv4().ok())
                        .map(|ip| ip.to_string()),
                };
                self.tunnel_snapshots
                    .write()
                    .await
                    .insert(server.id.clone(), snap.clone());
                self.events.emit_tunnel_status(snap.clone());
                Ok(snap)
            }
            NetworkMode::CustomRelay => {
                if let Some(old_auto) = self.autonomous_tunnels.write().await.remove(&server.id) {
                    old_auto.stop().await;
                }
                if let Some(old_playit) = self.tunnels.write().await.remove(&server.id) {
                    old_playit.stop().await;
                }
                if let Some(old_relay) = self.bedrock_relays.write().await.remove(&server.id) {
                    old_relay.stop().await;
                }
                let host = server
                    .network
                    .custom_relay_host
                    .clone()
                    .unwrap_or_else(|| "127.0.0.1".into());
                let jport = server
                    .network
                    .custom_relay_java_port
                    .unwrap_or(server.network.java_port);
                let bport = server
                    .network
                    .custom_relay_bedrock_port
                    .unwrap_or(server.network.bedrock_port);
                let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);
                let snap = TunnelStatus {
                    server_id: server.id.clone(),
                    mode: NetworkMode::CustomRelay,
                    active: true,
                    claim_url: None,
                    java_endpoint: Some(format!("{host}:{jport}")),
                    bedrock_host: Some(host.clone()),
                    bedrock_port: Some(bport),
                    latency_ms: None,
                    public_ip: None,
                    upnp_mapped: false,
                    message: "Custom Relay / FRP endpoint active".into(),
                    relay_region: Some("Custom VPS / FRP".into()),
                    nat_type: None,
                    direct_java_endpoint: None,
                    direct_ipv6_endpoint: None,
                    bedrock_transport: Some("Custom Relay UDP".into()),
                    direct_bedrock_host: None,
                    direct_bedrock_port: None,
                    bedrock_nat_warning: None,
                    bedrock_verified: !initial_advertised.is_empty(),
                    bedrock_advertised_endpoints: initial_advertised,
                    bedrock_webrtc_port: Some(webrtc_port),
                    firewall_warning: None,
                    lan_ip: detect_local_ipv4().ok().map(|ip| ip.to_string()),
                };
                self.tunnel_snapshots
                    .write()
                    .await
                    .insert(server.id.clone(), snap.clone());
                self.events.emit_tunnel_status(snap.clone());
                Ok(snap)
            }
        }
    }

    /// Re-runs UPnP/NAT-PMP + STUN + IPv6 + local firewall probe on demand and refreshes Geyser
    /// `advertise-addresses` (plus live `geyser reload` if the server is currently running).
    pub async fn probe_server_nat(&self, server_id: &str) -> DomainResult<TunnelStatus> {
        let server = self.require_server(server_id)?;
        let bedrock = server
            .crossplay
            .enabled
            .then_some(server.crossplay.bedrock_port);
        let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);

        let report = discover_and_map_direct(server.network.java_port, bedrock).await;
        let explicit_relay = self.resolve_explicit_bedrock_relay_str(&server).await;
        let advertised = build_geyser_advertise_addresses(
            Some(&report),
            webrtc_port,
            explicit_relay.as_deref(),
        );

        self.nxs_warning_logged.lock().await.remove(server_id);
        self.emit_nat_diagnostic_logs(server_id, &report, webrtc_port, &advertised)
            .await;

        if server.crossplay.enabled && server.crossplay.install_geyser {
            let _ = sync_geyser_config_with_advertise(&server, &advertised);
            if let Some(handle) = self.running.read().await.get(server_id).cloned() {
                let no_players_online = handle.players.read().await.is_empty();
                if !advertised.is_empty() || no_players_online {
                    let _ = handle.send_command("geyser reload").await;
                }
            }
        }

        if let Some(auto_handle) = self.autonomous_tunnels.read().await.get(server_id).cloned() {
            auto_handle.apply_nat_report(&report, advertised).await;
            return Ok(auto_handle.status.read().await.clone());
        }

        let mut snap = self
            .tunnel_snapshots
            .read()
            .await
            .get(server_id)
            .cloned()
            .unwrap_or_else(|| build_idle_tunnel_status(&server));
        let pub_ip = report.stun_public_ip.or(report.router_wan_ip);
        snap.lan_ip = report
            .local_lan_ip
            .or_else(|| detect_local_ipv4().ok())
            .map(|ip| ip.to_string());
        snap.public_ip = pub_ip.map(|ip| ip.to_string());
        snap.nat_type = Some(report.nat_topology.display_label().to_string());
        snap.upnp_mapped =
            report.java_tcp_mapped || report.bedrock_udp_mapped || report.webrtc_udp_mapped;
        snap.direct_ipv6_endpoint = report
            .global_ipv6
            .map(|ip| format!("[{ip}]:{}", server.network.java_port));
        snap.bedrock_webrtc_port = Some(webrtc_port);
        snap.firewall_warning = detect_local_firewall_warning(webrtc_port);
        snap.bedrock_advertised_endpoints = advertised.clone();
        if !advertised.is_empty() {
            snap.bedrock_verified = true;
            snap.bedrock_nat_warning = None;
        } else if !snap.bedrock_verified {
            snap.bedrock_nat_warning = build_bedrock_nat_warning(&report, webrtc_port, &advertised);
        } else {
            snap.bedrock_nat_warning = None;
        }

        self.tunnel_snapshots
            .write()
            .await
            .insert(server_id.to_string(), snap.clone());
        self.events.emit_tunnel_status(snap.clone());
        Ok(snap)
    }

    pub async fn stop_tunnel(&self, server_id: &str) -> DomainResult<()> {
        if let Some(auto_handle) = self.autonomous_tunnels.write().await.remove(server_id) {
            auto_handle.stop().await;
        }
        if let Some(handle) = self.tunnels.write().await.remove(server_id) {
            handle.stop().await;
        }
        if let Some(relay_handle) = self.bedrock_relays.write().await.remove(server_id) {
            relay_handle.stop().await;
        }
        if let Ok(Some(server)) = self.repo.get_server(server_id) {
            if server.network.mode == NetworkMode::DirectUpnp {
                let bedrock = server
                    .crossplay
                    .enabled
                    .then_some(server.crossplay.bedrock_port);
                unmap_upnp_ports(server.network.java_port, bedrock).await;
                unmap_nat_pmp_ports(server.network.java_port, bedrock).await;
            }
            let idle = build_idle_tunnel_status(&server);
            self.tunnel_snapshots
                .write()
                .await
                .insert(server_id.to_string(), idle.clone());
            self.events.emit_tunnel_status(idle);
        }
        Ok(())
    }

    pub async fn check_server_ports(&self, server_id: &str) -> DomainResult<PortCheckReport> {
        let server = self.require_server(server_id)?;
        let endpoint = self
            .tunnel_snapshots
            .read()
            .await
            .get(server_id)
            .and_then(|t| t.java_endpoint.clone());
        Ok(check_ports_and_latency(
            server.network.java_port,
            server.network.bedrock_port,
            endpoint.as_deref(),
        )
        .await)
    }

    pub fn suggest_free_ports(
        &self,
        preferred_java: Option<u16>,
        preferred_bedrock: Option<u16>,
    ) -> DomainResult<SuggestedPorts> {
        let existing = self.repo.list_servers()?;
        let reserved_tcp: HashSet<u16> = existing.iter().map(|s| s.network.java_port).collect();
        let reserved_udp: HashSet<u16> = existing
            .iter()
            .map(|s| s.crossplay.bedrock_port)
            .collect();
        Ok(suggest_conflict_free_ports(
            preferred_java.unwrap_or(25565),
            preferred_bedrock.unwrap_or(19132),
            &reserved_tcp,
            &reserved_udp,
        ))
    }

    // =========================================================================
    // Mods & Plugins Browser, Live Hot-Staging, and Chunky / Live Map Tools
    // =========================================================================

    pub async fn list_installed_addons(&self, server_id: &str) -> DomainResult<Vec<InstalledAddon>> {
        let server = self.require_server(server_id)?;
        let dir = addon_dir_for(&server);
        let staged = self.repo.list_staged(server_id)?;
        let mut addons = Vec::new();

        if dir.exists() {
            for entry in std::fs::read_dir(&dir)?.flatten() {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let filename = entry.file_name().to_string_lossy().into_owned();
                let lower = filename.to_ascii_lowercase();
                if !lower.ends_with(".jar") && !lower.ends_with(".jar.disabled") {
                    continue;
                }
                let enabled = !lower.ends_with(".disabled");
                let display_name = filename
                    .trim_end_matches(".disabled")
                    .trim_end_matches(".jar")
                    .to_string();
                let size_bytes = entry.metadata().map(|m| m.len()).unwrap_or(0);
                let is_core_crossplay = CORE_CROSSPLAY_PREFIXES
                    .iter()
                    .any(|p| lower.starts_with(p));
                let pending_action = staged
                    .iter()
                    .rfind(|op| op.target_filename == filename)
                    .map(|op| op.action);

                addons.push(InstalledAddon {
                    filename,
                    display_name,
                    enabled,
                    size_bytes,
                    source: None,
                    project_id: None,
                    version_id: None,
                    version_number: None,
                    is_core_crossplay,
                    pending_action,
                });
            }
        }
        addons.sort_by(|a, b| {
            b.is_core_crossplay
                .cmp(&a.is_core_crossplay)
                .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
        });
        Ok(addons)
    }

    pub fn list_staged_operations(&self, server_id: &str) -> DomainResult<Vec<StagedOperation>> {
        self.repo.list_staged(server_id)
    }

    pub fn discard_staged_operation(&self, server_id: &str, op_id: &str) -> DomainResult<()> {
        let ops = self.repo.list_staged(server_id)?;
        if let Some(op) = ops.iter().find(|o| o.id == op_id) {
            if let Some(path) = &op.staged_file_path {
                let _ = std::fs::remove_file(path);
            }
        }
        self.repo.remove_staged(op_id)?;
        let remaining = self.repo.list_staged(server_id)?.len();
        self.events.emit_pending_changes(PendingChangesEvent {
            server_id: server_id.to_string(),
            count: remaining,
        });
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn search_remote_addons(
        &self,
        server_id: &str,
        query: &str,
        source: AddonSource,
        exact_version_only: bool,
        category: Option<&str>,
        offset: u32,
        limit: u32,
    ) -> DomainResult<Vec<RemoteAddon>> {
        let server = self.require_server(server_id)?;
        match source {
            AddonSource::Modrinth => {
                search_modrinth(
                    &self.http,
                    query,
                    server.engine,
                    &server.minecraft_version,
                    exact_version_only,
                    category,
                    offset,
                    limit,
                )
                .await
            }
            AddonSource::Hangar => {
                search_hangar(
                    &self.http,
                    query,
                    &server.minecraft_version,
                    exact_version_only,
                    category,
                    offset,
                    limit,
                )
                .await
            }
            AddonSource::Spiget => {
                search_spiget(
                    &self.http,
                    query,
                    &server.minecraft_version,
                    exact_version_only,
                    offset,
                    limit,
                )
                .await
            }
            AddonSource::GeyserApi | AddonSource::LocalUpload => Ok(Vec::new()),
        }
    }

    /// Lists downloadable `.jar` versions for a specific remote Modrinth, Hangar, or Spiget project.
    pub async fn list_remote_addon_versions(
        &self,
        server_id: &str,
        source: AddonSource,
        project_id: &str,
        title: &str,
        exact_version_only: bool,
    ) -> DomainResult<Vec<RemoteAddonVersion>> {
        let server = self.require_server(server_id)?;
        match source {
            AddonSource::Modrinth => {
                list_modrinth_versions(
                    &self.http,
                    project_id,
                    server.engine,
                    &server.minecraft_version,
                    exact_version_only,
                )
                .await
            }
            AddonSource::Hangar => {
                list_hangar_versions(
                    &self.http,
                    project_id,
                    &server.minecraft_version,
                    exact_version_only,
                )
                .await
            }
            AddonSource::Spiget => list_spiget_versions(&self.http, project_id, title).await,
            AddonSource::GeyserApi | AddonSource::LocalUpload => Ok(Vec::new()),
        }
    }

    /// Installs a remote Modrinth or Hangar addon (plus required Modrinth dependencies).
    /// Automatically stages into `.aethercore/staging/` when the server is running!
    pub async fn install_remote_addon(
        &self,
        server_id: &str,
        source: AddonSource,
        project_id: &str,
        title: &str,
    ) -> DomainResult<bool> {
        let server = self.require_server(server_id)?;
        let is_running = self.running.read().await.contains_key(server_id);
        let temp_dir = self.app_data_dir.join("cache").join("addon_dl");
        tokio::fs::create_dir_all(&temp_dir).await?;

        let task_id = format!("addon-{project_id}");
        let stage = format!("Memasang {title}");
        self.events.emit_download_progress(DownloadProgressEvent {
            task_id: task_id.clone(),
            server_id: Some(server_id.to_string()),
            stage: stage.clone(),
            label: format!("Mencari versi kompatibel {title}..."),
            next_goal: if is_running {
                "Berikutnya: Unduh .jar lalu masukkan ke Staging Queue aman (Apply on Safe Restart).".into()
            } else {
                "Berikutnya: Unduh .jar langsung ke folder plugins/mods server.".into()
            },
            current_step: 1,
            total_steps: 2,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 15.0,
            steps: vec![
                TaskStepStatus {
                    title: format!("Cari rilis {title}"),
                    state: TaskStepState::Active,
                    detail: None,
                },
                TaskStepStatus {
                    title: "Unduh & Pasang File .jar".into(),
                    state: TaskStepState::Pending,
                    detail: None,
                },
            ],
            done: false,
        });

        let mut any_staged = false;

        match source {
            AddonSource::Modrinth => {
                let (ver, file) = resolve_modrinth_latest_version(
                    &self.http,
                    project_id,
                    server.engine,
                    &server.minecraft_version,
                )
                .await?;

                let safe_name = sanitize_filename(&file.filename)?;
                let tmp_path = temp_dir.join(&safe_name);
                let events_c = Arc::clone(&self.events);
                let tid_c = task_id.clone();
                let stg_c = stage.clone();
                let sid_c = server_id.to_string();
                let title_c = title.to_string();
                self.http
                    .download_file_with_speed(&file.url, &tmp_path, None, move |dl, total, speed_bps| {
                        let pct = total
                            .filter(|&t| t > 0)
                            .map(|t| 20.0 + (dl as f32 / t as f32) * 75.0)
                            .unwrap_or(60.0);
                        events_c.emit_download_progress(DownloadProgressEvent {
                            task_id: tid_c.clone(),
                            server_id: Some(sid_c.clone()),
                            stage: stg_c.clone(),
                            label: format!("Mengunduh {title_c}..."),
                            next_goal: "Berikutnya: Cek dependensi & pasang file .jar.".into(),
                            current_step: 2,
                            total_steps: 2,
                            downloaded_bytes: dl,
                            total_bytes: total,
                            speed_bps,
                            progress_pct: pct,
                            steps: vec![
                                TaskStepStatus {
                                    title: format!("Cari rilis {title_c}"),
                                    state: TaskStepState::Done,
                                    detail: None,
                                },
                                TaskStepStatus {
                                    title: "Unduh & Pasang File .jar".into(),
                                    state: TaskStepState::Active,
                                    detail: Some(format!("{:.1} MB", dl as f64 / 1_048_576.0)),
                                },
                            ],
                            done: false,
                        });
                    })
                    .await?;

                let staged = queue_or_apply_file_install(
                    self.repo.as_ref(),
                    &server,
                    is_running,
                    &tmp_path,
                    &safe_name,
                    format!("Install {title} ({})", ver.version_number),
                )?;
                let _ = tokio::fs::remove_file(&tmp_path).await;
                any_staged |= staged;

                // Automatically resolve required Modrinth dependencies
                for dep in ver
                    .dependencies
                    .into_iter()
                    .filter(|d| d.dependency_type == "required")
                {
                    if let Some(dep_pid) = dep.project_id {
                        if let Ok((dver, dfile)) = resolve_modrinth_latest_version(
                            &self.http,
                            &dep_pid,
                            server.engine,
                            &server.minecraft_version,
                        )
                        .await
                        {
                            if let Ok(dname) = sanitize_filename(&dfile.filename) {
                                let dtmp = temp_dir.join(&dname);
                                if self
                                    .http
                                    .download_file(&dfile.url, &dtmp, None, |_, _| {})
                                    .await
                                    .is_ok()
                                {
                                    if let Ok(dstaged) = queue_or_apply_file_install(
                                        self.repo.as_ref(),
                                        &server,
                                        is_running,
                                        &dtmp,
                                        &dname,
                                        format!("Install dependency {dep_pid} ({})", dver.version_number),
                                    ) {
                                        any_staged |= dstaged;
                                    }
                                    let _ = tokio::fs::remove_file(&dtmp).await;
                                }
                            }
                        }
                    }
                }
            }
            AddonSource::Hangar => {
                let artifact = resolve_hangar_latest(&self.http, project_id).await?;
                let safe_name = sanitize_filename(&artifact.filename)?;
                let tmp_path = temp_dir.join(&safe_name);
                let events_c = Arc::clone(&self.events);
                let tid_c = task_id.clone();
                let stg_c = stage.clone();
                let sid_c = server_id.to_string();
                let title_c = title.to_string();
                self.http
                    .download_file_with_speed(
                        &artifact.download_url,
                        &tmp_path,
                        artifact.sha256.as_deref(),
                        move |dl, total, speed_bps| {
                            let pct = total
                                .filter(|&t| t > 0)
                                .map(|t| 20.0 + (dl as f32 / t as f32) * 75.0)
                                .unwrap_or(60.0);
                            events_c.emit_download_progress(DownloadProgressEvent {
                                task_id: tid_c.clone(),
                                server_id: Some(sid_c.clone()),
                                stage: stg_c.clone(),
                                label: format!("Mengunduh {title_c} (Hangar)..."),
                                next_goal: "Berikutnya: Pasang file .jar ke folder plugins.".into(),
                                current_step: 2,
                                total_steps: 2,
                                downloaded_bytes: dl,
                                total_bytes: total,
                                speed_bps,
                                progress_pct: pct,
                                steps: vec![
                                    TaskStepStatus {
                                        title: format!("Cari rilis {title_c}"),
                                        state: TaskStepState::Done,
                                        detail: None,
                                    },
                                    TaskStepStatus {
                                        title: "Unduh & Pasang File .jar".into(),
                                        state: TaskStepState::Active,
                                        detail: Some(format!("{:.1} MB", dl as f64 / 1_048_576.0)),
                                    },
                                ],
                                done: false,
                            });
                        },
                    )
                    .await?;
                any_staged = queue_or_apply_file_install(
                    self.repo.as_ref(),
                    &server,
                    is_running,
                    &tmp_path,
                    &safe_name,
                    format!("Install {title} ({})", artifact.version_name),
                )?;
                let _ = tokio::fs::remove_file(&tmp_path).await;
            }
            AddonSource::Spiget => {
                let (ver_name, raw_filename, dl_url) =
                    resolve_spiget_latest(&self.http, project_id, title).await?;
                let safe_name = sanitize_filename(&raw_filename)?;
                let tmp_path = temp_dir.join(&safe_name);
                let events_c = Arc::clone(&self.events);
                let tid_c = task_id.clone();
                let stg_c = stage.clone();
                let sid_c = server_id.to_string();
                let title_c = title.to_string();
                self.http
                    .download_file_with_speed(&dl_url, &tmp_path, None, move |dl, total, speed_bps| {
                        let pct = total
                            .filter(|&t| t > 0)
                            .map(|t| 20.0 + (dl as f32 / t as f32) * 75.0)
                            .unwrap_or(60.0);
                        events_c.emit_download_progress(DownloadProgressEvent {
                            task_id: tid_c.clone(),
                            server_id: Some(sid_c.clone()),
                            stage: stg_c.clone(),
                            label: format!("Mengunduh {title_c} (SpigotMC)..."),
                            next_goal: "Berikutnya: Pasang file .jar ke folder plugins.".into(),
                            current_step: 2,
                            total_steps: 2,
                            downloaded_bytes: dl,
                            total_bytes: total,
                            speed_bps,
                            progress_pct: pct,
                            steps: vec![
                                TaskStepStatus {
                                    title: format!("Cari rilis {title_c}"),
                                    state: TaskStepState::Done,
                                    detail: None,
                                },
                                TaskStepStatus {
                                    title: "Unduh & Pasang File .jar".into(),
                                    state: TaskStepState::Active,
                                    detail: Some(format!("{:.1} MB", dl as f64 / 1_048_576.0)),
                                },
                            ],
                            done: false,
                        });
                    })
                    .await?;
                any_staged = queue_or_apply_file_install(
                    self.repo.as_ref(),
                    &server,
                    is_running,
                    &tmp_path,
                    &safe_name,
                    format!("Install {title} ({ver_name})"),
                )?;
                let _ = tokio::fs::remove_file(&tmp_path).await;
            }
            AddonSource::GeyserApi | AddonSource::LocalUpload => {
                return Err(DomainError::Validation(
                    "Unsupported remote addon source".into(),
                ))
            }
        }

        self.events.emit_download_progress(DownloadProgressEvent {
            task_id,
            server_id: Some(server_id.to_string()),
            stage,
            label: format!("{title} selesai dipasang!"),
            next_goal: if any_staged {
                "Klik Apply on Safe Restart di header atas untuk mengaktifkan.".into()
            } else {
                "Siap digunakan saat server berjalan.".into()
            },
            current_step: 2,
            total_steps: 2,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 100.0,
            steps: vec![],
            done: true,
        });

        if any_staged {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(any_staged)
    }

    /// Installs a user-selected specific `.jar` version from Modrinth, Hangar, or Spiget.
    #[allow(clippy::too_many_arguments)]
    pub async fn install_remote_addon_version(
        &self,
        server_id: &str,
        source: AddonSource,
        project_id: &str,
        version_id: &str,
        title: &str,
        download_url: &str,
        filename: &str,
        sha256: Option<&str>,
    ) -> DomainResult<bool> {
        let server = self.require_server(server_id)?;
        let is_running = self.running.read().await.contains_key(server_id);
        let temp_dir = self.app_data_dir.join("cache").join("addon_dl");
        tokio::fs::create_dir_all(&temp_dir).await?;

        let (resolved_url, resolved_name, resolved_sha, modrinth_deps) =
            if source == AddonSource::Modrinth && !version_id.trim().is_empty() {
                let (ver, file) = resolve_modrinth_version_by_id(&self.http, version_id).await?;
                let deps: Vec<String> = ver
                    .dependencies
                    .into_iter()
                    .filter(|d| d.dependency_type == "required")
                    .filter_map(|d| d.project_id)
                    .collect();
                (file.url, file.filename, None, deps)
            } else {
                (
                    download_url.to_string(),
                    filename.to_string(),
                    sha256.map(ToString::to_string),
                    Vec::new(),
                )
            };

        let safe_name = sanitize_filename(&resolved_name)?;
        let tmp_path = temp_dir.join(&safe_name);
        let task_id = format!("addon-{project_id}-{version_id}");
        let stage = format!("Memasang {title}");

        let events_c = Arc::clone(&self.events);
        let tid_c = task_id.clone();
        let stg_c = stage.clone();
        let sid_c = server_id.to_string();
        let fname_c = safe_name.clone();
        self.http
            .download_file_with_speed(
                &resolved_url,
                &tmp_path,
                resolved_sha.as_deref(),
                move |dl, total, speed_bps| {
                    let pct = total
                        .filter(|&t| t > 0)
                        .map(|t| 15.0 + (dl as f32 / t as f32) * 80.0)
                        .unwrap_or(55.0);
                    events_c.emit_download_progress(DownloadProgressEvent {
                        task_id: tid_c.clone(),
                        server_id: Some(sid_c.clone()),
                        stage: stg_c.clone(),
                        label: format!("Mengunduh {fname_c}..."),
                        next_goal: "Berikutnya: Pasang file .jar ke server.".into(),
                        current_step: 1,
                        total_steps: 2,
                        downloaded_bytes: dl,
                        total_bytes: total,
                        speed_bps,
                        progress_pct: pct,
                        steps: vec![],
                        done: false,
                    });
                },
            )
            .await?;

        let mut any_staged = queue_or_apply_file_install(
            self.repo.as_ref(),
            &server,
            is_running,
            &tmp_path,
            &safe_name,
            format!("Install {title} ({safe_name})"),
        )?;
        let _ = tokio::fs::remove_file(&tmp_path).await;

        // Also resolve required Modrinth dependencies automatically
        for dep_pid in modrinth_deps {
            if let Ok((dver, dfile)) = resolve_modrinth_latest_version(
                &self.http,
                &dep_pid,
                server.engine,
                &server.minecraft_version,
            )
            .await
            {
                if let Ok(dname) = sanitize_filename(&dfile.filename) {
                    let dtmp = temp_dir.join(&dname);
                    if self
                        .http
                        .download_file(&dfile.url, &dtmp, None, |_, _| {})
                        .await
                        .is_ok()
                    {
                        if let Ok(dstaged) = queue_or_apply_file_install(
                            self.repo.as_ref(),
                            &server,
                            is_running,
                            &dtmp,
                            &dname,
                            format!("Install dependency {dep_pid} ({})", dver.version_number),
                        ) {
                            any_staged |= dstaged;
                        }
                        let _ = tokio::fs::remove_file(&dtmp).await;
                    }
                }
            }
        }

        self.events.emit_download_progress(DownloadProgressEvent {
            task_id,
            server_id: Some(server_id.to_string()),
            stage,
            label: format!("{safe_name} selesai dipasang!"),
            next_goal: if any_staged {
                "Klik Apply on Safe Restart di header atas untuk mengaktifkan.".into()
            } else {
                "Siap digunakan saat server berjalan.".into()
            },
            current_step: 2,
            total_steps: 2,
            downloaded_bytes: 0,
            total_bytes: None,
            speed_bps: 0,
            progress_pct: 100.0,
            steps: vec![],
            done: true,
        });

        if any_staged {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(any_staged)
    }

    pub async fn upload_local_addon(&self, server_id: &str, local_path: &Path) -> DomainResult<bool> {
        let server = self.require_server(server_id)?;
        let filename = local_path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| DomainError::Validation("Invalid .jar file path".into()))?;
        if !filename.to_ascii_lowercase().ends_with(".jar") {
            return Err(DomainError::Validation(
                "Only .jar plugin/mod files can be uploaded".into(),
            ));
        }
        let is_running = self.running.read().await.contains_key(server_id);
        let staged = queue_or_apply_file_install(
            self.repo.as_ref(),
            &server,
            is_running,
            local_path,
            filename,
            format!("Upload local addon `{filename}`"),
        )?;
        if staged {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(staged)
    }

    pub async fn toggle_addon(&self, server_id: &str, filename: &str) -> DomainResult<bool> {
        let server = self.require_server(server_id)?;
        let is_running = self.running.read().await.contains_key(server_id);
        let staged = queue_or_apply_toggle(self.repo.as_ref(), &server, is_running, filename)?;
        if staged {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(staged)
    }

    pub async fn remove_addon(&self, server_id: &str, filename: &str) -> DomainResult<bool> {
        let server = self.require_server(server_id)?;
        let is_running = self.running.read().await.contains_key(server_id);
        let staged = queue_or_apply_remove(self.repo.as_ref(), &server, is_running, filename)?;
        if staged {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(staged)
    }

    /// 1-click installer for Chunky, Distant Horizons Server Support, BlueMap, Squaremap, or LuckPerms.
    pub async fn install_curated_tool(&self, server_id: &str, tool: &str) -> DomainResult<bool> {
        let server = self.require_server(server_id)?;
        let slug = match tool {
            "chunky" => "chunky",
            "distant-horizons" => {
                if server.engine.supports_plugins() {
                    "distant-horizons-support"
                } else {
                    "distanthorizons"
                }
            }
            "bluemap" => "bluemap",
            "squaremap" => "squaremap",
            "luckperms" => "luckperms",
            _ => {
                return Err(DomainError::Validation(format!(
                    "Unknown curated tool: {tool}"
                )))
            }
        };

        let is_running = self.running.read().await.contains_key(server_id);
        if !is_running {
            let target = addon_dir_for(&server);
            install_curated_addon(
                &self.http,
                &target,
                server.engine,
                &server.minecraft_version,
                slug,
            )
            .await?;
            return Ok(false);
        }

        let tmp = self.app_data_dir.join("cache").join("curated");
        let filename = install_curated_addon(
            &self.http,
            &tmp,
            server.engine,
            &server.minecraft_version,
            slug,
        )
        .await?;
        let staged = queue_or_apply_file_install(
            self.repo.as_ref(),
            &server,
            true,
            &tmp.join(&filename),
            &filename,
            format!("Install {tool} ({filename})"),
        )?;
        let _ = tokio::fs::remove_file(tmp.join(&filename)).await;
        if staged {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(staged)
    }

    pub async fn start_chunky_pregen(
        &self,
        server_id: &str,
        world: &str,
        radius_blocks: u32,
    ) -> DomainResult<()> {
        let safe_world = sanitize_slug(world)?;
        let clamped_radius = radius_blocks.clamp(500, 30_000);
        let handle = self
            .running
            .read()
            .await
            .get(server_id)
            .cloned()
            .ok_or_else(|| {
                DomainError::Conflict("Start the server before launching Chunky pre-generation".into())
            })?;
        handle
            .chunky_radius
            .store(u64::from(clamped_radius), Ordering::Relaxed);
        handle
            .send_command(&format!("chunky world {safe_world}"))
            .await?;
        handle
            .send_command(&format!("chunky radius {clamped_radius}"))
            .await?;
        handle.send_command("chunky start").await?;
        Ok(())
    }

    pub async fn cancel_chunky_pregen(&self, server_id: &str) -> DomainResult<()> {
        let handle = self
            .running
            .read()
            .await
            .get(server_id)
            .cloned()
            .ok_or_else(|| DomainError::Conflict("Server is offline".into()))?;
        handle.send_command("chunky cancel").await?;
        *handle.chunky.write().await = None;
        Ok(())
    }

    // =========================================================================
    // World Manager
    // =========================================================================

    pub fn list_worlds(&self, server_id: &str) -> DomainResult<Vec<WorldInfo>> {
        let server = self.require_server(server_id)?;
        world_service::list_worlds(&server)
    }

    pub async fn create_world(
        &self,
        server_id: &str,
        req: CreateWorldRequest,
    ) -> DomainResult<WorldInfo> {
        let mut server = self.require_server(server_id)?;
        if req.activate_immediately {
            if self.running.read().await.contains_key(server_id) {
                return Err(DomainError::Conflict(
                    "Stop the server before switching to a newly created world".into(),
                ));
            }
            let _ = self
                .create_backup(
                    server_id,
                    BackupTrigger::PreWorldSwitch,
                    Some(format!("Pre-world-switch backup before `{}`", req.name)),
                )
                .await;
        }
        let info = world_service::create_world(&mut server, &req)?;
        server.updated_at = Utc::now();
        self.repo.upsert_server(&server)?;
        Ok(info)
    }

    pub async fn switch_world(
        &self,
        server_id: &str,
        world_name: &str,
        backup_before_switch: bool,
    ) -> DomainResult<ServerInstance> {
        if self.running.read().await.contains_key(server_id) {
            return Err(DomainError::Conflict(
                "Stop the server before switching the active world".into(),
            ));
        }
        let safe_world = sanitize_slug(world_name)?;
        if backup_before_switch {
            let _ = self
                .create_backup(
                    server_id,
                    BackupTrigger::PreWorldSwitch,
                    Some(format!("Auto backup before switching to `{safe_world}`")),
                )
                .await;
        }
        let mut server = self.require_server(server_id)?;
        server.active_world = safe_world;
        server.updated_at = Utc::now();
        let cores = self.get_host_telemetry().cpu_cores;
        sync_all_server_configs(&server, cores)?;
        self.repo.upsert_server(&server)?;
        let switched_world_dir = Path::new(&server.server_dir).join(&server.active_world);
        self.heal_world_datapacks_with_logs(
            server_id,
            &switched_world_dir,
            &server.minecraft_version,
        )
        .await;
        Ok(server)
    }

    pub async fn import_world(
        &self,
        server_id: &str,
        source_path: &Path,
        target_name: &str,
    ) -> DomainResult<String> {
        let server = self.require_server(server_id)?;
        let server_dir = PathBuf::from(&server.server_dir);
        let mc_version = server.minecraft_version.clone();
        let src = source_path.to_path_buf();
        let tname = target_name.to_string();
        let imported_name = tokio::task::spawn_blocking(move || {
            world_service::import_world(&server, &src, &tname)
        })
        .await
        .map_err(|e| DomainError::Internal(format!("Import join error: {e}")))??;

        let imported_world_dir = server_dir.join(&imported_name);
        self.heal_world_datapacks_with_logs(server_id, &imported_world_dir, &mc_version)
            .await;

        Ok(imported_name)
    }

    async fn heal_world_datapacks_with_logs(
        &self,
        server_id: &str,
        world_dir: &Path,
        minecraft_version: &str,
    ) {
        let wdir = world_dir.to_path_buf();
        let mc_ver = minecraft_version.to_string();
        let outcome = tokio::task::spawn_blocking(move || {
            heal_world_datapacks_for_mc26(&wdir, &mc_ver)
        })
        .await;

        match outcome {
            Ok(Ok(healed)) if !healed.is_empty() => {
                let summary: Vec<String> = healed
                    .iter()
                    .map(|h| {
                        format!(
                            "{} ({}, min_y={}, height={}, logical_height={})",
                            h.pack_name, h.dimension_file, h.min_y, h.height, h.logical_height
                        )
                    })
                    .collect();
                let msg = format!(
                    "[AetherCore Auto-Fix] Datapack world lama otomatis diperbarui ke skema Minecraft {minecraft_version} (tinggi map kustom tetap terjaga & backup asli disimpan): {}",
                    summary.join("; ")
                );
                let line = self.logs.push(server_id, LogLevel::System, msg).await;
                self.events.emit_console_log(line);
            }
            Ok(Ok(_)) => {}
            Ok(Err(e)) => {
                let warn = self
                    .logs
                    .push(
                        server_id,
                        LogLevel::Warn,
                        format!("[AetherCore Auto-Fix] Pengecekan datapack dilewati: {e}"),
                    )
                    .await;
                self.events.emit_console_log(warn);
            }
            Err(e) => {
                tracing::warn!("Datapack healer join error: {e}");
            }
        }
    }

    pub async fn export_world(
        &self,
        server_id: &str,
        world_name: &str,
        dest_zip: &Path,
    ) -> DomainResult<u64> {
        let server = self.require_server(server_id)?;
        let wname = world_name.to_string();
        let dest = dest_zip.to_path_buf();
        tokio::task::spawn_blocking(move || world_service::export_world(&server, &wname, &dest))
            .await
            .map_err(|e| DomainError::Internal(format!("Export join error: {e}")))?
    }

    pub async fn reset_world_dimension(
        &self,
        server_id: &str,
        world_name: &str,
        dimension: DimensionKind,
    ) -> DomainResult<()> {
        if self.running.read().await.contains_key(server_id) {
            return Err(DomainError::Conflict(
                "Stop the server before resetting Nether or End dimensions".into(),
            ));
        }
        let server = self.require_server(server_id)?;
        world_service::reset_dimension(&server, world_name, dimension)
    }

    // =========================================================================
    // Backups & Google Drive Cloud Sync
    // =========================================================================

    pub fn list_backups(&self, server_id: &str) -> DomainResult<Vec<BackupRecord>> {
        self.repo.list_backups(server_id)
    }

    pub async fn create_backup(
        &self,
        server_id: &str,
        trigger: BackupTrigger,
        notes: Option<String>,
    ) -> DomainResult<BackupRecord> {
        let server = self.require_server(server_id)?;
        let handle = self.running.read().await.get(server_id).cloned();
        let rec = perform_backup(
            &self.app_data_dir,
            Arc::clone(&self.repo) as Arc<dyn BackupRepository>,
            Arc::clone(&self.secrets) as Arc<dyn SecretStore>,
            self.http.clone(),
            Arc::clone(&self.events),
            &server,
            handle,
            trigger,
            notes,
        )
        .await?;
        self.last_backup_at
            .lock()
            .await
            .insert(server_id.to_string(), Instant::now());
        Ok(rec)
    }

    pub async fn restore_backup(&self, server_id: &str, backup_id: &str) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        let record = self
            .repo
            .get_backup(backup_id)?
            .ok_or_else(|| DomainError::NotFound(format!("Backup {backup_id} not found")))?;

        if self.running.read().await.contains_key(server_id) {
            self.stop_server(server_id).await?;
        }

        // Mandatory pre-restore safety snapshot
        let _ = self
            .create_backup(
                server_id,
                BackupTrigger::PreRestoreSafety,
                Some(format!("Safety snapshot before restoring {}", record.filename)),
            )
            .await;

        restore_archive_into_server(
            PathBuf::from(&record.file_path),
            PathBuf::from(&server.server_dir),
            record.world_name,
        )
        .await
    }

    pub fn delete_backup(&self, backup_id: &str) -> DomainResult<()> {
        if let Some(rec) = self.repo.get_backup(backup_id)? {
            let p = Path::new(&rec.file_path);
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
        self.repo.delete_backup(backup_id)
    }

    pub fn get_gdrive_config(&self) -> DomainResult<GoogleDriveConfig> {
        self.repo.get_gdrive_config()
    }

    pub fn save_gdrive_config(&self, cfg: GoogleDriveConfig) -> DomainResult<GoogleDriveConfig> {
        self.repo.save_gdrive_config(&cfg)?;
        Ok(cfg)
    }

    /// Initiates Google Drive OAuth 2.0 + PKCE flow, returns the auth URL for the UI/OS browser,
    /// and completes token exchange asynchronously on localhost loopback redirect.
    pub async fn connect_gdrive(
        self: &Arc<Self>,
        client_id: String,
    ) -> DomainResult<String> {
        let (session, listener) = begin_pkce_oauth_flow(&client_id).await?;
        let auth_url = session.auth_url.clone();

        let svc = Arc::clone(self);
        let cid = client_id.trim().to_string();
        tokio::spawn(async move {
            match complete_pkce_oauth_flow(
                &svc.http,
                svc.secrets.as_ref(),
                &cid,
                &session,
                listener,
            )
            .await
            {
                Ok(email) => {
                    let mut cfg = svc.repo.get_gdrive_config().unwrap_or_default();
                    cfg.connected = true;
                    cfg.client_id = cid;
                    cfg.account_email = email;
                    let _ = svc.repo.save_gdrive_config(&cfg);
                }
                Err(e) => {
                    tracing::error!("Google Drive OAuth failed: {e}");
                }
            }
        });

        Ok(auth_url)
    }

    pub fn disconnect_gdrive(&self) -> DomainResult<GoogleDriveConfig> {
        clear_gdrive_tokens(self.secrets.as_ref())?;
        let mut cfg = self.repo.get_gdrive_config()?;
        cfg.connected = false;
        cfg.account_email = None;
        cfg.root_folder_id = None;
        self.repo.save_gdrive_config(&cfg)?;
        Ok(cfg)
    }

    pub async fn sync_backup_to_gdrive(&self, server_id: &str, backup_id: &str) -> DomainResult<String> {
        let server = self.require_server(server_id)?;
        let record = self
            .repo
            .get_backup(backup_id)?
            .ok_or_else(|| DomainError::NotFound(format!("Backup {backup_id} not found")))?;
        upload_backup_record_to_gdrive(
            &self.http,
            self.repo.as_ref(),
            self.secrets.as_ref(),
            &self.events,
            &server,
            &record,
        )
        .await
    }

    pub async fn list_gdrive_backups(&self, server_id: &str) -> DomainResult<Vec<CloudBackupItem>> {
        let server = self.require_server(server_id)?;
        let cfg = self.repo.get_gdrive_config()?;
        if !cfg.connected {
            return Ok(Vec::new());
        }
        let token = get_valid_access_token(&self.http, self.secrets.as_ref()).await?;
        let root_id = match cfg.root_folder_id {
            Some(id) if !id.is_empty() => id,
            _ => ensure_drive_folder(&self.http, &token, &cfg.root_folder_name, None).await?,
        };
        let server_folder_id =
            ensure_drive_folder(&self.http, &token, &server.name, Some(&root_id)).await?;
        list_remote_backups(&self.http, &token, &server_folder_id, &server.name).await
    }

    pub async fn download_and_restore_from_gdrive(
        &self,
        server_id: &str,
        file_id: &str,
        filename: &str,
    ) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        let safe_name = sanitize_filename(filename)?;
        let token = get_valid_access_token(&self.http, self.secrets.as_ref()).await?;
        let local_dest = backups_dir_for(&self.app_data_dir, &server.slug).join(&safe_name);

        download_remote_backup(&self.http, &token, file_id, &local_dest, |_, _| {}).await?;

        if self.running.read().await.contains_key(server_id) {
            self.stop_server(server_id).await?;
        }

        let _ = self
            .create_backup(
                server_id,
                BackupTrigger::PreRestoreSafety,
                Some(format!("Safety snapshot before Google Drive restore of {safe_name}")),
            )
            .await;

        restore_archive_into_server(
            local_dest,
            PathBuf::from(&server.server_dir),
            server.active_world,
        )
        .await
    }

    // =========================================================================
    // Safe Raw Config File Reader/Writer
    // =========================================================================

    pub fn list_editable_config_files(&self, server_id: &str) -> DomainResult<Vec<String>> {
        let server = self.require_server(server_id)?;
        let dir = Path::new(&server.server_dir);
        let candidates = [
            "server.properties",
            "plugins/Geyser-Spigot/config.yml",
            "config/Geyser-Fabric/config.yml",
            "plugins/floodgate/config.yml",
            "config/floodgate/config.yml",
            "plugins/ViaVersion/config.yml",
            "plugins/ViaBackwards/config.yml",
            "config/paper-global.yml",
            "config/paper-world-defaults.yml",
            "bukkit.yml",
            "spigot.yml",
            "purpur.yml",
        ];
        let mut found = Vec::new();
        for c in candidates {
            if dir.join(c).exists() {
                found.push(c.to_string());
            }
        }
        Ok(found)
    }

    pub fn read_config_file(&self, server_id: &str, relative_path: &str) -> DomainResult<String> {
        let server = self.require_server(server_id)?;
        let full = ensure_contained_path(Path::new(&server.server_dir), Path::new(relative_path))?;
        if !full.exists() {
            return Err(DomainError::NotFound(format!(
                "Config file `{relative_path}` not found"
            )));
        }
        Ok(std::fs::read_to_string(full)?)
    }

    pub fn write_config_file(
        &self,
        server_id: &str,
        relative_path: &str,
        content: &str,
    ) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        let full = ensure_contained_path(Path::new(&server.server_dir), Path::new(relative_path))?;
        if let Some(parent) = full.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(full, content)?;
        Ok(())
    }

    // =========================================================================
    // Aternos-Style Full Server File Manager
    // =========================================================================

    pub fn list_server_files(
        &self,
        server_id: &str,
        rel_dir: &str,
    ) -> DomainResult<Vec<ServerFileEntry>> {
        let server = self.require_server(server_id)?;
        file_service::list_server_files(&server, rel_dir)
    }

    pub fn create_server_directory(&self, server_id: &str, rel_path: &str) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        file_service::create_server_directory(&server, rel_path)
    }

    pub fn read_server_text_file(&self, server_id: &str, rel_path: &str) -> DomainResult<String> {
        let server = self.require_server(server_id)?;
        file_service::read_server_text_file(&server, rel_path)
    }

    pub fn write_server_text_file(
        &self,
        server_id: &str,
        rel_path: &str,
        content: &str,
    ) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        file_service::write_server_text_file(&server, rel_path, content)
    }

    pub fn rename_server_entry(
        &self,
        server_id: &str,
        old_rel_path: &str,
        new_name: &str,
    ) -> DomainResult<String> {
        let server = self.require_server(server_id)?;
        file_service::rename_server_entry(&server, old_rel_path, new_name)
    }

    pub async fn delete_server_entry(&self, server_id: &str, rel_path: &str) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        let is_running = self.running.read().await.contains_key(server_id);
        file_service::delete_server_entry(&server, rel_path, is_running)
    }

    pub async fn upload_files_to_server_dir(
        &self,
        server_id: &str,
        rel_dir: &str,
        source_paths: &[PathBuf],
    ) -> DomainResult<FileUploadResult> {
        let server = self.require_server(server_id)?;
        let is_running = self.running.read().await.contains_key(server_id);
        let result = file_service::upload_files_to_server_dir(
            self.repo.as_ref(),
            &server,
            is_running,
            rel_dir,
            source_paths,
        )?;
        if result.staged_count > 0 {
            let count = self.repo.list_staged(server_id)?.len();
            self.events.emit_pending_changes(PendingChangesEvent {
                server_id: server_id.to_string(),
                count,
            });
        }
        Ok(result)
    }

    pub fn open_server_folder_in_os(&self, server_id: &str, rel_dir: &str) -> DomainResult<()> {
        let server = self.require_server(server_id)?;
        file_service::open_server_folder_in_os(&server, rel_dir)
    }

    fn require_server(&self, server_id: &str) -> DomainResult<ServerInstance> {
        self.repo
            .get_server(server_id)?
            .ok_or_else(|| DomainError::NotFound(format!("Server `{server_id}` not found")))
    }

    pub async fn get_server_metrics(&self, server_id: &str) -> Option<ServerMetrics> {
        let handle = self.running.read().await.get(server_id).cloned()?;
        let (cpu, ram) = self.hardware.sample_process(handle.pid);
        Some(handle.snapshot_metrics(cpu, ram).await)
    }
}

fn build_idle_tunnel_status(server: &ServerInstance) -> TunnelStatus {
    let webrtc_port = compute_webrtc_port(server.crossplay.bedrock_port);
    let advertised = server
        .network
        .bedrock_relay_endpoint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && server.network.bedrock_relay_mode != BedrockRelayMode::AutoP2p)
        .map(|s| vec![s.to_string()])
        .unwrap_or_default();
    let fw_warn = detect_local_firewall_warning(webrtc_port);
    let lan_ip = detect_local_ipv4().ok().map(|ip| ip.to_string());
    let has_adv = !advertised.is_empty();

    match server.network.mode {
        NetworkMode::AetherDirect => TunnelStatus {
            server_id: server.id.clone(),
            mode: NetworkMode::AetherDirect,
            active: false,
            claim_url: None,
            java_endpoint: None,
            bedrock_host: None,
            bedrock_port: Some(server.crossplay.bedrock_port),
            latency_ms: None,
            public_ip: None,
            upnp_mapped: false,
            message: "AetherNet Mandiri siap (aktif otomatis saat Start — tanpa website/login)".into(),
            relay_region: None,
            nat_type: None,
            direct_java_endpoint: None,
            direct_ipv6_endpoint: None,
            bedrock_transport: Some(match server.network.bedrock_relay_mode {
                BedrockRelayMode::AutoP2p => "Direct WebRTC P2P + RakNet".into(),
                BedrockRelayMode::PlayitUdpHybrid => {
                    "Bedrock CGNAT Booster (Hybrid Playit UDP)".into()
                }
                BedrockRelayMode::CustomUdp => "Custom UDP Forward + Warden NXS".into(),
            }),
            direct_bedrock_host: None,
            direct_bedrock_port: None,
            bedrock_nat_warning: None,
            bedrock_advertised_endpoints: advertised,
            bedrock_webrtc_port: Some(webrtc_port),
            firewall_warning: fw_warn,
            lan_ip,
            bedrock_verified: has_adv,
        },
        NetworkMode::PlayitTunnel => TunnelStatus {
            server_id: server.id.clone(),
            mode: NetworkMode::PlayitTunnel,
            active: false,
            claim_url: None,
            java_endpoint: server.network.playit_java_address.clone(),
            bedrock_host: server.network.playit_bedrock_address.clone(),
            bedrock_port: server.network.playit_bedrock_port,
            latency_ms: None,
            public_ip: None,
            upnp_mapped: false,
            message: "Playit.gg tunnel idle (starts automatically with server)".into(),
            relay_region: Some("Playit.gg Global".into()),
            nat_type: None,
            direct_java_endpoint: None,
            direct_ipv6_endpoint: None,
            bedrock_transport: Some("Playit.gg UDP Tunnel".into()),
            direct_bedrock_host: None,
            direct_bedrock_port: None,
            bedrock_nat_warning: None,
            bedrock_advertised_endpoints: advertised,
            bedrock_webrtc_port: Some(webrtc_port),
            firewall_warning: None,
            lan_ip,
            bedrock_verified: has_adv,
        },
        NetworkMode::DirectUpnp => TunnelStatus {
            server_id: server.id.clone(),
            mode: NetworkMode::DirectUpnp,
            active: false,
            claim_url: None,
            java_endpoint: Some(format!("localhost:{}", server.network.java_port)),
            bedrock_host: Some("localhost".into()),
            bedrock_port: Some(server.crossplay.bedrock_port),
            latency_ms: None,
            public_ip: None,
            upnp_mapped: false,
            message: "Direct / Auto-UPnP / NAT-PMP ready".into(),
            relay_region: Some("Direct 0-Relay".into()),
            nat_type: None,
            direct_java_endpoint: None,
            direct_ipv6_endpoint: None,
            bedrock_transport: Some("Direct UDP + NetherNet P2P".into()),
            direct_bedrock_host: None,
            direct_bedrock_port: None,
            bedrock_nat_warning: None,
            bedrock_advertised_endpoints: advertised,
            bedrock_webrtc_port: Some(webrtc_port),
            firewall_warning: fw_warn,
            lan_ip,
            bedrock_verified: has_adv,
        },
        NetworkMode::CustomRelay => {
            let host = server
                .network
                .custom_relay_host
                .clone()
                .unwrap_or_else(|| "your-relay.example.com".into());
            TunnelStatus {
                server_id: server.id.clone(),
                mode: NetworkMode::CustomRelay,
                active: false,
                claim_url: None,
                java_endpoint: Some(format!(
                    "{host}:{}",
                    server
                        .network
                        .custom_relay_java_port
                        .unwrap_or(server.network.java_port)
                )),
                bedrock_host: Some(host),
                bedrock_port: Some(
                    server
                        .network
                        .custom_relay_bedrock_port
                        .unwrap_or(server.crossplay.bedrock_port),
                ),
                latency_ms: None,
                public_ip: None,
                upnp_mapped: false,
                message: "Custom Relay configured".into(),
                relay_region: Some("Custom VPS / FRP".into()),
                nat_type: None,
                direct_java_endpoint: None,
                direct_ipv6_endpoint: None,
                bedrock_transport: Some("Custom Relay UDP".into()),
                direct_bedrock_host: None,
                direct_bedrock_port: None,
                bedrock_nat_warning: None,
                bedrock_advertised_endpoints: advertised,
                bedrock_webrtc_port: Some(webrtc_port),
                firewall_warning: None,
                lan_ip,
                bedrock_verified: has_adv,
            }
        }
    }
}

fn copy_server_tree(src: &Path, dst: &Path) -> DomainResult<()> {
    std::fs::create_dir_all(dst)?;
    for entry in walkdir::WalkDir::new(src).into_iter().filter_map(Result::ok) {
        let p = entry.path();
        if p.file_name().and_then(|n| n.to_str()) == Some("session.lock") {
            continue;
        }
        let Ok(rel) = p.strip_prefix(src) else {
            continue;
        };
        if rel.as_os_str().is_empty() {
            continue;
        }
        let target = dst.join(rel);
        if p.is_dir() {
            std::fs::create_dir_all(&target)?;
        } else if p.is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(p, &target)?;
        }
    }
    Ok(())
}

fn make_create_server_steps(
    engine_title: &str,
    crossplay_enabled: bool,
    states: [(TaskStepState, Option<String>); 4],
) -> Vec<TaskStepStatus> {
    let [(s1, d1), (s2, d2), (s3, d3), (s4, d4)] = states;
    let mut list = vec![TaskStepStatus {
        title: format!("1. Unduh {engine_title}"),
        state: s1,
        detail: d1,
    }];
    if crossplay_enabled {
        list.push(TaskStepStatus {
            title: "2. Unduh Paket Cross-Play Paralel (Geyser, ViaVersion, Skins, Chunky)".into(),
            state: s2,
            detail: d2,
        });
        list.push(TaskStepStatus {
            title: "3. Konfigurasi Multi-Versi & Non-Premium / Non-Xbox".into(),
            state: s3,
            detail: d3,
        });
        list.push(TaskStepStatus {
            title: "4. Simpan Server & Siap Dimainkan".into(),
            state: s4,
            detail: d4,
        });
    } else {
        list.push(TaskStepStatus {
            title: "2. Sinkronisasi Konfigurasi Server & EULA".into(),
            state: s3,
            detail: d3,
        });
        list.push(TaskStepStatus {
            title: "3. Simpan Server & Siap Dimainkan".into(),
            state: s4,
            detail: d4,
        });
    }
    list
}

