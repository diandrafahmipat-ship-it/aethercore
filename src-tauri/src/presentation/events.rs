use tauri::{AppHandle, Emitter};

use crate::application::events::{
    DownloadProgressEvent, EventSink, PendingChangesEvent, ServerStatusEvent, ThermalAlertEvent,
};
use crate::domain::backup::BackupProgressEvent;
use crate::domain::telemetry::{ConsoleLogLine, HostTelemetry, ServerMetrics, TunnelStatus};

pub const EVENT_CONSOLE_LOG: &str = "aethercore://console-log";
pub const EVENT_SERVER_STATUS: &str = "aethercore://server-status";
pub const EVENT_HOST_TELEMETRY: &str = "aethercore://host-telemetry";
pub const EVENT_SERVER_METRICS: &str = "aethercore://server-metrics";
pub const EVENT_DOWNLOAD_PROGRESS: &str = "aethercore://download-progress";
pub const EVENT_BACKUP_PROGRESS: &str = "aethercore://backup-progress";
pub const EVENT_TUNNEL_STATUS: &str = "aethercore://tunnel-status";
pub const EVENT_PENDING_CHANGES: &str = "aethercore://pending-changes";
pub const EVENT_THERMAL_ALERT: &str = "aethercore://thermal-alert";

/// Tauri v2 event emitter adapter implementing `EventSink`.
pub struct TauriEventSink {
    app: AppHandle,
}

impl TauriEventSink {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }
}

impl EventSink for TauriEventSink {
    fn emit_console_log(&self, payload: ConsoleLogLine) {
        let _ = self.app.emit(EVENT_CONSOLE_LOG, payload);
    }

    fn emit_server_status(&self, payload: ServerStatusEvent) {
        let _ = self.app.emit(EVENT_SERVER_STATUS, payload);
    }

    fn emit_host_telemetry(&self, payload: HostTelemetry) {
        let _ = self.app.emit(EVENT_HOST_TELEMETRY, payload);
    }

    fn emit_server_metrics(&self, payload: ServerMetrics) {
        let _ = self.app.emit(EVENT_SERVER_METRICS, payload);
    }

    fn emit_download_progress(&self, payload: DownloadProgressEvent) {
        let _ = self.app.emit(EVENT_DOWNLOAD_PROGRESS, payload);
    }

    fn emit_backup_progress(&self, payload: BackupProgressEvent) {
        let _ = self.app.emit(EVENT_BACKUP_PROGRESS, payload);
    }

    fn emit_tunnel_status(&self, payload: TunnelStatus) {
        let _ = self.app.emit(EVENT_TUNNEL_STATUS, payload);
    }

    fn emit_pending_changes(&self, payload: PendingChangesEvent) {
        let _ = self.app.emit(EVENT_PENDING_CHANGES, payload);
    }

    fn emit_thermal_alert(&self, payload: ThermalAlertEvent) {
        let _ = self.app.emit(EVENT_THERMAL_ALERT, payload);
    }
}
