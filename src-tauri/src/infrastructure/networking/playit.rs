use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, Mutex, RwLock};
use uuid::Uuid;

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::security::sanitize_relative_path;
use crate::domain::server::NetworkMode;
use crate::domain::telemetry::TunnelStatus;
use crate::infrastructure::providers::http::HttpClient;

const PLAYIT_API_BASE: &str = "https://api.playit.gg";

#[derive(Deserialize)]
struct GitHubRelease {
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

#[derive(Debug, Clone, Deserialize)]
struct PlayitTunnelState {
    display_address: String,
    destination: String,
    #[serde(default)]
    is_disabled: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct PlayitAgentState {
    #[serde(default)]
    tunnels: Vec<PlayitTunnelState>,
    #[serde(default)]
    login_link: Option<String>,
}

#[derive(Serialize)]
struct ClaimSetupReq {
    code: String,
    agent_type: &'static str,
    version: &'static str,
}

#[derive(Serialize)]
struct ClaimExchangeReq {
    code: String,
}

#[derive(Deserialize)]
struct PlayitApiEnvelope<T> {
    status: String,
    data: Option<T>,
}

#[derive(Deserialize)]
struct ClaimExchangeData {
    secret_key: String,
}

pub fn playit_binary_path(bin_dir: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        bin_dir.join("playitd.exe")
    } else {
        bin_dir.join("playit")
    }
}

/// Downloads the official Playit.gg v2 daemon (`playitd`) binary for the current OS and CPU architecture.
/// Uses GitHub's rate-limit-free `/releases/latest/download/<asset>` endpoint first (with API fallback)
/// so users behind shared ISP CGNAT never hit GitHub's 60 req/hr unauthenticated API limit.
pub async fn ensure_playit_binary<F>(
    http: &HttpClient,
    bin_dir: &Path,
    mut on_progress: F,
) -> DomainResult<PathBuf>
where
    F: FnMut(u64, Option<u64>, u64),
{
    let dest = playit_binary_path(bin_dir);
    if dest.exists() {
        return Ok(dest);
    }

    tokio::fs::create_dir_all(bin_dir).await?;
    let candidates = select_playit_asset_candidates()?;

    let mut last_err: Option<DomainError> = None;
    let mut downloaded = false;

    // 1. Primary path: direct `/releases/latest/download/<asset>` (zero API rate limits!)
    for asset_name in candidates {
        let direct_url = format!(
            "https://github.com/playit-cloud/playit-agent/releases/latest/download/{asset_name}"
        );
        let res = if asset_name.ends_with(".tar.gz") {
            let archive_path = bin_dir.join(asset_name);
            match http
                .download_file_with_speed(&direct_url, &archive_path, None, &mut on_progress)
                .await
            {
                Ok(_) => {
                    let arc_clone = archive_path.clone();
                    let dest_clone = dest.clone();
                    let ex = tokio::task::spawn_blocking(move || {
                        extract_playit_tar_gz(&arc_clone, &dest_clone)
                    })
                    .await
                    .map_err(|e| DomainError::Internal(format!("Playit extract join error: {e}")))?;
                    let _ = tokio::fs::remove_file(&archive_path).await;
                    ex
                }
                Err(e) => Err(e),
            }
        } else {
            http.download_file_with_speed(&direct_url, &dest, None, &mut on_progress)
                .await
                .map(|_| ())
        };

        match res {
            Ok(()) => {
                downloaded = true;
                break;
            }
            Err(e) => last_err = Some(e),
        }
    }

    // 2. Fallback: GitHub Releases API discovery
    if !downloaded {
        let release: GitHubRelease = http
            .get_json("https://api.github.com/repos/playit-cloud/playit-agent/releases/latest")
            .await
            .map_err(|api_err| last_err.unwrap_or(api_err))?;

        let asset = candidates
            .iter()
            .find_map(|name| release.assets.iter().find(|a| a.name == *name))
            .ok_or_else(|| {
                DomainError::NotFound(format!(
                    "Could not locate Playit.gg release asset (tried {:?})",
                    candidates
                ))
            })?;

        if asset.name.ends_with(".tar.gz") {
            let archive_path = bin_dir.join(&asset.name);
            http.download_file_with_speed(&asset.browser_download_url, &archive_path, None, on_progress)
                .await?;
            let arc_clone = archive_path.clone();
            let dest_clone = dest.clone();
            tokio::task::spawn_blocking(move || extract_playit_tar_gz(&arc_clone, &dest_clone))
                .await
                .map_err(|e| DomainError::Internal(format!("Playit extract join error: {e}")))??;
            let _ = tokio::fs::remove_file(&archive_path).await;
        } else {
            http.download_file_with_speed(&asset.browser_download_url, &dest, None, on_progress)
                .await?;
        }
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&dest)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&dest, perms)?;
    }

    Ok(dest)
}

