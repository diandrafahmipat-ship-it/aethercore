use std::net::{TcpListener, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use aethercore_lib::application::app_service::AppService;
use aethercore_lib::application::events::{
    DownloadProgressEvent, EventSink, PendingChangesEvent, ServerStatusEvent, ThermalAlertEvent,
};
use aethercore_lib::domain::backup::BackupProgressEvent;
use aethercore_lib::domain::ports::ServerRepository;
use aethercore_lib::domain::server::{
    CreateServerRequest, CrossPlayConfig, JvmPreset, NetworkMode, PerformanceConfig, ServerEngine,
    ServerStatus,
};
use aethercore_lib::domain::telemetry::{
    ConsoleLogLine, HostTelemetry, ServerMetrics, TunnelStatus,
};

struct SpySink {
    statuses: Mutex<Vec<ServerStatus>>,
    tunnels: Mutex<Vec<TunnelStatus>>,
    downloads: Mutex<Vec<DownloadProgressEvent>>,
    logs: Mutex<Vec<String>>,
}

impl SpySink {
    fn new() -> Self {
        Self {
            statuses: Mutex::new(Vec::new()),
            tunnels: Mutex::new(Vec::new()),
            downloads: Mutex::new(Vec::new()),
            logs: Mutex::new(Vec::new()),
        }
    }
}

impl EventSink for SpySink {
    fn emit_console_log(&self, line: ConsoleLogLine) {
        println!("[CONSOLE {:?}] {}", line.level, line.clean);
        if let Ok(mut g) = self.logs.lock() {
            g.push(line.clean);
        }
    }
    fn emit_server_status(&self, ev: ServerStatusEvent) {
        println!("[STATUS] {} -> {:?}", ev.server_id, ev.status);
        if let Ok(mut g) = self.statuses.lock() {
            g.push(ev.status);
        }
    }
    fn emit_host_telemetry(&self, _telemetry: HostTelemetry) {}
    fn emit_server_metrics(&self, _metrics: ServerMetrics) {}
    fn emit_download_progress(&self, ev: DownloadProgressEvent) {
        if let Ok(mut g) = self.downloads.lock() {
            g.push(ev);
        }
    }
    fn emit_backup_progress(&self, _ev: BackupProgressEvent) {}
    fn emit_tunnel_status(&self, status: TunnelStatus) {
        println!(
            "[TUNNEL] active={} claim={:?} java={:?} bedrock={:?}:{:?} msg={}",
            status.active,
            status.claim_url,
            status.java_endpoint,
            status.bedrock_host,
            status.bedrock_port,
            status.message
        );
        if let Ok(mut g) = self.tunnels.lock() {
            g.push(status);
        }
    }
    fn emit_pending_changes(&self, _ev: PendingChangesEvent) {}
    fn emit_thermal_alert(&self, _ev: ThermalAlertEvent) {}
}

/// Sends a real Minecraft Java Server List Ping (SLP) packet and returns the JSON status response.
async fn ping_minecraft_java_slp(port: u16) -> Result<String, String> {
    let mut stream = tokio::time::timeout(
        Duration::from_secs(5),
        TcpStream::connect(("127.0.0.1", port)),
    )
    .await
    .map_err(|_| "TCP connect timeout".to_string())?
    .map_err(|e| format!("TCP connect failed: {e}"))?;

    // Handshake packet: packet_id=0x00, protocol=-1 (varint 0x00 or 769), host="127.0.0.1", port, next_state=1 (status)
    let mut handshake = Vec::new();
    write_varint(&mut handshake, 0x00); // packet ID
    write_varint(&mut handshake, 769); // protocol version
    let host = b"127.0.0.1";
    write_varint(&mut handshake, host.len() as i32);
    handshake.extend_from_slice(host);
    handshake.extend_from_slice(&port.to_be_bytes());
    write_varint(&mut handshake, 1); // next state: status

    let mut packet = Vec::new();
    write_varint(&mut packet, handshake.len() as i32);
    packet.extend_from_slice(&handshake);
    // Status Request packet: length=1, packet_id=0x00
    packet.push(1);
    packet.push(0);

    stream
        .write_all(&packet)
        .await
        .map_err(|e| format!("Write SLP failed: {e}"))?;

    let mut buf = vec![0u8; 8192];
    let n = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buf))
        .await
        .map_err(|_| "Read SLP timeout".to_string())?
        .map_err(|e| format!("Read SLP failed: {e}"))?;

    if n == 0 {
        return Err("Empty SLP response".into());
    }
    let text = String::from_utf8_lossy(&buf[..n]).to_string();
    if let Some(start) = text.find('{') {
        Ok(text[start..].to_string())
    } else {
        Err(format!("Non-JSON SLP response ({n} bytes): {text:?}"))
    }
}

