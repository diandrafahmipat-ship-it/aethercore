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
  FileUploadResult,
  GoogleDriveConfig,
  HostTelemetry,
  InstalledAddon,
  IpcErrorPayload,
  JavaRuntimeInfo,
  PortCheckReport,
  RamRecommendation,
  RemoteAddon,
  RemoteAddonVersion,
  RoleSyncReport,
  ServerEngine,
  ServerFileEntry,
  ServerInstance,
  ServerMetrics,
  ServerRole,
  ServerRolesState,
  ServerSummary,
  StagedOperation,
  SuggestedPorts,
  TunnelStatus,
  UpsertRoleRequest,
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

  // Roles & Permissions (Owner, Admin, Moderator, Survival & Custom)
  getServerRolesState: (serverId: string) =>
    call<ServerRolesState>('get_server_roles_state', { serverId }),
  upsertServerRole: (serverId: string, request: UpsertRoleRequest) =>
    call<ServerRole>('upsert_server_role', { serverId, request }),
  deleteServerRole: (serverId: string, roleId: string) =>
    call<void>('delete_server_role', { serverId, roleId }),
  assignPlayerRole: (serverId: string, username: string, roleId: string) =>
    call<RoleSyncReport>('assign_player_role', { serverId, username, roleId }),
  removePlayerRole: (serverId: string, username: string) =>
    call<RoleSyncReport>('remove_player_role', { serverId, username }),
  syncServerRoles: (serverId: string) =>
    call<RoleSyncReport>('sync_server_roles', { serverId }),
  installLuckperms: (serverId: string) =>
    call<AddonMutationResult>('install_luckperms', { serverId }),

  // Networking & Tunnels
  getTunnelStatus: (serverId: string) =>
    call<TunnelStatus>('get_tunnel_status', { serverId }),
  startTunnel: (serverId: string) => call<TunnelStatus>('start_tunnel', { serverId }),
  stopTunnel: (serverId: string) => call<void>('stop_tunnel', { serverId }),
  probeServerNat: (serverId: string) =>
    call<TunnelStatus>('probe_server_nat', { serverId }),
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
  searchRemoteAddons: (
    serverId: string,
    query: string,
    source: AddonSource,
    options?: {
      exactVersionOnly?: boolean;
      category?: string | null;
      offset?: number;
      limit?: number;
    },
  ) =>
    call<RemoteAddon[]>('search_remote_addons', {
      serverId,
      query,
      source,
      exactVersionOnly: options?.exactVersionOnly ?? false,
      category: options?.category ?? null,
      offset: options?.offset ?? 0,
      limit: options?.limit ?? 20,
    }),
  listRemoteAddonVersions: (
    serverId: string,
    source: AddonSource,
    projectId: string,
    title: string,
    exactVersionOnly = false,
  ) =>
    call<RemoteAddonVersion[]>('list_remote_addon_versions', {
      serverId,
      source,
      projectId,
      title,
      exactVersionOnly,
    }),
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
  installRemoteAddonVersion: (params: {
    serverId: string;
    source: AddonSource;
    projectId: string;
    versionId: string;
    title: string;
    downloadUrl: string;
    filename: string;
    sha256?: string | null;
  }) =>
    call<AddonMutationResult>('install_remote_addon_version', {
      ...params,
      sha256: params.sha256 ?? null,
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

  // Aternos-Style Full Server File Manager
  listServerFiles: (serverId: string, relDir = '') =>
    call<ServerFileEntry[]>('list_server_files', { serverId, relDir }),
  createServerDirectory: (serverId: string, relPath: string) =>
    call<void>('create_server_directory', { serverId, relPath }),
  readServerTextFile: (serverId: string, relPath: string) =>
    call<string>('read_server_text_file', { serverId, relPath }),
  writeServerTextFile: (serverId: string, relPath: string, content: string) =>
    call<void>('write_server_text_file', { serverId, relPath, content }),
  renameServerEntry: (serverId: string, oldRelPath: string, newName: string) =>
    call<string>('rename_server_entry', { serverId, oldRelPath, newName }),
  deleteServerEntry: (serverId: string, relPath: string) =>
    call<void>('delete_server_entry', { serverId, relPath }),
  uploadFilesToServerDir: (serverId: string, relDir: string, sourcePaths: string[]) =>
    call<FileUploadResult>('upload_files_to_server_dir', {
      serverId,
      relDir,
      sourcePaths,
    }),
  openServerFolderInOs: (serverId: string, relDir = '') =>
    call<void>('open_server_folder_in_os', { serverId, relDir }),

  // Native Desktop Dialogs & External URLs
  pickJarFiles: async (): Promise<string[]> => {
    const res = await openDialog({
      multiple: true,
      filters: [{ name: 'Minecraft Plugin/Mod (.jar)', extensions: ['jar'] }],
    });
    if (!res) return [];
    return Array.isArray(res) ? res : [res];
  },
  pickAnyFiles: async (): Promise<string[]> => {
    const res = await openDialog({ multiple: true });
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