fn extract_playit_tar_gz(archive_path: &Path, dest_bin: &Path) -> DomainResult<()> {
    let file = std::fs::File::open(archive_path)?;
    let dec = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(dec);
    let entries = archive
        .entries()
        .map_err(|e| DomainError::Archive(format!("Invalid Playit tar.gz: {e}")))?;

    for entry_res in entries {
        let mut entry =
            entry_res.map_err(|e| DomainError::Archive(format!("Playit tar entry error: {e}")))?;
        let raw_path = entry
            .path()
            .map_err(|e| DomainError::Archive(format!("Playit tar path error: {e}")))?;
        let safe_rel = sanitize_relative_path(&raw_path.to_string_lossy())?;
        let fname = safe_rel
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        if fname == "playitd" || fname == "playit" {
            let mut out = std::fs::File::create(dest_bin)?;
            std::io::copy(&mut entry, &mut out)?;
            return Ok(());
        }
    }

    Err(DomainError::Archive(
        "Playit archive did not contain playitd/playit binary".into(),
    ))
}

fn select_playit_asset_candidates() -> DomainResult<&'static [&'static str]> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok(&["playit-linux-amd64"])
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Ok(&["playit-linux-aarch64"])
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Ok(&[
            "playitd-windows-x86_64-signed.exe",
            "playitd-windows-x86_64.exe",
            "playit-windows-x86_64-signed.exe",
        ])
    } else if cfg!(target_os = "macos") {
        Ok(&["playit-macos-universal.tar.gz"])
    } else {
        Err(DomainError::Network(
            "Unsupported OS/arch for automatic Playit.gg download".into(),
        ))
    }
}

/// Active Playit.gg v2 daemon (`playitd --ipc stdio`) process tied to a server lifecycle.
pub struct PlayitHandle {
    pub status: Arc<RwLock<TunnelStatus>>,
    stdin_tx: mpsc::Sender<String>,
    kill_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    stopped: Arc<AtomicBool>,
}

impl PlayitHandle {
    pub async fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        let _ = self
            .stdin_tx
            .send(r#"{"ipc_version":3,"request_id":99,"request":{"type":"stop"}}"#.to_string())
            .await;
        if let Some(tx) = self.kill_tx.lock().await.take() {
            let _ = tx.send(());
        }
        let mut st = self.status.write().await;
        st.active = false;
        st.message = "Playit.gg tunnel stopped".to_string();
    }
}

