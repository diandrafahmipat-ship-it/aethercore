use serde::Serialize;

use crate::domain::backup::BackupProgressEvent;
use crate::domain::server::ServerStatus;
use crate::domain::telemetry::{ConsoleLogLine, HostTelemetry, ServerMetrics, TunnelStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum TaskStepState {
    Pending,
    Active,
    Done,
    Warning,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskStepStatus {
    pub title: String,
    pub state: TaskStepState,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgressEvent {
    pub task_id: String,
    pub server_id: Option<String>,
    pub stage: String,
    pub label: String,
    pub next_goal: String,
    pub current_step: u32,
    pub total_steps: u32,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: u64,
    pub progress_pct: f32,
    pub steps: Vec<TaskStepStatus>,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatusEvent {
    pub server_id: String,
    pub status: ServerStatus,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingChangesEvent {
    pub server_id: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThermalAlertEvent {
    pub temp_celsius: f32,
    pub threshold_celsius: f32,
    pub message: String,
}

/// Event sink port decoupling the application layer from Tauri's runtime emitter.
pub trait EventSink: Send + Sync + 'static {
    fn emit_console_log(&self, payload: ConsoleLogLine);
    fn emit_server_status(&self, payload: ServerStatusEvent);
    fn emit_host_telemetry(&self, payload: HostTelemetry);
    fn emit_server_metrics(&self, payload: ServerMetrics);
    fn emit_download_progress(&self, payload: DownloadProgressEvent);
    fn emit_backup_progress(&self, payload: BackupProgressEvent);
    fn emit_tunnel_status(&self, payload: TunnelStatus);
    fn emit_pending_changes(&self, payload: PendingChangesEvent);
    fn emit_thermal_alert(&self, payload: ThermalAlertEvent);
}

/// No-op event sink used in tests and headless contexts.
pub struct NoopEventSink;

impl EventSink for NoopEventSink {
    fn emit_console_log(&self, _payload: ConsoleLogLine) {}
    fn emit_server_status(&self, _payload: ServerStatusEvent) {}
    fn emit_host_telemetry(&self, _payload: HostTelemetry) {}
    fn emit_server_metrics(&self, _payload: ServerMetrics) {}
    fn emit_download_progress(&self, _payload: DownloadProgressEvent) {}
    fn emit_backup_progress(&self, _payload: BackupProgressEvent) {}
    fn emit_tunnel_status(&self, _payload: TunnelStatus) {}
    fn emit_pending_changes(&self, _payload: PendingChangesEvent) {}
    fn emit_thermal_alert(&self, _payload: ThermalAlertEvent) {}
}
