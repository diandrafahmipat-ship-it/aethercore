use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::Utc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, Mutex, Notify, RwLock};

use crate::domain::error::{DomainError, DomainResult};
use crate::domain::security::sanitize_console_command;
use crate::domain::server::ServerStatus;
use crate::domain::telemetry::{ChunkyProgress, ConsoleLogLine, LogLevel, PlayerInfo, ServerMetrics};
use crate::infrastructure::telemetry::log_parser::{
    detect_log_level, parse_log_signal, strip_ansi, ParsedLogSignal,
};

const MAX_IN_MEMORY_LOGS: usize = 5000;
const LOG_ROTATE_BYTES: u64 = 10 * 1024 * 1024; // 10 MiB

/// Runtime handle for an actively executing Minecraft server process.
pub struct RunningServerHandle {
    pub server_id: String,
    pub pid: u32,
    pub started_at: Instant,
    pub stdin_tx: mpsc::Sender<String>,
    pub kill_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    pub save_notify: Arc<Notify>,
    pub status: Arc<RwLock<ServerStatus>>,
    pub players: Arc<RwLock<HashMap<String, PlayerInfo>>>,
    pub tps: Arc<RwLock<Option<f64>>>,
    pub mspt: Arc<RwLock<Option<f64>>>,
    pub chunky: Arc<RwLock<Option<ChunkyProgress>>>,
    pub chunky_radius: Arc<AtomicU64>,
    pub manual_stop_requested: Arc<std::sync::atomic::AtomicBool>,
}

impl RunningServerHandle {
    pub async fn send_command(&self, cmd: &str) -> DomainResult<()> {
        let clean = sanitize_console_command(cmd)?;
        self.stdin_tx
            .send(clean)
            .await
            .map_err(|_| DomainError::Process("Server stdin channel is closed".into()))
    }

    pub async fn request_kill(&self) {
        self.manual_stop_requested
            .store(true, Ordering::SeqCst);
        if let Some(tx) = self.kill_tx.lock().await.take() {
            let _ = tx.send(());
        }
    }

    pub async fn snapshot_metrics(&self, process_cpu_pct: f32, process_ram_mb: u64) -> ServerMetrics {
        let online_players = self
            .players
            .read()
            .await
            .values()
            .cloned()
            .collect::<Vec<_>>();
        ServerMetrics {
            server_id: self.server_id.clone(),
            tps: *self.tps.read().await,
            mspt: *self.mspt.read().await,
            process_cpu_pct,
            process_ram_mb,
            online_players,
            chunky: self.chunky.read().await.clone(),
            uptime_secs: self.started_at.elapsed().as_secs(),
        }
    }
}

/// Callback hooks emitted by the JVM runner to application/presentation layers.
pub trait RunnerObserver: Send + Sync + 'static {
    fn on_log(&self, line: ConsoleLogLine);
    fn on_status_change(&self, server_id: &str, status: ServerStatus);
    fn on_nethernet_endpoint(&self, _server_id: &str, _host: String, _port: u16) {}
    fn on_nethernet_warning(&self, _server_id: &str, _region: String, _port: Option<u16>) {}
    fn on_nethernet_verified(&self, _server_id: &str, _protocol: String) {}
    fn on_process_exit(
        &self,
        server_id: &str,
        exit_code: Option<i32>,
        manual_stop: bool,
        fatal_reason: Option<String>,
    );
}

/// In-memory ring buffer storing recent logs per server for instant UI hydration.
pub struct ConsoleLogStore {
    buffers: RwLock<HashMap<String, VecDeque<ConsoleLogLine>>>,
    seq: AtomicU64,
}

impl Default for ConsoleLogStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsoleLogStore {
    pub fn new() -> Self {
        Self {
            buffers: RwLock::new(HashMap::new()),
            seq: AtomicU64::new(1),
        }
    }

    pub async fn push(&self, server_id: &str, level: LogLevel, raw: String) -> ConsoleLogLine {
        let clean = strip_ansi(&raw);
        let entry = ConsoleLogLine {
            id: self.seq.fetch_add(1, Ordering::Relaxed),
            server_id: server_id.to_string(),
            timestamp: Utc::now(),
            level,
            raw,
            clean,
        };
        let mut map = self.buffers.write().await;
        let q = map
            .entry(server_id.to_string())
            .or_insert_with(|| VecDeque::with_capacity(512));
        if q.len() >= MAX_IN_MEMORY_LOGS {
            q.pop_front();
        }
        q.push_back(entry.clone());
        entry
    }

    pub async fn get_recent(&self, server_id: &str, limit: usize) -> Vec<ConsoleLogLine> {
        let map = self.buffers.read().await;
        match map.get(server_id) {
            Some(q) => {
                let start = q.len().saturating_sub(limit);
                q.iter().skip(start).cloned().collect()
            }
            None => Vec::new(),
        }
    }
}