/// Spawns `playitd` with `--secret-path <path> --ipc stdio`, subscribes to JSON lifecycle events,
/// automatically runs the Playit Claim flow on first use, and publishes real public TCP/UDP endpoints.
#[allow(clippy::too_many_arguments)]
pub async fn start_playit_agent<F>(
    server_id: String,
    http: HttpClient,
    playit_bin: &Path,
    secret_path: &Path,
    local_java_port: u16,
    local_bedrock_port: u16,
    initial_java_addr: Option<String>,
    initial_bedrock_host: Option<String>,
    initial_bedrock_port: Option<u16>,
    on_update: F,
) -> DomainResult<Arc<PlayitHandle>>
where
    F: Fn(TunnelStatus) + Send + Sync + 'static,
{
    if let Some(parent) = secret_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let mut cmd = Command::new(playit_bin);
    cmd.arg("--secret-path")
        .arg(secret_path)
        .arg("--ipc")
        .arg("stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        DomainError::Network(format!(
            "Failed to launch Playit.gg daemon {}: {e}",
            playit_bin.display()
        ))
    })?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| DomainError::Network("Failed to capture Playit.gg stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| DomainError::Network("Failed to capture Playit.gg stdout".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| DomainError::Network("Failed to capture Playit.gg stderr".into()))?;

    let initial_status = TunnelStatus {
        server_id: server_id.clone(),
        mode: NetworkMode::PlayitTunnel,
        active: false,
        claim_url: None,
        java_endpoint: initial_java_addr,
        bedrock_host: initial_bedrock_host,
        bedrock_port: initial_bedrock_port,
        latency_ms: None,
        public_ip: None,
        upnp_mapped: false,
        message: "Menghubungkan ke daemon Playit.gg...".to_string(),
        relay_region: Some("Playit.gg Global".to_string()),
        nat_type: None,
        direct_java_endpoint: None,
        direct_ipv6_endpoint: None,
        bedrock_transport: Some("Playit.gg UDP Tunnel".to_string()),
        direct_bedrock_host: None,
        direct_bedrock_port: None,
        bedrock_nat_warning: None,
        bedrock_advertised_endpoints: Vec::new(),
        bedrock_webrtc_port: Some(
            crate::infrastructure::networking::upnp::compute_webrtc_port(local_bedrock_port),
        ),
        firewall_warning: None,
        lan_ip: crate::infrastructure::networking::upnp::detect_local_ipv4()
            .ok()
            .map(|ip| ip.to_string()),
        bedrock_verified: false,
    };

    let status = Arc::new(RwLock::new(initial_status.clone()));
    let (stdin_tx, mut stdin_rx) = mpsc::channel::<String>(32);
    let (kill_tx, mut kill_rx) = tokio::sync::oneshot::channel::<()>();
    let stopped = Arc::new(AtomicBool::new(false));
    let claim_started = Arc::new(AtomicBool::new(false));
    let cb = Arc::new(on_update);
    cb(initial_status);

    // Send initial IPC v3 subscribe request immediately
    let _ = stdin_tx
        .send(r#"{"ipc_version":3,"request_id":1,"request":{"type":"subscribe"}}"#.to_string())
        .await;

    // Stdin JSON writer task
    tokio::spawn(async move {
        let mut stdin = stdin;
        while let Some(msg) = stdin_rx.recv().await {
            if stdin.write_all(msg.as_bytes()).await.is_err() {
                break;
            }
            if stdin.write_all(b"\n").await.is_err() {
                break;
            }
            if stdin.flush().await.is_err() {
                break;
            }
        }
    });

    // Stdout JSON IPC reader task
    {
        let st = Arc::clone(&status);
        let cb_c = Arc::clone(&cb);
        let stdin_tx_c = stdin_tx.clone();
        let claim_flag = Arc::clone(&claim_started);
        let stopped_c = Arc::clone(&stopped);
        let http_c = http.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if let Some(lifecycle) = extract_playit_lifecycle(&line) {
                    handle_playit_lifecycle(
                        &st,
                        &cb_c,
                        &stdin_tx_c,
                        &claim_flag,
                        &stopped_c,
                        &http_c,
                        local_java_port,
                        local_bedrock_port,
                        &lifecycle,
                    )
                    .await;
                }
            }
        });
    }

    // Drain stderr cleanly so child pipe never blocks
    tokio::spawn(async move {
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(_line)) = reader.next_line().await {}
    });

    // Wait / shutdown monitor
    {
        let st = Arc::clone(&status);
        let cb_c = Arc::clone(&cb);
        let stopped_c = Arc::clone(&stopped);
        tokio::spawn(async move {
            tokio::select! {
                _ = child.wait() => {}
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
            stopped_c.store(true, Ordering::SeqCst);
            let mut guard = st.write().await;
            guard.active = false;
            guard.message = "Playit.gg tunnel disconnected".to_string();
            let snapshot = guard.clone();
            drop(guard);
            cb_c(snapshot);
        });
    }

    Ok(Arc::new(PlayitHandle {
        status,
        stdin_tx,
        kill_tx: Mutex::new(Some(kill_tx)),
        stopped,
    }))
}

