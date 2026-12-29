export type ServerEngine =
  | 'paper'
  | 'purpur'
  | 'folia'
  | 'spigot'
  | 'craftbukkit'
  | 'fabric'
  | 'forge'
  | 'neoforge'
  | 'vanilla';

export type ServerStatus =
  | 'offline'
  | 'starting'
  | 'online'
  | 'stopping'
  | 'restarting'
  | 'crashed';

export type JvmPreset = 'low-latency-zgc' | 'balanced-aikars' | 'low-ram-laptop';

export type NetworkMode = 'aether-direct' | 'direct-upnp' | 'custom-relay' | 'playit-tunnel';

export type BackupFormat = 'tar-zst' | 'zip';

export type BackupTrigger =
  | 'manual'
  | 'scheduled'
  | 'pre-world-switch'
  | 'pre-restore-safety';

export type BackupStage =
  | 'preparing'
  | 'flushing-world'
  | 'archiving'
  | 'uploading-cloud'
  | 'pruning'
  | 'completed'
  | 'failed';

export type AddonSource =
  | 'modrinth'
  | 'hangar'
  | 'spiget'
  | 'geyser-api'
  | 'local-upload';

export type StagedAction = 'install' | 'remove' | 'enable' | 'disable' | 'update';

export type LogLevel = 'INFO' | 'WARN' | 'ERROR' | 'DEBUG' | 'SYSTEM';

export type ClientPlatform = 'bedrock' | 'java-or-custom';

export type DimensionKind = 'nether' | 'end';

export interface CrossPlayConfig {
  enabled: boolean;
  installGeyser: boolean;
  installFloodgate: boolean;
  installViaversion: boolean;
  installSkinsRestorer: boolean;
  installChunky: boolean;
  installDistantHorizons: boolean;
  installAuthme: boolean;
  bedrockPort: number;
  floodgatePrefix: string;
  geyserRemoteMode: string;
  rustClientCompat: boolean;
  onlineMode: boolean;
  allowCrackedBedrock: boolean;
  enforceSecureProfile: boolean;
  networkCompressionThreshold: number;
}

export interface PerformanceConfig {
  minRamMb: number;
  maxRamMb: number;
  jvmPreset: JvmPreset;
  viewDistance: number;
  simulationDistance: number;
  asyncChunkThreads: number | null;
  customJvmArgs: string[];
}

export type BedrockRelayMode = 'auto-p2p' | 'playit-udp-hybrid' | 'custom-udp';

export interface NetworkConfig {
  mode: NetworkMode;
  javaPort: number;
  bedrockPort: number;
  playitJavaAddress: string | null;
  playitBedrockAddress: string | null;
  playitBedrockPort: number | null;
  customRelayHost: string | null;
  customRelayJavaPort: number | null;
  customRelayBedrockPort: number | null;
  upnpEnabled: boolean;
  bedrockRelayMode?: BedrockRelayMode;
  bedrockRelayEndpoint?: string | null;
}

export interface RuntimeReliabilityConfig {
  watchdogEnabled: boolean;
  watchdogMaxRestarts: number;
  scheduledRestartEnabled: boolean;
  scheduledRestartTime: string;
  antiSleepEnabled: boolean;
  thermalWarnCelsius: number;
  autoBackupEnabled: boolean;
  autoBackupIntervalMins: number;
  backupRetentionCount: number;
  backupRetentionMaxGb: number;
  backupFormat: BackupFormat;
  backupCloudSync: boolean;
}

export interface ServerInstance {
  id: string;
  name: string;
  slug: string;
  engine: ServerEngine;
  minecraftVersion: string;
  engineBuild: string | null;
  serverDir: string;
  jarFilename: string;
  activeWorld: string;
  javaPath: string | null;
  motd: string;
  maxPlayers: number;
  difficulty: string;
  gamemode: string;
  whitelistEnabled: boolean;
  crossplay: CrossPlayConfig;
  performance: PerformanceConfig;
  network: NetworkConfig;
  reliability: RuntimeReliabilityConfig;
  createdAt: string;
  updatedAt: string;
}

