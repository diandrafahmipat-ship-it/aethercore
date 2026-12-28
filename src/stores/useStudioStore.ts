import { create } from 'zustand';
import { api, formatIpcError, isTauriRuntime } from '../services/api';
import { soundEngine } from '../services/soundEngine';
import type {
  BackupProgressEvent,
  ConsoleLogLine,
  DownloadProgressEvent,
  HostTelemetry,
  JavaRuntimeInfo,
  ServerMetrics,
  ServerStatus,
  ServerSummary,
  TunnelStatus,
} from '../services/types';

export type WorkspaceTab =
  | 'overview'
  | 'network'
  | 'mods'
  | 'files'
  | 'worlds'
  | 'backups'
  | 'config';

export interface ToastNotice {
  id: string;
  tone: 'info' | 'success' | 'warning' | 'error';
  title: string;
  detail?: string;
}

interface StudioState {
  servers: ServerSummary[];
  selectedServerId: string | null;
  activeTab: WorkspaceTab;
  wizardOpen: boolean;
  tourOpen: boolean;
  loadingServers: boolean;

  hostTelemetry: HostTelemetry | null;
  javaRuntimes: JavaRuntimeInfo[];
  serverMetrics: Record<string, ServerMetrics>;
  consoleLogs: Record<string, ConsoleLogLine[]>;
  tunnelStatus: Record<string, TunnelStatus>;
  activeDownload: DownloadProgressEvent | null;
  backupProgress: Record<string, BackupProgressEvent>;
  toasts: ToastNotice[];

  // Actions
  setSelectedServerId: (id: string | null) => void;
  setActiveTab: (tab: WorkspaceTab) => void;
  setWizardOpen: (open: boolean) => void;
  setTourOpen: (open: boolean) => void;
  completeTour: () => void;

  refreshServers: () => Promise<void>;
  refreshSystemInfo: () => Promise<void>;
  loadServerConsole: (serverId: string) => Promise<void>;
  loadTunnelStatus: (serverId: string) => Promise<void>;

  // Live Event Reducers
  pushConsoleLog: (line: ConsoleLogLine) => void;
  pushConsoleLogBatch: (lines: ConsoleLogLine[]) => void;
  applyServerStatus: (serverId: string, status: ServerStatus) => void;
  setHostTelemetry: (telemetry: HostTelemetry) => void;
  applyServerMetrics: (metrics: ServerMetrics) => void;
  setDownloadProgress: (ev: DownloadProgressEvent) => void;
  clearDownloadProgress: () => void;
  setBackupProgress: (ev: BackupProgressEvent) => void;
  setTunnelStatus: (status: TunnelStatus) => void;
  applyPendingChangesCount: (serverId: string, count: number) => void;

  pushToast: (tone: ToastNotice['tone'], title: string, detail?: string) => void;
  dismissToast: (id: string) => void;
}

const MAX_UI_LOG_LINES = 2500;
const TOUR_STORAGE_KEY = 'aethercore_onboarding_done_v1';

function shouldOpenFirstRunTour(): boolean {
  try {
    return typeof window !== 'undefined' && window.localStorage.getItem(TOUR_STORAGE_KEY) !== 'true';
  } catch {
    return false;
  }
}