/// Extracts the `AgentLifecycle` JSON object from either a `subscribe` response or a `lifecycle` event.
pub fn extract_playit_lifecycle(line: &str) -> Option<Value> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let val: Value = serde_json::from_str(trimmed).ok()?;
    let kind = val.get("message_kind").and_then(Value::as_str)?;
    match kind {
        "response" => {
            let resp = val.pointer("/data/response")?;
            if resp.get("type").and_then(Value::as_str) == Some("subscribe") {
                resp.pointer("/data/snapshot/lifecycle").cloned()
            } else {
                None
            }
        }
        "event" => {
            let ev = val.pointer("/data/event")?;
            if ev.get("type").and_then(Value::as_str) == Some("lifecycle") {
                ev.get("data").cloned()
            } else {
                None
            }
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_playit_lifecycle<F>(
    status: &Arc<RwLock<TunnelStatus>>,
    cb: &Arc<F>,
    stdin_tx: &mpsc::Sender<String>,
    claim_started: &Arc<AtomicBool>,
    stopped: &Arc<AtomicBool>,
    http: &HttpClient,
    local_java_port: u16,
    local_bedrock_port: u16,
    lifecycle: &Value,
) where
    F: Fn(TunnelStatus) + Send + Sync + 'static,
{
    let state = lifecycle
        .get("state")
        .and_then(Value::as_str)
        .unwrap_or_default();

    match state {
        "waiting_for_secret" | "has_invalid_secret" => {
            if !claim_started.swap(true, Ordering::SeqCst) {
                let st_c = Arc::clone(status);
                let cb_c = Arc::clone(cb);
                let tx_c = stdin_tx.clone();
                let stop_c = Arc::clone(stopped);
                let http_c = http.clone();
                tokio::spawn(async move {
                    run_playit_claim_flow(
                        st_c,
                        cb_c,
                        tx_c,
                        stop_c,
                        http_c,
                        local_java_port,
                        local_bedrock_port,
                    )
                    .await;
                });
            }
        }
        "starting" => {
            let snapshot = {
                let mut guard = status.write().await;
                guard.message = "Playit.gg agent sedang menghubungkan ke server global...".into();
                guard.clone()
            };
            cb(snapshot);
        }
        "running" => {
            let Some(data) = lifecycle.get("data") else {
                return;
            };
            let Ok(agent) = serde_json::from_value::<PlayitAgentState>(data.clone()) else {
                return;
            };
            let (java_ep, bedrock_pair, active_count) =
                extract_tunnel_endpoints(&agent.tunnels, local_java_port, local_bedrock_port);

            let snapshot = {
                let mut guard = status.write().await;
                guard.active = true;
                if let Some(j) = java_ep {
                    guard.java_endpoint = Some(j);
                }
                if let Some((bh, bp)) = bedrock_pair {
                    guard.bedrock_host = Some(bh);
                    guard.bedrock_port = Some(bp);
                }
                if active_count == 0 {
                    guard.claim_url = agent
                        .login_link
                        .or_else(|| Some("https://playit.gg/account/tunnels".into()));
                    guard.message = format!(
                        "Agen Playit.gg terhubung! Tambahkan tunnel Java TCP :{local_java_port} & Bedrock UDP :{local_bedrock_port} di Playit.gg."
                    );
                } else {
                    guard.claim_url = None;
                    guard.message = format!(
                        "Playit.gg Public Tunnel Online ({active_count} tunnel aktif)"
                    );
                }
                guard.clone()
            };
            cb(snapshot);
        }
        "error" | "disabled_over_limit" => {
            let err_msg = lifecycle
                .pointer("/data/message")
                .and_then(Value::as_str)
                .unwrap_or("Playit.gg daemon error");
            let snapshot = {
                let mut guard = status.write().await;
                guard.active = false;
                guard.message = format!("Playit.gg: {err_msg}");
                guard.clone()
            };
            cb(snapshot);
        }
        _ => {}
    }
}

/// Extracts Java/Rust (`host:port`) and Bedrock (`(host, udp_port)`) public endpoints from Playit tunnels.
fn extract_tunnel_endpoints(
    tunnels: &[PlayitTunnelState],
    local_java_port: u16,
    local_bedrock_port: u16,
) -> (Option<String>, Option<(String, u16)>, usize) {
    let enabled: Vec<&PlayitTunnelState> = tunnels.iter().filter(|t| !t.is_disabled).collect();
    let java_suffix = format!(":{local_java_port}");
    let bedrock_suffix = format!(":{local_bedrock_port}");

    let mut java_ep: Option<String> = None;
    let mut bedrock_pair: Option<(String, u16)> = None;

    for t in &enabled {
        let addr = t.display_address.trim();
        if addr.is_empty() {
            continue;
        }
        if t.destination.ends_with(&bedrock_suffix)
            || addr.contains(".at.ply.gg")
            || addr.contains("bedrock")
        {
            if let Some((h, p)) = split_host_port(addr) {
                bedrock_pair = Some((h, p));
                continue;
            }
        }
        if t.destination.ends_with(&java_suffix) || addr.contains(".joinmc.link") {
            java_ep = Some(addr.to_string());
        }
    }

    // Fallback matching if tunnel uses custom ports on playit dashboard
    if java_ep.is_none() {
        if let Some(first) = enabled.first() {
            let addr = first.display_address.trim();
            if !addr.is_empty() {
                java_ep = Some(addr.to_string());
            }
        }
    }
    if bedrock_pair.is_none() {
        for t in &enabled {
            let addr = t.display_address.trim();
            if java_ep.as_deref() != Some(addr) {
                if let Some((h, p)) = split_host_port(addr) {
                    bedrock_pair = Some((h, p));
                    break;
                }
            }
        }
    }

    (java_ep, bedrock_pair, enabled.len())
}

fn split_host_port(addr: &str) -> Option<(String, u16)> {
    let (host, port_str) = addr.rsplit_once(':')?;
    let port = port_str.parse::<u16>().ok()?;
    if host.is_empty() {
        return None;
    }
    Some((host.to_string(), port))
}

async fn run_playit_claim_flow<F>(
    status: Arc<RwLock<TunnelStatus>>,
    cb: Arc<F>,
    stdin_tx: mpsc::Sender<String>,
    stopped: Arc<AtomicBool>,
    http: HttpClient,
    local_java_port: u16,
    local_bedrock_port: u16,
) where
    F: Fn(TunnelStatus) + Send + Sync + 'static,
{
    let raw_hex = Uuid::new_v4().simple().to_string();
    let claim_code = raw_hex.chars().take(10).collect::<String>();
    let claim_url = format!("https://playit.gg/claim/{claim_code}");

    {
        let snapshot = {
            let mut guard = status.write().await;
            guard.active = false;
            guard.claim_url = Some(claim_url.clone());
            guard.message = format!(
                "Buka Claim Link untuk menghubungkan Playit.gg (forward TCP :{local_java_port} & UDP :{local_bedrock_port})"
            );
            guard.clone()
        };
        cb(snapshot);
    }

    let setup_url = format!("{PLAYIT_API_BASE}/claim/setup");
    let exchange_url = format!("{PLAYIT_API_BASE}/claim/exchange");

    // Step 1: Poll claim/setup until user accepts in browser (up to 15 minutes)
    let mut accepted = false;
    for _ in 0..450 {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let res = http
            .inner()
            .post(&setup_url)
            .json(&ClaimSetupReq {
                code: claim_code.clone(),
                agent_type: "assignable",
                version: "aethercore 1.0.12",
            })
            .send()
            .await;

        if let Ok(resp) = res {
            if let Ok(env) = resp.json::<PlayitApiEnvelope<String>>().await {
                if env.status == "success" {
                    match env.data.as_deref() {
                        Some("WaitingForUser") => {
                            let snapshot = {
                                let mut guard = status.write().await;
                                guard.message =
                                    "Link dibuka — klik 'Add Agent' / Approve di browser Anda...".into();
                                guard.clone()
                            };
                            cb(snapshot);
                        }
                        Some("UserAccepted") => {
                            accepted = true;
                            break;
                        }
                        Some("UserRejected") => {
                            let snapshot = {
                                let mut guard = status.write().await;
                                guard.message =
                                    "Klaim Playit.gg ditolak. Klik Start Tunnel untuk membuat link baru.".into();
                                guard.claim_url = None;
                                guard.clone()
                            };
                            cb(snapshot);
                            return;
                        }
                        _ => {}
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    if !accepted || stopped.load(Ordering::SeqCst) {
        return;
    }

    // Step 2: Exchange accepted claim code for Playit agent secret key
    for _ in 0..30 {
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        let res = http
            .inner()
            .post(&exchange_url)
            .json(&ClaimExchangeReq {
                code: claim_code.clone(),
            })
            .send()
            .await;

        if let Ok(resp) = res {
            if let Ok(env) = resp.json::<PlayitApiEnvelope<ClaimExchangeData>>().await {
                if env.status == "success" {
                    if let Some(secret_data) = env.data {
                        let req = serde_json::json!({
                            "ipc_version": 3,
                            "request_id": 2,
                            "request": {
                                "type": "set_secret",
                                "secret": secret_data.secret_key
                            }
                        });
                        let _ = stdin_tx.send(req.to_string()).await;
                        let snapshot = {
                            let mut guard = status.write().await;
                            guard.claim_url = None;
                            guard.message =
                                "Playit.gg berhasil diklaim! Mengaktifkan tunnel TCP + UDP...".into();
                            guard.clone()
                        };
                        cb(snapshot);
                        return;
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
}

/// Update emitted by the lightweight Hybrid Bedrock CGNAT UDP Booster (`playitd` UDP-only sidecar).
#[derive(Debug, Clone)]
pub struct BedrockUdpBoosterUpdate {
    pub active: bool,
    pub public_udp_endpoint: Option<String>,
    pub claim_url: Option<String>,
    pub message: String,
}

/// Selects the best public Playit UDP endpoint forwarding to Geyser's local WebRTC UDP port
/// (`webrtc_port`, e.g. `19232`) from a Playit `running` lifecycle JSON payload.
pub fn extract_webrtc_udp_endpoint_from_lifecycle(
    lifecycle: &Value,
    local_java_port: u16,
    local_webrtc_port: u16,
) -> Option<String> {
    let data = lifecycle.get("data")?;
    let agent = serde_json::from_value::<PlayitAgentState>(data.clone()).ok()?;
    let enabled: Vec<&PlayitTunnelState> =
        agent.tunnels.iter().filter(|t| !t.is_disabled).collect();

    let webrtc_suffix = format!(":{local_webrtc_port}");
    let java_suffix = format!(":{local_java_port}");

    // 1. Exact destination match for Geyser webrtc-port (e.g. `127.0.0.1:19232`)
    for t in &enabled {
        let addr = t.display_address.trim();
        if t.destination.ends_with(&webrtc_suffix) && split_host_port(addr).is_some() {
            return Some(addr.to_string());
        }
    }

    // 2. Fallback: Playit UDP/Bedrock tunnel (`.at.ply.gg`) with valid host:port
    for t in &enabled {
        let addr = t.display_address.trim();
        if (addr.contains(".at.ply.gg") || addr.contains("bedrock"))
            && split_host_port(addr).is_some()
        {
            return Some(addr.to_string());
        }
    }

    // 3. Fallback: any non-Java tunnel with explicit `host:port`
    for t in &enabled {
        let addr = t.display_address.trim();
        if !t.destination.ends_with(&java_suffix)
            && !addr.contains(".joinmc.link")
            && split_host_port(addr).is_some()
        {
            return Some(addr.to_string());
        }
    }

    None
}

/// Launches `playitd` ONLY as a Bedrock WebRTC UDP CGNAT Booster sidecar alongside AetherNet Mandiri.
/// Java/TLauncher/Rust stays on ultra-fast 58ms zero-website AetherNet QUIC, while this daemon
/// exposes a public UDP endpoint forwarding to `127.0.0.1:<local_webrtc_port>` for Geyser `advertise-addresses`.
#[allow(clippy::too_many_arguments)]
pub async fn start_playit_bedrock_udp_booster<F>(
    server_id: String,
    http: HttpClient,
    playit_bin: &Path,
    secret_path: &Path,
    local_java_port: u16,
    local_webrtc_port: u16,
    on_update: F,
) -> DomainResult<Arc<PlayitHandle>>
where
    F: Fn(BedrockUdpBoosterUpdate) + Send + Sync + 'static,
{
    if let Some(parent) = secret_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }

    let mut cmd = Command::new(playit_bin);
    cmd.arg("--secret-path")
        .arg(secret_path)
        .arg("--ipc")
        .arg("stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    #[cfg(target_os = "windows")]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd.spawn().map_err(|e| {
        DomainError::Network(format!(
            "Failed to launch Bedrock UDP Booster daemon {}: {e}",
            playit_bin.display()
        ))
    })?;

    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| DomainError::Network("Failed to capture booster stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| DomainError::Network("Failed to capture booster stdout".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| DomainError::Network("Failed to capture booster stderr".into()))?;

    let dummy_status = TunnelStatus {
        server_id,
        mode: NetworkMode::AetherDirect,
        active: false,
        claim_url: None,
        java_endpoint: None,
        bedrock_host: None,
        bedrock_port: Some(local_webrtc_port),
        latency_ms: None,
        public_ip: None,
        upnp_mapped: false,
        message: "Menyiapkan Bedrock CGNAT UDP Booster...".into(),
        relay_region: None,
        nat_type: None,
        direct_java_endpoint: None,
        direct_ipv6_endpoint: None,
        bedrock_transport: Some("Bedrock CGNAT UDP Booster".into()),
        direct_bedrock_host: None,
        direct_bedrock_port: None,
        bedrock_nat_warning: None,
        bedrock_advertised_endpoints: Vec::new(),
        bedrock_webrtc_port: Some(local_webrtc_port),
        firewall_warning: None,
        lan_ip: None,
        bedrock_verified: false,
    };
    let status = Arc::new(RwLock::new(dummy_status));
    let (stdin_tx, mut stdin_rx) = mpsc::channel::<String>(32);
    let (kill_tx, mut kill_rx) = tokio::sync::oneshot::channel::<()>();
    let stopped = Arc::new(AtomicBool::new(false));
    let claim_started = Arc::new(AtomicBool::new(false));
    let cb = Arc::new(on_update);

    let _ = stdin_tx
        .send(r#"{"ipc_version":3,"request_id":1,"request":{"type":"subscribe"}}"#.to_string())
        .await;

    tokio::spawn(async move {
        let mut stdin = stdin;
        while let Some(msg) = stdin_rx.recv().await {
            if stdin.write_all(msg.as_bytes()).await.is_err()
                || stdin.write_all(b"\n").await.is_err()
                || stdin.flush().await.is_err()
            {
                break;
            }
        }
    });

    {
        let st = Arc::clone(&status);
        let cb_c = Arc::clone(&cb);
        let tx_c = stdin_tx.clone();
        let claim_flag = Arc::clone(&claim_started);
        let stopped_c = Arc::clone(&stopped);
        let http_c = http.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let Some(lifecycle) = extract_playit_lifecycle(&line) else {
                    continue;
                };
                let state = lifecycle
                    .get("state")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                match state {
                    "waiting_for_secret" | "has_invalid_secret" => {
                        if !claim_flag.swap(true, Ordering::SeqCst) {
                            let st_inner = Arc::clone(&st);
                            let cb_inner = Arc::clone(&cb_c);
                            let tx_inner = tx_c.clone();
                            let stop_inner = Arc::clone(&stopped_c);
                            let http_inner = http_c.clone();
                            tokio::spawn(async move {
                                let cb_bridge = Arc::new(move |ts: TunnelStatus| {
                                    cb_inner(BedrockUdpBoosterUpdate {
                                        active: false,
                                        public_udp_endpoint: None,
                                        claim_url: ts.claim_url,
                                        message: format!(
                                            "Bedrock Booster: Buka Claim Link Playit (1x saja), lalu tambahkan 1 tunnel Custom UDP -> Local Port {local_webrtc_port}"
                                        ),
                                    });
                                });
                                run_playit_claim_flow(
                                    st_inner,
                                    cb_bridge,
                                    tx_inner,
                                    stop_inner,
                                    http_inner,
                                    local_java_port,
                                    local_webrtc_port,
                                )
                                .await;
                            });
                        }
                    }
                    "running" => {
                        if let Some(ep) = extract_webrtc_udp_endpoint_from_lifecycle(
                            &lifecycle,
                            local_java_port,
                            local_webrtc_port,
                        ) {
                            cb_c(BedrockUdpBoosterUpdate {
                                active: true,
                                public_udp_endpoint: Some(ep.clone()),
                                claim_url: None,
                                message: format!(
                                    "Bedrock CGNAT Booster Aktif ({ep} -> UDP :{local_webrtc_port})"
                                ),
                            });
                        } else {
                            let login_link = lifecycle
                                .pointer("/data/login_link")
                                .and_then(Value::as_str)
                                .map(str::to_string)
                                .or_else(|| Some("https://playit.gg/account/tunnels".into()));
                            cb_c(BedrockUdpBoosterUpdate {
                                active: false,
                                public_udp_endpoint: None,
                                claim_url: login_link,
                                message: format!(
                                    "Agen Playit terhubung! Buat 1 tunnel Custom UDP ke port lokal {local_webrtc_port} di Playit.gg agar Bedrock 4G/5G langsung tembus CGNAT."
                                ),
                            });
                        }
                    }
                    "error" | "disabled_over_limit" => {
                        let err_msg = lifecycle
                            .pointer("/data/message")
                            .and_then(Value::as_str)
                            .unwrap_or("Bedrock UDP Booster error");
                        cb_c(BedrockUdpBoosterUpdate {
                            active: false,
                            public_udp_endpoint: None,
                            claim_url: None,
                            message: format!("Bedrock Booster: {err_msg}"),
                        });
                    }
                    _ => {}
                }
            }
        });
    }

    tokio::spawn(async move {
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(_)) = reader.next_line().await {}
    });

    {
        let stopped_c = Arc::clone(&stopped);
        tokio::spawn(async move {
            tokio::select! {
                _ = child.wait() => {}
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
            stopped_c.store(true, Ordering::SeqCst);
        });
    }

    Ok(Arc::new(PlayitHandle {
        status,
        stdin_tx,
        kill_tx: Mutex::new(Some(kill_tx)),
        stopped,
    }))
}