export interface ServerSummary {
  instance: ServerInstance;
  status: ServerStatus;
  onlinePlayers: number;
  tps: number | null;
  mspt: number | null;
  pendingChangesCount: number;
  tunnelConnected: boolean;
}

export interface CreateServerRequest {
  name: string;
  engine: ServerEngine;
  minecraftVersion: string;
  motd: string | null;
  maxPlayers: number | null;
  javaPort: number;
  crossplay: CrossPlayConfig;
  performance: PerformanceConfig;
  networkMode: NetworkMode;
  acceptEula: boolean;
}

export interface InstalledAddon {
  filename: string;
  displayName: string;
  enabled: boolean;
  sizeBytes: number;
  source: AddonSource | null;
  projectId: string | null;
  versionId: string | null;
  versionNumber: string | null;
  isCoreCrossplay: boolean;
  pendingAction: StagedAction | null;
}

export interface RemoteAddon {
  source: AddonSource;
  projectId: string;
  slug: string;
  title: string;
  description: string;
  author: string;
  downloads: number;
  iconUrl: string | null;
  categories: string[];
  latestVersion: string | null;
  downloadUrl: string | null;
  filename: string | null;
  dependencies: string[];
}

export interface RemoteAddonVersion {
  versionId: string;
  versionNumber: string;
  name: string;
  releaseType: string;
  gameVersions: string[];
  loaders: string[];
  filename: string;
  downloadUrl: string;
  sizeBytes: number;
  datePublished: string;
  sha256: string | null;
}

export interface PermissionDescriptor {
  key: string;
  label: string;
  description: string;
  category: string;
  nodes: string[];
}

export interface ServerRole {
  id: string;
  serverId: string;
  name: string;
  slug: string;
  color: string;
  prefix: string;
  isOwner: boolean;
  isDefault: boolean;
  permissions: string[];
  updatedAt: string;
}

export interface UpsertRoleRequest {
  id: string | null;
  name: string;
  color: string;
  prefix: string;
  permissions: string[];
}

export interface PlayerRoleAssignment {
  serverId: string;
  username: string;
  roleId: string;
  roleName: string;
  roleSlug: string;
  roleColor: string;
  isOwner: boolean;
  updatedAt: string;
}

export interface RoleSyncReport {
  appliedLive: boolean;
  luckpermsInstalled: boolean;
  commandsDispatched: number;
  message: string;
}

export interface ServerRolesState {
  luckpermsInstalled: boolean;
  catalog: PermissionDescriptor[];
  roles: ServerRole[];
  assignments: PlayerRoleAssignment[];
}

export interface ServerFileEntry {
  name: string;
  relPath: string;
  isDir: boolean;
  sizeBytes: number;
  modifiedAt: string | null;
  editable: boolean;
  extension: string;
}

export interface FileUploadResult {
  uploadedCount: number;
  stagedCount: number;
  filenames: string[];
  message: string;
}

export interface StagedOperation {
  id: string;
  serverId: string;
  action: StagedAction;
  targetFilename: string;
  stagedFilePath: string | null;
  summary: string;
  createdAt: string;
}

export interface AddonMutationResult {
  staged: boolean;
  message: string;
}

export interface WorldInfo {
  name: string;
  isActive: boolean;
  overworldBytes: number;
  netherBytes: number;
  endBytes: number;
  totalBytes: number;
  hasNether: boolean;
  hasEnd: boolean;
  seed: string | null;
  lastModified: string | null;
}

export interface CreateWorldRequest {
  name: string;
  seed: string | null;
  levelType: string;
  difficulty: string;
  hardcore: boolean;
  activateImmediately: boolean;
}

export interface BackupRecord {
  id: string;
  serverId: string;
  filename: string;
  filePath: string;
  format: BackupFormat;
  trigger: BackupTrigger;
  sizeBytes: number;
  sha256: string;
  worldName: string;
  createdAt: string;
  gdriveFileId: string | null;
  gdriveSyncedAt: string | null;
  notes: string | null;
}