export const useStudioStore = create<StudioState>((set, get) => ({
  servers: [],
  selectedServerId: null,
  activeTab: 'overview',
  wizardOpen: false,
  tourOpen: shouldOpenFirstRunTour(),
  loadingServers: false,

  hostTelemetry: null,
  javaRuntimes: [],
  serverMetrics: {},
  consoleLogs: {},
  tunnelStatus: {},
  activeDownload: null,
  backupProgress: {},
  toasts: [],

  setSelectedServerId: (id) => {
    if (id !== get().selectedServerId) {
      soundEngine.playClick();
    }
    set({ selectedServerId: id });
    if (id && isTauriRuntime()) {
      void get().loadServerConsole(id);
      void get().loadTunnelStatus(id);
    }
  },

  setActiveTab: (tab) => {
    if (tab !== get().activeTab) {
      soundEngine.playTabSwitch();
    }
    set({ activeTab: tab });
  },
  setWizardOpen: (open) => {
    if (open) soundEngine.playClick();
    set({ wizardOpen: open });
  },
  setTourOpen: (open) => set({ tourOpen: open }),
  completeTour: () => {
    try {
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(TOUR_STORAGE_KEY, 'true');
      }
    } catch {
      // ignore storage errors
    }
    soundEngine.playSuccess();
    set({ tourOpen: false });
  },

  refreshServers: async () => {
    if (!isTauriRuntime()) return;
    set({ loadingServers: true });
    try {
      const list = await api.listServers();
      const current = get().selectedServerId;
      const nextSelected =
        current && list.some((s) => s.instance.id === current)
          ? current
          : list[0]?.instance.id ?? null;
      set({ servers: list, selectedServerId: nextSelected, loadingServers: false });
      if (nextSelected) {
        void get().loadServerConsole(nextSelected);
        void get().loadTunnelStatus(nextSelected);
      }
    } catch (err) {
      set({ loadingServers: false });
      get().pushToast('error', 'Failed loading servers', formatIpcError(err));
    }
  },

  refreshSystemInfo: async () => {
    if (!isTauriRuntime()) return;
    try {
      const [telemetry, runtimes] = await Promise.all([
        api.getHostTelemetry(),
        api.detectJavaRuntimes(),
      ]);
      set({ hostTelemetry: telemetry, javaRuntimes: runtimes });
    } catch {
      // Non-blocking startup poll
    }
  },

  loadServerConsole: async (serverId) => {
    if (!isTauriRuntime()) return;
    try {
      const lines = await api.getConsoleLogs(serverId, 1500);
      set((state) => ({
        consoleLogs: { ...state.consoleLogs, [serverId]: lines },
      }));
    } catch {
      // ignore transient error
    }
  },

  loadTunnelStatus: async (serverId) => {
    if (!isTauriRuntime()) return;
    try {
      const status = await api.getTunnelStatus(serverId);
      set((state) => ({
        tunnelStatus: { ...state.tunnelStatus, [serverId]: status },
      }));
    } catch {
      // ignore
    }
  },

  pushConsoleLog: (line) =>
    set((state) => {
      const existing = state.consoleLogs[line.serverId] ?? [];
      const next =
        existing.length >= MAX_UI_LOG_LINES
          ? [...existing.slice(existing.length - MAX_UI_LOG_LINES + 1), line]
          : [...existing, line];
      return {
        consoleLogs: { ...state.consoleLogs, [line.serverId]: next },
      };
    }),

  pushConsoleLogBatch: (lines) => {
    if (lines.length === 0) return;
    set((state) => {
      const grouped = new Map<string, ConsoleLogLine[]>();
      for (const line of lines) {
        const arr = grouped.get(line.serverId);
        if (arr) {
          arr.push(line);
        } else {
          grouped.set(line.serverId, [line]);
        }
      }
      const nextMap = { ...state.consoleLogs };
      for (const [serverId, incoming] of grouped.entries()) {
        const existing = nextMap[serverId] ?? [];
        const merged =
          existing.length + incoming.length > MAX_UI_LOG_LINES
            ? [...existing, ...incoming].slice(-MAX_UI_LOG_LINES)
            : [...existing, ...incoming];
        nextMap[serverId] = merged;
      }
      return { consoleLogs: nextMap };
    });
  },

  applyServerStatus: (serverId, status) => {
    const prev = get().servers.find((s) => s.instance.id === serverId)?.status;
    if (status === 'online' && prev !== 'online') {
      soundEngine.playSuccess();
    } else if (status === 'crashed' && prev !== 'crashed') {
      soundEngine.playError();
    }
    set((state) => ({
      servers: state.servers.map((s) =>
        s.instance.id === serverId ? { ...s, status } : s,
      ),
    }));
  },

  setHostTelemetry: (telemetry) => set({ hostTelemetry: telemetry }),

  applyServerMetrics: (metrics) =>
    set((state) => ({
      serverMetrics: { ...state.serverMetrics, [metrics.serverId]: metrics },
      servers: state.servers.map((s) =>
        s.instance.id === metrics.serverId
          ? {
              ...s,
              tps: metrics.tps,
              mspt: metrics.mspt,
              onlinePlayers: metrics.onlinePlayers.length,
            }
          : s,
      ),
    })),

  setDownloadProgress: (ev) =>
    set({ activeDownload: ev.done ? null : ev }),

  clearDownloadProgress: () => set({ activeDownload: null }),

  setBackupProgress: (ev) =>
    set((state) => ({
      backupProgress: { ...state.backupProgress, [ev.serverId]: ev },
    })),

  setTunnelStatus: (status) =>
    set((state) => ({
      tunnelStatus: { ...state.tunnelStatus, [status.serverId]: status },
      servers: state.servers.map((s) =>
        s.instance.id === status.serverId
          ? { ...s, tunnelConnected: status.active }
          : s,
      ),
    })),

  applyPendingChangesCount: (serverId, count) =>
    set((state) => ({
      servers: state.servers.map((s) =>
        s.instance.id === serverId ? { ...s, pendingChangesCount: count } : s,
      ),
    })),

  pushToast: (tone, title, detail) => {
    if (tone === 'error') {
      soundEngine.playError();
    } else if (tone === 'success') {
      soundEngine.playSuccess();
    }
    const id = `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`;
    set((state) => ({
      toasts: [...state.toasts.slice(-4), { id, tone, title, detail }],
    }));
    window.setTimeout(() => {
      get().dismissToast(id);
    }, 5500);
  },

  dismissToast: (id) =>
    set((state) => ({
      toasts: state.toasts.filter((t) => t.id !== id),
    })),
}));
