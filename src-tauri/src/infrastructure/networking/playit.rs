use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, OnceLock};

use regex::Regex;
use serde::Deserialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{Mutex, RwLock};

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::server::NetworkMode;
use crate::domain::telemetry::TunnelStatus;
use crate::infrastructure::providers::http::HttpClient;

#[derive(Deserialize)]
struct GitHubRelease {
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

fn claim_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"https://playit\.gg/claim/[A-Za-z0-9\-_]+").ok())
        .as_ref()
}

fn java_addr_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([a-z0-9\-]+\.gl\.joinmc\.link(?::[0-9]+)?)").ok())
        .as_ref()
}

fn bedrock_addr_regex() -> Option<&'static Regex> {
    static RE: OnceLock<Option<Regex>> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"([a-z0-9\-]+\.gl\.at\.ply\.gg):([0-9]+)").ok())
        .as_ref()
}

pub fn playit_binary_path(bin_dir: &Path) -> PathBuf {
    if cfg!(target_os = "windows") {
        bin_dir.join("playit.exe")
    } else {
        bin_dir.join("playit")
    }
}

/// Downloads the official Playit.gg agent binary for the current OS and CPU architecture.
pub async fn ensure_playit_binary<F>(
    http: &HttpClient,
    bin_dir: &Path,
    on_progress: F,
) -> DomainResult<PathBuf>
where
    F: FnMut(u64, Option<u64>),
{
    let dest = playit_binary_path(bin_dir);
    if dest.exists() {
        return Ok(dest);
    }

    let release: GitHubRelease = http
        .get_json("https://api.github.com/repos/playit-cloud/playit-agent/releases/latest")
        .await?;

    let target_name = select_playit_asset_name()?;
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == target_name)
        .ok_or_else(|| {
            DomainError::NotFound(format!(
                "Could not locate Playit.gg release asset `{target_name}`"
            ))
        })?;

    http.download_file(&asset.browser_download_url, &dest, None, on_progress)
        .await?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&dest)?.permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&dest, perms)?;
    }

    Ok(dest)
}

fn select_playit_asset_name() -> DomainResult<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Ok("playit-linux-amd64")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Ok("playit-linux-aarch64")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Ok("playit-windows-x86_64-signed.exe")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Ok("playit-darwin-aarch64")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Ok("playit-darwin-amd64")
    } else {
        Err(DomainError::Network(
            "Unsupported OS/arch for automatic Playit.gg download".into(),
        ))
    }
}

/// Active Playit.gg tunnel process tied to a server lifecycle.
pub struct PlayitHandle {
    pub status: Arc<RwLock<TunnelStatus>>,
    kill_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl PlayitHandle {
    pub async fn stop(&self) {
        if let Some(tx) = self.kill_tx.lock().await.take() {
            let _ = tx.send(());
        }
        let mut st = self.status.write().await;
        st.active = false;
        st.message = "Playit.gg tunnel stopped".to_string();
    }
}

/// Spawns Playit.gg agent using a server-scoped secret file, capturing claim links and tunnel endpoints.
pub async fn start_playit_agent<F>(
    server_id: String,
    playit_bin: &Path,
    secret_path: &Path,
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
    cmd.arg("--secret_path")
        .arg(secret_path)
        .arg("--stdout")
        .stdin(Stdio::null())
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
            "Failed to launch Playit.gg binary {}: {e}",
            playit_bin.display()
        ))
    })?;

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
        active: true,
        claim_url: None,
        java_endpoint: initial_java_addr,
        bedrock_host: initial_bedrock_host,
        bedrock_port: initial_bedrock_port,
        latency_ms: None,
        public_ip: None,
        upnp_mapped: false,
        message: "Playit.gg tunnel connecting...".to_string(),
    };

    let status = Arc::new(RwLock::new(initial_status.clone()));
    let (kill_tx, mut kill_rx) = tokio::sync::oneshot::channel::<()>();
    let cb = Arc::new(on_update);
    cb(initial_status);

    // Parse stdout lines
    {
        let st = Arc::clone(&status);
        let cb_c = Arc::clone(&cb);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if update_status_from_playit_line(&st, &line).await {
                    let snapshot = st.read().await.clone();
                    cb_c(snapshot);
                }
            }
        });
    }

    // Parse stderr lines
    {
        let st = Arc::clone(&status);
        let cb_c = Arc::clone(&cb);
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                if update_status_from_playit_line(&st, &line).await {
                    let snapshot = st.read().await.clone();
                    cb_c(snapshot);
                }
            }
        });
    }

    // Wait / shutdown monitor
    {
        let st = Arc::clone(&status);
        let cb_c = Arc::clone(&cb);
        tokio::spawn(async move {
            tokio::select! {
                _ = child.wait() => {}
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                }
            }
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
        kill_tx: Mutex::new(Some(kill_tx)),
    }))
}

async fn update_status_from_playit_line(status: &RwLock<TunnelStatus>, line: &str) -> bool {
    let mut changed = false;
    let mut guard = status.write().await;

    if let Some(re) = claim_regex() {
        if let Some(m) = re.find(line) {
            let url = m.as_str().to_string();
            if guard.claim_url.as_deref() != Some(&url) {
                guard.claim_url = Some(url);
                guard.message = "Open claim URL to link Playit.gg agent (TCP + UDP)".to_string();
                changed = true;
            }
        }
    }

    if let Some(re) = java_addr_regex() {
        if let Some(caps) = re.captures(line) {
            if let Some(addr) = caps.get(1).map(|m| m.as_str().to_string()) {
                guard.java_endpoint = Some(addr);
                guard.claim_url = None;
                guard.message = "Playit.gg tunnel online (TCP/UDP active)".to_string();
                changed = true;
            }
        }
    }

    if let Some(re) = bedrock_addr_regex() {
        if let Some(caps) = re.captures(line) {
            if let (Some(host), Some(port)) = (
                caps.get(1).map(|m| m.as_str().to_string()),
                caps.get(2).and_then(|m| m.as_str().parse::<u16>().ok()),
            ) {
                guard.bedrock_host = Some(host);
                guard.bedrock_port = Some(port);
                guard.claim_url = None;
                guard.message = "Playit.gg tunnel online (TCP/UDP active)".to_string();
                changed = true;
            }
        }
    }

    if line.contains("tunnel running") || line.contains("connected to playit") {
        guard.active = true;
        guard.message = "Playit.gg tunnel online".to_string();
        changed = true;
    }

    changed
}