export interface GoogleDriveConfig {
  connected: boolean;
  clientId: string;
  accountEmail: string | null;
  rootFolderId: string | null;
  rootFolderName: string;
  autoPruneRemote: boolean;
  maxRemoteBackups: number;
}

export interface CloudBackupItem {
  fileId: string;
  name: string;
  sizeBytes: number;
  createdTime: string;
  serverName: string;
}

export interface BackupProgressEvent {
  serverId: string;
  stage: BackupStage;
  progressPct: number;
  message: string;
}

export interface ConsoleLogLine {
  id: number;
  serverId: string;
  timestamp: string;
  level: LogLevel;
  raw: string;
  clean: string;
}

export interface PlayerInfo {
  username: string;
  platform: ClientPlatform;
  joinedAt: string;
  isOp: boolean;
}

export interface ChunkyProgress {
  world: string;
  radius: number;
  progressPct: number;
  chunksProcessed: number;
  rateCps: number;
  eta: string;
  running: boolean;
}

export interface HostTelemetry {
  cpuUsagePct: number;
  cpuCores: number;
  ramUsedMb: number;
  ramTotalMb: number;
  diskFreeGb: number;
  diskTotalGb: number;
  cpuTempCelsius: number | null;
  thermalWarning: boolean;
  antiSleepActive: boolean;
  timestamp: string;
}

export interface ServerMetrics {
  serverId: string;
  tps: number | null;
  mspt: number | null;
  processCpuPct: number;
  processRamMb: number;
  onlinePlayers: PlayerInfo[];
  chunky: ChunkyProgress | null;
  uptimeSecs: number;
}

export interface TunnelStatus {
  serverId: string;
  mode: NetworkMode;
  active: boolean;
  claimUrl: string | null;
  javaEndpoint: string | null;
  bedrockHost: string | null;
  bedrockPort: number | null;
  latencyMs: number | null;
  publicIp: string | null;
  upnpMapped: boolean;
  message: string;
  relayRegion?: string | null;
  natType?: string | null;
  directJavaEndpoint?: string | null;
  directIpv6Endpoint?: string | null;
  bedrockTransport?: string | null;
  directBedrockHost?: string | null;
  directBedrockPort?: number | null;
  bedrockNatWarning?: string | null;
  bedrockAdvertisedEndpoints?: string[];
  bedrockWebrtcPort?: number | null;
  firewallWarning?: string | null;
  lanIp?: string | null;
  bedrockVerified?: boolean;
}

export interface PortCheckReport {
  javaPort: number;
  javaTcpAvailable: boolean;
  bedrockPort: number;
  bedrockUdpAvailable: boolean;
  endpointLatencyMs: number | null;
  lanIp: string | null;
}

export interface SuggestedPorts {
  javaPort: number;
  bedrockPort: number;
  javaWasBusy: boolean;
  bedrockWasBusy: boolean;
  lanIp: string | null;
}

export interface JavaRuntimeInfo {
  path: string;
  versionRaw: string;
  majorVersion: number;
  managedByAethercore: boolean;
}

export interface RamRecommendation {
  recommendedMb: number;
  safeMaxMb: number;
}

export type TaskStepState = 'pending' | 'active' | 'done' | 'warning';

export interface TaskStepStatus {
  title: string;
  state: TaskStepState;
  detail: string | null;
}

export interface DownloadProgressEvent {
  taskId: string;
  serverId: string | null;
  stage: string;
  label: string;
  nextGoal: string;
  currentStep: number;
  totalSteps: number;
  downloadedBytes: number;
  totalBytes: number | null;
  speedBps: number;
  progressPct: number;
  steps: TaskStepStatus[];
  done: boolean;
}

export interface ServerStatusEvent {
  serverId: string;
  status: ServerStatus;
}

export interface PendingChangesEvent {
  serverId: string;
  count: number;
}

export interface ThermalAlertEvent {
  tempCelsius: number;
  thresholdCelsius: number;
  message: string;
}

export interface IpcErrorPayload {
  code: string;
  message: string;
}