fn write_varint(out: &mut Vec<u8>, mut value: i32) {
    loop {
        let mut temp = (value & 0x7F) as u8;
        value = ((value as u32) >> 7) as i32;
        if value != 0 {
            temp |= 0x80;
        }
        out.push(temp);
        if value == 0 {
            break;
        }
    }
}

/// Sends a real Minecraft Bedrock RakNet Unconnected Ping (0x01) UDP datagram and returns the Pong MOTD string.
fn ping_minecraft_bedrock_raknet(port: u16) -> Result<String, String> {
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("UDP bind failed: {e}"))?;
    sock.set_read_timeout(Some(Duration::from_secs(4)))
        .map_err(|e| format!("UDP timeout cfg failed: {e}"))?;

    // RakNet Unconnected Ping: 0x01 + 8-byte time + 16-byte OFFLINE_MESSAGE_DATA_ID magic + 8-byte client GUID
    let magic: [u8; 16] = [
        0x00, 0xff, 0xff, 0x00, 0xfe, 0xfe, 0xfe, 0xfe, 0xfd, 0xfd, 0xfd, 0xfd, 0x12, 0x34, 0x56,
        0x78,
    ];
    let mut ping = Vec::with_capacity(33);
    ping.push(0x01);
    ping.extend_from_slice(&12345678u64.to_be_bytes());
    ping.extend_from_slice(&magic);
    ping.extend_from_slice(&987654321u64.to_be_bytes());

    sock.send_to(&ping, ("127.0.0.1", port))
        .map_err(|e| format!("UDP send failed: {e}"))?;

    let mut resp = [0u8; 2048];
    let (n, _) = sock
        .recv_from(&mut resp)
        .map_err(|e| format!("UDP recv failed: {e}"))?;
    if n < 35 || resp[0] != 0x1c {
        return Err(format!("Unexpected RakNet response: len={n}, id={:#x}", resp[0]));
    }
    let str_len = u16::from_be_bytes([resp[33], resp[34]]) as usize;
    let end = (35 + str_len).min(n);
    Ok(String::from_utf8_lossy(&resp[35..end]).to_string())
}

