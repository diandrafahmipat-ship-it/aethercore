import { useEffect } from 'react';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isTauriRuntime } from '../services/api';
import type {
  BackupProgressEvent,
  ConsoleLogLine,
  DownloadProgressEvent,
  HostTelemetry,
  PendingChangesEvent,
  ServerMetrics,
  ServerStatusEvent,
  ThermalAlertEvent,
  TunnelStatus,
} from '../services/types';
import { useStudioStore } from '../stores/useStudioStore';

export function useTauriEvents(): void {
  useEffect(() => {
    if (!isTauriRuntime()) return;

    let cancelled = false;
    const unlisteners: UnlistenFn[] = [];
    let pendingLogs: ConsoleLogLine[] = [];
    let flushTimer: number | null = null;

    const flushPendingLogs = () => {
      flushTimer = null;
      if (pendingLogs.length === 0) return;
      const batch = pendingLogs;
      pendingLogs = [];
      useStudioStore.getState().pushConsoleLogBatch(batch);
    };

    const enqueueConsoleLog = (line: ConsoleLogLine) => {
      pendingLogs.push(line);
      if (pendingLogs.length >= 120) {
        if (flushTimer !== null) {
          window.clearTimeout(flushTimer);
        }
        flushPendingLogs();
        return;
      }
      if (flushTimer === null) {
        flushTimer = window.setTimeout(flushPendingLogs, 60);
      }
    };

    const setup = async () => {
      const store = useStudioStore.getState();

      const subs = await Promise.all([
        listen<ConsoleLogLine>('aethercore://console-log', (e) => {
          enqueueConsoleLog(e.payload);
        }),
        listen<ServerStatusEvent>('aethercore://server-status', (e) => {
          store.applyServerStatus(e.payload.serverId, e.payload.status);
        }),
        listen<HostTelemetry>('aethercore://host-telemetry', (e) => {
          store.setHostTelemetry(e.payload);
        }),
        listen<ServerMetrics>('aethercore://server-metrics', (e) => {
          store.applyServerMetrics(e.payload);
        }),
        listen<DownloadProgressEvent>('aethercore://download-progress', (e) => {
          store.setDownloadProgress(e.payload);
        }),
        listen<BackupProgressEvent>('aethercore://backup-progress', (e) => {
          store.setBackupProgress(e.payload);
        }),
        listen<TunnelStatus>('aethercore://tunnel-status', (e) => {
          store.setTunnelStatus(e.payload);
        }),
        listen<PendingChangesEvent>('aethercore://pending-changes', (e) => {
          store.applyPendingChangesCount(e.payload.serverId, e.payload.count);
        }),
        listen<ThermalAlertEvent>('aethercore://thermal-alert', (e) => {
          store.pushToast(
            'warning',
            `Thermal Guard (${e.payload.tempCelsius.toFixed(1)}°C)`,
            e.payload.message,
          );
        }),
      ]);

      if (cancelled) {
        subs.forEach((u) => u());
      } else {
        unlisteners.push(...subs);
      }
    };

    void setup();

    return () => {
      cancelled = true;
      if (flushTimer !== null) {
        window.clearTimeout(flushTimer);
        flushTimer = null;
      }
      pendingLogs = [];
      unlisteners.forEach((u) => u());
    };
  }, []);
}
