import { invoke } from '@tauri-apps/api/core';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import type {
  AddonMutationResult,
  AddonSource,
  BackupRecord,
  CloudBackupItem,
  ConsoleLogLine,
  CreateServerRequest,
  CreateWorldRequest,
  DimensionKind,
  GoogleDriveConfig,
  HostTelemetry,
  InstalledAddon,
  IpcErrorPayload,
  JavaRuntimeInfo,
  PortCheckReport,
  RamRecommendation,
  RemoteAddon,
  ServerEngine,
  ServerInstance,
  ServerMetrics,
  ServerSummary,
  StagedOperation,
  SuggestedPorts,
  TunnelStatus,
  WorldInfo,
} from './types';

export function formatIpcError(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object' && 'message' in err) {
    const payload = err as Partial<IpcErrorPayload>;
    if (typeof payload.message === 'string') {
      return payload.message;
    }
  }
  return 'Unexpected desktop backend error';
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  return invoke<T>(cmd, args);
}

export const api = {
  // System & Java
  getHostTelemetry: () => call<HostTelemetry>('get_host_telemetry'),
  getRamRecommendation: () => call<RamRecommendation>('get_ram_recommendation'),
  detectJavaRuntimes: () => call<JavaRuntimeInfo[]>('detect_java_runtimes_cmd'),
  provisionJavaRuntime: (majorVersion: number) =>
    call<JavaRuntimeInfo>('provision_java_runtime', { majorVersion }),

  // Engine catalog & Server CRUD
  fetchEngineVersions: (engine: ServerEngine) =>
    call<string[]>('fetch_engine_versions_cmd', { engine }),
  listServers: () => call<ServerSummary[]>('list_servers'),
  createServer: (request: CreateServerRequest) =>
    call<ServerInstance>('create_server', { request }),
  duplicateServer: (serverId: string, newName: string) =>
    call<ServerInstance>('duplicate_server', { serverId, newName }),
  deleteServer: (serverId: string, deleteFiles: boolean) =>
    call<void>('delete_server', { serverId, deleteFiles }),
  updateServerConfig: (server: ServerInstance) =>
    call<ServerInstance>('update_server_config', { server }),

  // Runtime lifecycle & Console
  startServer: (serverId: string) => call<void>('start_server', { serverId }),
  stopServer: (serverId: string) => call<void>('stop_server', { serverId }),
  restartServer: (serverId: string) => call<void>('restart_server', { serverId }),
  killServer: (serverId: string) => call<void>('kill_server', { serverId }),
  sendConsoleCommand: (serverId: string, command: string) =>
    call<void>('send_console_command', { serverId, command }),
  getConsoleLogs: (serverId: string, limit = 1500) =>
    call<ConsoleLogLine[]>('get_console_logs', { serverId, limit }),
  exportConsoleLogs: (serverId: string, destPath: string) =>
    call<number>('export_console_logs', { serverId, destPath }),
  getServerMetrics: (serverId: string) =>
    call<ServerMetrics | null>('get_server_metrics', { serverId }),
  playerAction: (
    serverId: string,
    action: string,
    player: string,
    extra?: string,
  ) => call<void>('player_action', { serverId, action, player, extra: extra ?? null }),

  // Networking & Tunnels
  getTunnelStatus: (serverId: string) =>
    call<TunnelStatus>('get_tunnel_status', { serverId }),
  startTunnel: (serverId: string) => call<TunnelStatus>('start_tunnel', { serverId }),
  stopTunnel: (serverId: string) => call<void>('stop_tunnel', { serverId }),
  checkServerPorts: (serverId: string) =>
    call<PortCheckReport>('check_server_ports', { serverId }),
  suggestFreePorts: (preferredJava?: number, preferredBedrock?: number) =>
    call<SuggestedPorts>('suggest_free_ports', {
      preferredJava: preferredJava ?? null,
      preferredBedrock: preferredBedrock ?? null,
    }),

  // Mods, Plugins, Staging & Curated Tools
  listInstalledAddons: (serverId: string) =>
    call<InstalledAddon[]>('list_installed_addons', { serverId }),
  listStagedOperations: (serverId: string) =>
    call<StagedOperation[]>('list_staged_operations', { serverId }),
  discardStagedOperation: (serverId: string, opId: string) =>
    call<void>('discard_staged_operation', { serverId, opId }),
  searchRemoteAddons: (serverId: string, query: string, source: AddonSource) =>
    call<RemoteAddon[]>('search_remote_addons', { serverId, query, source }),
  installRemoteAddon: (
    serverId: string,
    source: AddonSource,
    projectId: string,
    title: string,
  ) =>
    call<AddonMutationResult>('install_remote_addon', {
      serverId,
      source,
      projectId,
      title,
    }),
  uploadLocalAddon: (serverId: string, localPath: string) =>
    call<AddonMutationResult>('upload_local_addon', { serverId, localPath }),
  toggleAddon: (serverId: string, filename: string) =>
    call<AddonMutationResult>('toggle_addon', { serverId, filename }),
  removeAddon: (serverId: string, filename: string) =>
    call<AddonMutationResult>('remove_addon', { serverId, filename }),
  installCuratedTool: (serverId: string, tool: string) =>
    call<AddonMutationResult>('install_curated_tool', { serverId, tool }),
  startChunkyPregen: (serverId: string, world: string, radiusBlocks: number) =>
    call<void>('start_chunky_pregen', { serverId, world, radiusBlocks }),
  cancelChunkyPregen: (serverId: string) =>
    call<void>('cancel_chunky_pregen', { serverId }),

  // Worlds
  listWorlds: (serverId: string) => call<WorldInfo[]>('list_worlds', { serverId }),
  createWorld: (serverId: string, request: CreateWorldRequest) =>
    call<WorldInfo>('create_world', { serverId, request }),
  switchWorld: (serverId: string, worldName: string, backupBeforeSwitch: boolean) =>
    call<ServerInstance>('switch_world', {
      serverId,
      worldName,
      backupBeforeSwitch,
    }),
  importWorld: (serverId: string, sourcePath: string, targetName: string) =>
    call<string>('import_world', { serverId, sourcePath, targetName }),
  exportWorld: (serverId: string, worldName: string, destZip: string) =>
    call<number>('export_world', { serverId, worldName, destZip }),
  resetWorldDimension: (
    serverId: string,
    worldName: string,
    dimension: DimensionKind,
  ) => call<void>('reset_world_dimension', { serverId, worldName, dimension }),

  // Backups & Google Drive
  listBackups: (serverId: string) => call<BackupRecord[]>('list_backups', { serverId }),
  createBackup: (serverId: string, notes?: string) =>
    call<BackupRecord>('create_backup', { serverId, notes: notes ?? null }),
  restoreBackup: (serverId: string, backupId: string) =>
    call<void>('restore_backup', { serverId, backupId }),
  deleteBackup: (backupId: string) => call<void>('delete_backup', { backupId }),
  getGdriveConfig: () => call<GoogleDriveConfig>('get_gdrive_config'),
  saveGdriveConfig: (config: GoogleDriveConfig) =>
    call<GoogleDriveConfig>('save_gdrive_config', { config }),
  connectGdrive: (clientId: string) => call<string>('connect_gdrive', { clientId }),
  disconnectGdrive: () => call<GoogleDriveConfig>('disconnect_gdrive'),
  syncBackupToGdrive: (serverId: string, backupId: string) =>
    call<string>('sync_backup_to_gdrive', { serverId, backupId }),
  listGdriveBackups: (serverId: string) =>
    call<CloudBackupItem[]>('list_gdrive_backups', { serverId }),
  restoreFromGdrive: (serverId: string, fileId: string, filename: string) =>
    call<void>('restore_from_gdrive', { serverId, fileId, filename }),

  // Raw Config Files
  listConfigFiles: (serverId: string) =>
    call<string[]>('list_config_files', { serverId }),
  readConfigFile: (serverId: string, relativePath: string) =>
    call<string>('read_config_file', { serverId, relativePath }),
  writeConfigFile: (serverId: string, relativePath: string, content: string) =>
    call<void>('write_config_file', { serverId, relativePath, content }),

  // Native Desktop Dialogs & External URLs
  pickJarFiles: async (): Promise<string[]> => {
    const res = await openDialog({
      multiple: true,
      filters: [{ name: 'Minecraft Plugin/Mod (.jar)', extensions: ['jar'] }],
    });
    if (!res) return [];
    return Array.isArray(res) ? res : [res];
  },
  pickWorldSource: async (directory: boolean): Promise<string | null> => {
    const res = await openDialog({
      directory,
      multiple: false,
      filters: directory
        ? undefined
        : [{ name: 'World Archive (.zip, .tar.zst)', extensions: ['zip', 'zst'] }],
    });
    if (!res || Array.isArray(res)) return null;
    return res;
  },
  pickSavePath: async (defaultName: string, ext: string): Promise<string | null> => {
    return saveDialog({
      defaultPath: defaultName,
      filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
    });
  },
  openExternalUrl: async (url: string): Promise<void> => {
    if (isTauriRuntime()) {
      await openUrl(url);
    } else {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  },
};