#[tokio::test]
#[ignore = "Live E2E integration test (downloads JDK 25, Paper 26.3, Cross-Play suite, Playit.gg, boots server, pings Java TCP + Bedrock UDP)"]
async fn live_e2e_paper_26_3_java_25_port_guard_crossplay_and_playit() {
    let dir = tempfile::tempdir().unwrap();
    let spy = Arc::new(SpySink::new());
    let service = AppService::initialize(dir.path().to_path_buf(), spy.clone()).unwrap();

    // 1. Occupy default Minecraft ports (25565 TCP & 19132 UDP) to simulate another running server!
    let blocker_tcp = TcpListener::bind(("0.0.0.0", 25565)).unwrap();
    let blocker_udp = UdpSocket::bind(("0.0.0.0", 19132)).unwrap();

    let suggested = service.suggest_free_ports(Some(25565), Some(19132)).unwrap();
    println!("[E2E] Suggested ports while 25565/19132 occupied: {suggested:?}");
    assert!(suggested.java_was_busy, "Must detect 25565 TCP is occupied");
    assert!(suggested.bedrock_was_busy, "Must detect 19132 UDP is occupied");
    assert_ne!(suggested.java_port, 25565);
    assert_ne!(suggested.bedrock_port, 19132);

    // 2. Create a real Paper 26.3 server with Universal Cross-Play + Non-Premium / Non-Xbox
    let req = CreateServerRequest {
        name: "E2E Aether 26.3".into(),
        engine: ServerEngine::Paper,
        minecraft_version: "26.3".into(),
        motd: Some("AetherCore E2E Verified".into()),
        max_players: Some(20),
        java_port: 25565, // Intentionally request occupied port to test automatic safety!
        crossplay: CrossPlayConfig {
            bedrock_port: 19132, // Intentionally request occupied port too!
            ..CrossPlayConfig::default()
        },
        performance: PerformanceConfig {
            min_ram_mb: 1024,
            max_ram_mb: 2048,
            jvm_preset: JvmPreset::LowLatencyZgc,
            view_distance: 8,
            simulation_distance: 6,
            async_chunk_threads: Some(2),
            custom_jvm_args: vec![],
        },
        network_mode: NetworkMode::PlayitTunnel,
        accept_eula: true,
    };

    let created = service.create_server(req).await.unwrap();
    println!(
        "[E2E] Created server id={} tcp={} udp={} build={:?}",
        created.id, created.network.java_port, created.crossplay.bedrock_port, created.engine_build
    );
    assert_ne!(created.network.java_port, 25565);
    assert_ne!(created.crossplay.bedrock_port, 19132);

    // 3. Occupy EVEN the newly assigned TCP port right before start_server to test Pre-Flight Port Guard!
    let preflight_blocker = TcpListener::bind(("0.0.0.0", created.network.java_port)).unwrap();

    // 4. Start server (auto-reassigns port, auto-downloads Temurin JDK 25, starts Playit v2.1.1, boots Paper 26.3!)
    service.start_server(&created.id).await.unwrap();

    let updated = service.repo.get_server(&created.id).unwrap().unwrap();
    println!(
        "[E2E] Post-Preflight Guard ports: tcp={} (was {}) udp={}",
        updated.network.java_port, created.network.java_port, updated.crossplay.bedrock_port
    );
    assert_ne!(
        updated.network.java_port, created.network.java_port,
        "Pre-flight Port Guard must reassign occupied TCP port before JVM starts"
    );

    // 5. Wait up to 180s for Paper 26.3 to reach ServerStatus::Online (first boot patches MC jar + generates world)
    let mut became_online = false;
    let mut saw_crash = false;
    for _ in 0..180 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Ok(g) = spy.statuses.lock() {
            if g.contains(&ServerStatus::Online) {
                became_online = true;
                break;
            }
            if g.contains(&ServerStatus::Crashed) {
                saw_crash = true;
                break;
            }
        }
    }

    assert!(!saw_crash, "Paper 26.3 crashed during startup!");
    assert!(became_online, "Paper 26.3 did not reach Online status within timeout!");

    // Give Geyser 3 seconds to finish binding UDP socket after Done
    tokio::time::sleep(Duration::from_secs(3)).await;

    // 6. Verify real Minecraft Java TCP SLP handshake succeeds!
    let java_slp = ping_minecraft_java_slp(updated.network.java_port).await;
    println!("[E2E] REAL JAVA TCP SLP RESPONSE: {java_slp:?}");
    assert!(
        java_slp.is_ok(),
        "Java TCP SLP ping failed on port {}: {:?}",
        updated.network.java_port,
        java_slp
    );

    // 7. Verify real Minecraft Bedrock UDP RakNet ping succeeds (GeyserMC)!
    let bedrock_pong = ping_minecraft_bedrock_raknet(updated.crossplay.bedrock_port);
    println!("[E2E] REAL BEDROCK UDP RAKNET PONG: {bedrock_pong:?}");
    assert!(
        bedrock_pong.is_ok(),
        "Bedrock UDP RakNet ping failed on port {}: {:?}",
        updated.crossplay.bedrock_port,
        bedrock_pong
    );
    assert!(
        bedrock_pong.as_ref().unwrap().starts_with("MCPE;"),
        "Expected MCPE RakNet pong, got: {:?}",
        bedrock_pong
    );

    // 8. Verify Playit.gg v2.1.1 generated a real claim URL!
    let tunnel = service.get_tunnel_status(&created.id).await.unwrap();
    println!("[E2E] PLAYIT TUNNEL STATUS: {tunnel:?}");
    assert!(
        tunnel.claim_url.as_deref().is_some_and(|u| u.starts_with("https://playit.gg/claim/")),
        "Playit.gg v2.1.1 must emit a valid https://playit.gg/claim/... link! Got: {tunnel:?}"
    );

    // 8b. Verify NO unstable Via SNAPSHOT jars were installed, and LuckPerms + Role System sync live!
    let plugins_dir = std::path::Path::new(&updated.server_dir).join("plugins");
    let jar_names: Vec<String> = std::fs::read_dir(&plugins_dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    println!("[E2E] Installed plugin jars: {jar_names:?}");
    assert!(
        !jar_names.iter().any(|n| {
            let l = n.to_ascii_lowercase();
            (l.starts_with("viaversion") || l.starts_with("viabackwards") || l.starts_with("viarewind"))
                && l.contains("snapshot")
        }),
        "ViaVersion suite MUST install STABLE releases (never SNAPSHOT): {jar_names:?}"
    );
    let roles_state = service.get_server_roles_state(&created.id).unwrap();
    assert!(
        roles_state.luckperms_installed,
        "LuckPerms must be installed by default for Owner/Admin role permissions"
    );
    let owner_role = roles_state.roles.iter().find(|r| r.is_owner).unwrap();
    let sync_report = service
        .assign_player_role(&created.id, "E2EOwner", &owner_role.id)
        .await
        .unwrap();
    println!("[E2E] Role Sync Report: {sync_report:?}");
    assert!(sync_report.applied_live);
    assert!(sync_report.commands_dispatched > 0);

    // 9. Clean shutdown
    service.stop_server(&created.id).await.unwrap();
    drop(preflight_blocker);
    drop(blocker_tcp);
    drop(blocker_udp);
}
