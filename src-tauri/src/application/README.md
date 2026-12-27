# Package: `src-tauri/src/application`

## 1. Purpose
Coordinates all AetherCore use cases: server CRUD & provisioning, JVM lifecycle & crash watchdog, background telemetry/backup/restart schedulers, atomic hot-backups, Smart Hot-Staging of live addons, and world management.

## 2. Public Interface / Exports
- `app_service::AppService` — Main facade holding repositories, runners, tunnels, anti-sleep, logs, and orchestrating all user & background workflows.
- `events::{EventSink, NoopEventSink, TaskStepState, TaskStepStatus, DownloadProgressEvent, ServerStatusEvent, PendingChangesEvent, ThermalAlertEvent}` — Presentation-agnostic event bus port with multi-step progress roadmaps, download speed, and next-goal context.
- `backup_service::{HotBackupConsole, SaveOnGuard, run_hot_backup_protocol, perform_backup, prune_local_backups, upload_backup_record_to_gdrive, restore_archive_into_server}` — Atomic hot-backup state machine and restore pipeline.
- `staging_service::{queue_or_apply_file_install, queue_or_apply_toggle, queue_or_apply_remove, apply_all_staged_operations}` — Hot-staging queue and Safe Restart swapper.
- `world_service::{list_worlds, create_world, reset_dimension, import_world, export_world}` — World scanning, creation, import/export, and dimension resets.

## 3. Dependencies & Data Flow
- Consumes `domain` models/traits and coordinates `infrastructure/*` adapters.
- Emits real-time updates through `EventSink` (implemented by `presentation::events::TauriEventSink`) without depending on Tauri crates.

## 4. Key Invariants & Edge Cases
- **Guaranteed `save-on`:** `run_hot_backup_protocol` wraps `save-off` in `SaveOnGuard` so `save-on` ALWAYS executes on success, error, or panic drop.
- **Live Addon Safety:** Addon changes while a server is running NEVER write to live `plugins/` or `mods/`; they stage in `.aethercore/staging/` and apply atomically in `start_server` / `restart_server`.
- **Pre-Restore Snapshot:** `restore_backup` and `download_and_restore_from_gdrive` always stop the server and snapshot the current world before overwriting disk files.
- **No `Arc` Cycles:** `ServiceRunnerObserver` stores `Weak<AppService>` to avoid memory leaks.

## 5. File Map
- `mod.rs` — Declares application submodules.
- `app_service.rs` — Central `AppService` orchestrator, watchdog auto-restart, and 2s/30s background schedulers.
- `events.rs` — `EventSink` trait and event payload structs.
- `backup_service.rs` — Hot-backup state machine (`SaveOnGuard`), retention execution, cloud upload, and restore.
- `staging_service.rs` — Live staging queue and atomic file swapper on server boot.
- `world_service.rs` — Multi-dimension world inspection, creation, import/export, and Nether/End resets.