/// Spawns a Minecraft server JVM process and wires async stdout/stderr streaming,
/// log file rotation, stdin writer, and operational signal parsing.
#[allow(clippy::too_many_arguments)]
pub async fn spawn_jvm_server(
    server_id: String,
    server_dir: PathBuf,
    java_bin: String,
    jvm_args: Vec<String>,
    jar_filename: String,
    floodgate_prefix: String,
    log_store: Arc<ConsoleLogStore>,
    observer: Arc<dyn RunnerObserver>,
) -> DomainResult<Arc<RunningServerHandle>> {
    let mut cmd = Command::new(&java_bin);
    cmd.current_dir(&server_dir)
        .args(&jvm_args)
        .arg("-jar")
        .arg(&jar_filename)
        .arg("--nogui")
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
        DomainError::Process(format!(
            "Failed to start JVM `{java_bin}` in {}: {e}",
            server_dir.display()
        ))
    })?;

    let pid = child.id().unwrap_or(0);
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| DomainError::Process("Failed to capture server stdin".into()))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| DomainError::Process("Failed to capture server stdout".into()))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| DomainError::Process("Failed to capture server stderr".into()))?;

    let (stdin_tx, mut stdin_rx) = mpsc::channel::<String>(128);
    let (kill_tx, mut kill_rx) = tokio::sync::oneshot::channel::<()>();

    let handle = Arc::new(RunningServerHandle {
        server_id: server_id.clone(),
        pid,
        started_at: Instant::now(),
        stdin_tx,
        kill_tx: Mutex::new(Some(kill_tx)),
        save_notify: Arc::new(Notify::new()),
        status: Arc::new(RwLock::new(ServerStatus::Starting)),
        players: Arc::new(RwLock::new(HashMap::new())),
        tps: Arc::new(RwLock::new(None)),
        mspt: Arc::new(RwLock::new(None)),
        chunky: Arc::new(RwLock::new(None)),
        chunky_radius: Arc::new(AtomicU64::new(3000)),
        manual_stop_requested: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    });

    observer.on_status_change(&server_id, ServerStatus::Starting);

    // Stdin writer task
    tokio::spawn(async move {
        let mut stdin = stdin;
        while let Some(command) = stdin_rx.recv().await {
            if stdin.write_all(command.as_bytes()).await.is_err() {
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

    let fatal_reason: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let log_file_path = server_dir.join("logs").join("aethercore-console.log");

    // Dedicated persistent buffered log file writer (avoids mkdir+stat+open+close on every line
    // during chunk/entity warning bursts such as Forge-imported worlds).
    let (file_log_tx, mut file_log_rx) = mpsc::channel::<String>(2048);
    {
        let writer_path = log_file_path.clone();
        tokio::spawn(async move {
            if let Some(parent) = writer_path.parent() {
                let _ = tokio::fs::create_dir_all(parent).await;
            }
            let mut writer: Option<tokio::io::BufWriter<tokio::fs::File>> = None;
            let mut written_lines: u32 = 0;
            let mut flush_tick = tokio::time::interval(Duration::from_millis(200));
            flush_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            loop {
                tokio::select! {
                    maybe_line = file_log_rx.recv() => {
                        let Some(formatted_line) = maybe_line else {
                            if let Some(ref mut w) = writer {
                                let _ = w.flush().await;
                            }
                            break;
                        };
                        if writer.is_none() || written_lines % 256 == 0 {
                            if let Ok(meta) = tokio::fs::metadata(&writer_path).await {
                                if meta.len() >= LOG_ROTATE_BYTES {
                                    if let Some(mut old_w) = writer.take() {
                                        let _ = old_w.flush().await;
                                    }
                                    let ts = Utc::now().format("%Y%m%d-%H%M%S");
                                    let archive = writer_path
                                        .with_file_name(format!("aethercore-console-{ts}.log"));
                                    let _ = tokio::fs::rename(&writer_path, archive).await;
                                }
                            }
                            if writer.is_none() {
                                if let Ok(file) = tokio::fs::OpenOptions::new()
                                    .create(true)
                                    .append(true)
                                    .open(&writer_path)
                                    .await
                                {
                                    writer = Some(tokio::io::BufWriter::with_capacity(16 * 1024, file));
                                }
                            }
                        }
                        if let Some(ref mut w) = writer {
                            let _ = w.write_all(formatted_line.as_bytes()).await;
                            written_lines = written_lines.wrapping_add(1);
                        }
                    }
                    _ = flush_tick.tick() => {
                        if let Some(ref mut w) = writer {
                            let _ = w.flush().await;
                        }
                    }
                }
            }
        });
    }

    // Stdout reader
    {
        let handle_c = Arc::clone(&handle);
        let log_store_c = Arc::clone(&log_store);
        let observer_c = Arc::clone(&observer);
        let prefix_c = floodgate_prefix.clone();
        let fatal_c = Arc::clone(&fatal_reason);
        let log_tx_c = file_log_tx.clone();
        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                process_output_line(
                    &handle_c,
                    &log_store_c,
                    &observer_c,
                    &prefix_c,
                    &fatal_c,
                    &log_tx_c,
                    line,
                    false,
                )
                .await;
            }
        });
    }

    // Stderr reader
    {
        let handle_c = Arc::clone(&handle);
        let log_store_c = Arc::clone(&log_store);
        let observer_c = Arc::clone(&observer);
        let prefix_c = floodgate_prefix;
        let fatal_c = Arc::clone(&fatal_reason);
        let log_tx_c = file_log_tx;
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                process_output_line(
                    &handle_c,
                    &log_store_c,
                    &observer_c,
                    &prefix_c,
                    &fatal_c,
                    &log_tx_c,
                    line,
                    true,
                )
                .await;
            }
        });
    }

    // Wait / kill monitor task
    {
        let handle_c = Arc::clone(&handle);
        let observer_c = Arc::clone(&observer);
        let fatal_c = Arc::clone(&fatal_reason);
        tokio::spawn(async move {
            let exit_status = tokio::select! {
                res = child.wait() => res.ok(),
                _ = &mut kill_rx => {
                    let _ = child.kill().await;
                    child.wait().await.ok()
                }
            };
            let code = exit_status.and_then(|s| s.code());
            let manual = handle_c.manual_stop_requested.load(Ordering::SeqCst);
            let fatal = fatal_c.lock().await.clone();

            let next_status = if manual || (code == Some(0) && fatal.is_none()) {
                ServerStatus::Offline
            } else {
                ServerStatus::Crashed
            };
            *handle_c.status.write().await = next_status;
            handle_c.players.write().await.clear();
            observer_c.on_status_change(&handle_c.server_id, next_status);
            observer_c.on_process_exit(&handle_c.server_id, code, manual, fatal);
        });
    }

    Ok(handle)
}

