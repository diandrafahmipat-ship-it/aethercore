# Package: `src-tauri/src/domain`

## 1. Purpose
Defines AetherCore's pure domain entities, value objects, error taxonomy, security validation functions, and hexagonal trait ports with zero dependency on Tauri, HTTP, or SQLite.

## 2. Public Interface / Exports
- `error::{DomainError, DomainResult, IpcError}` — Typed error taxonomy and camelCase IPC error representation.
- `server::{ServerEngine, ServerStatus, JvmPreset, NetworkMode, CrossPlayConfig, PerformanceConfig, NetworkConfig, RuntimeReliabilityConfig, ServerInstance, ServerSummary, CreateServerRequest}` — Core server aggregates.
- `mods::{AddonSource, InstalledAddon, RemoteAddon, StagedAction, StagedOperation}` — Addon & hot-staging domain models.
- `worlds::{WorldInfo, CreateWorldRequest, DimensionKind}` — World and dimension representations.
- `backup::{BackupFormat, BackupTrigger, BackupRecord, GoogleDriveConfig, CloudBackupItem, BackupStage, BackupProgressEvent}` — Backup and cloud sync models.
- `telemetry::{LogLevel, ConsoleLogLine, ClientPlatform, PlayerInfo, HostTelemetry, ServerMetrics, ChunkyProgress, TunnelStatus, JavaRuntimeInfo}` — Telemetry & console contracts.
- `security::{sanitize_slug, sanitize_relative_path, ensure_contained_path, sanitize_filename, validate_port, sanitize_console_command, validate_jvm_arg}` — Input & path traversal guards.
- `ports::{ServerRepository, BackupRepository, StagingRepository, SecretStore}` — Persistence & secret trait ports.

## 3. Dependencies & Data Flow
- Depends solely on `std`, `serde`, `chrono`, and `thiserror`.
- Imported by `application`, `infrastructure`, and `presentation`. All serde models use `#[serde(rename_all = "camelCase")]` matching `src/services/types.ts`.

## 4. Key Invariants & Edge Cases
- `sanitize_relative_path` and `ensure_contained_path` MUST reject `..`, root prefixes, Windows drive colons, NUL bytes, and symlink escapes.
- `sanitize_console_command` blocks `\r`/`\n` to prevent multi-command injection into JVM stdin.
- Ports below `1024` are rejected to avoid privileged socket bind errors across platforms.

## 5. File Map
- `mod.rs` — Declares domain submodules.
- `error.rs` — `DomainError` enum and `From<DomainError> for IpcError`.
- `server.rs` — Server instance, engine capabilities, Cross-Play, performance, network, and reliability structs.
- `mods.rs` — Installed/remote addon and hot-staging operation entities.
- `worlds.rs` — World inventory, creation request, and Nether/End dimension enum.
- `backup.rs` — Backup records, archive format, triggers, and Google Drive config models.
- `telemetry.rs` — Hardware metrics, server metrics, console lines, players, Chunky, tunnel, and Java runtime structs.
- `security.rs` — Path traversal, slug, filename, port, console command, and JVM arg sanitizers.
- `ports.rs` — Repository and secret store trait interfaces.