#[allow(clippy::too_many_arguments)]
async fn process_output_line(
    handle: &Arc<RunningServerHandle>,
    log_store: &Arc<ConsoleLogStore>,
    observer: &Arc<dyn RunnerObserver>,
    floodgate_prefix: &str,
    fatal_reason: &Arc<Mutex<Option<String>>>,
    file_log_tx: &mpsc::Sender<String>,
    raw_line: String,
    is_stderr: bool,
) {
    let clean = strip_ansi(&raw_line);
    let level = if is_stderr {
        let detected = detect_log_level(&clean);
        if detected == LogLevel::Info {
            LogLevel::Warn
        } else {
            detected
        }
    } else {
        detect_log_level(&clean)
    };

    // Non-blocking enqueue to buffered disk writer (drops gracefully only if disk completely stalls)
    let _ = file_log_tx.try_send(format!("[{}] {}\n", Utc::now().to_rfc3339(), clean));
    let entry = log_store.push(&handle.server_id, level, raw_line).await;
    observer.on_log(entry);

    let radius = handle.chunky_radius.load(Ordering::Relaxed) as u32;
    if let Some(signal) = parse_log_signal(&clean, floodgate_prefix, radius) {
        match signal {
            ParsedLogSignal::ServerReady => {
                *handle.status.write().await = ServerStatus::Online;
                observer.on_status_change(&handle.server_id, ServerStatus::Online);
            }
            ParsedLogSignal::SaveCompleted => {
                handle.save_notify.notify_waiters();
            }
            ParsedLogSignal::PlayerJoined { username, platform } => {
                handle.players.write().await.insert(
                    username.clone(),
                    PlayerInfo {
                        username,
                        platform,
                        joined_at: Utc::now(),
                        is_op: false,
                    },
                );
            }
            ParsedLogSignal::PlayerLeft { username } => {
                handle.players.write().await.remove(&username);
            }
            ParsedLogSignal::TpsSample { tps_1m, mspt } => {
                *handle.tps.write().await = Some(tps_1m);
                if mspt.is_some() {
                    *handle.mspt.write().await = mspt;
                }
            }
            ParsedLogSignal::ChunkyUpdate(progress) => {
                *handle.chunky.write().await = Some(progress);
            }
            ParsedLogSignal::ChunkyDone { world } => {
                let mut guard = handle.chunky.write().await;
                *guard = Some(ChunkyProgress {
                    world,
                    radius,
                    progress_pct: 100.0,
                    chunks_processed: guard.as_ref().map(|c| c.chunks_processed).unwrap_or(0),
                    rate_cps: 0.0,
                    eta: "00:00:00".to_string(),
                    running: false,
                });
            }
            ParsedLogSignal::NetherNetEndpoint { host, port } => {
                observer.on_nethernet_endpoint(&handle.server_id, host, port);
            }
            ParsedLogSignal::NetherNetCheckWarning { region, port } => {
                observer.on_nethernet_warning(&handle.server_id, region, port);
            }
            ParsedLogSignal::NetherNetCheckVerified { protocol } => {
                observer.on_nethernet_verified(&handle.server_id, protocol);
            }
            ParsedLogSignal::FatalCrash(msg) => {
                *fatal_reason.lock().await = Some(msg);
            }
        }
    }
}

/// Waits for a server `save-all flush` acknowledgement with a bounded timeout.
pub async fn wait_for_save_flush(notify: &Notify, timeout: Duration) -> bool {
    tokio::time::timeout(timeout, notify.notified())
        .await
        .is_ok()
}
