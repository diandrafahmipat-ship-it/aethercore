# Package: `src-tauri/src/application`

## 1. Purpose
Coordinates all AetherCore use cases: server CRUD & provisioning, JVM lifecycle & crash watchdog, background telemetry/backup/restart schedulers, atomic hot-backups, Smart Hot-Staging of live addons, and world management.

## 2. Public Interface / Exports
- `app_service::AppService` — Main facade holding repositories, runners, tunnels, anti-sleep, logs, and orchestrating all user & background workflows.
- `events::{EventSink, NoopEventSink, TaskStepState, TaskStepStatus, DownloadProgressEvent, ServerStatusEvent, PendingChangesEvent, ThermalAlertEvent}` — Presentation-agnostic event bus port with multi-step progress roadmaps, download speed, and next-goal context.
- `backup_service::{HotBackupConsole, SaveOnGuard, run_hot_backup_protocol, perform_backup, prune_local_backups, upload_backup_record_to_gdrive, restore_archive_into_server}` — Atomic hot-backup state machine and restore pipeline.
- `file_service::{ServerFileEntry, FileUploadResult, list_server_files, create_server_directory, read_server_text_file, write_server_text_file, rename_server_entry, delete_server_entry, upload_files_to_server_dir, open_server_folder_in_os}` — Aternos-style sandboxed server file manager with Smart Hot-Staging integration.
- `staging_service::{queue_or_apply_file_install, queue_or_apply_toggle, queue_or_apply_remove, apply_all_staged_operations}` — Hot-staging queue and Safe Restart swapper.
- `world_service::{list_worlds, create_world, reset_dimension, import_world, export_world}` — World scanning, creation, import/export, and dimension resets.

## 3. Dependencies & Data Flow
- Consumes `domain` models/traits and coordinates `infrastructure/*` adapters.
- Emits real-time updates through `EventSink` (implemented by `presentation::events::TauriEventSink`) without depending on Tauri crates.

## 4. Key Invariants & Edge Cases
- **Guaranteed `save-on`:** `run_hot_backup_protocol` wraps `save-off` in `SaveOnGuard` so `save-on` ALWAYS executes on success, error, or panic drop.
- **Live Addon & File Upload Safety:** Addon changes (and `.jar` uploads into `plugins/` or `mods/` via `file_service`) while a server is running NEVER overwrite live jars; they stage in `.aethercore/staging/` and apply atomically in `start_server` / `restart_server`.
- **AetherNet Mandiri (Zero-Website) & Anti-Lag Migration:** `AppService::initialize` runs idempotent one-time migrations upgrading legacy `PlayitTunnel` servers to `AetherDirect` (`AetherNet Mandiri`) and applying residential anti-bufferbloat defaults (`network_compression_threshold = 64`, laptop-safe RAM bounds); `ServiceRunnerObserver::on_nethernet_endpoint` captures Geyser's live `*.wdn.gg:443` Direct WebRTC P2P address automatically on boot.
- **Via Snapshot Auto-Heal & ClickGuard Auto-Deploy:** `start_server` automatically detects unstable `-SNAPSHOT.jar` ViaVersion/ViaBackwards/ViaRewind jars and swaps them for verified stable releases, and auto-deploys `AetherCoreClickGuard.jar` onto plugin engines (Paper/Purpur/Folia/Spigot) before JVM boot to guarantee zero `container_click` crafting disconnects across all clients.
- **MC 26.x Datapack Auto-Healer & Fatal Exit-0 Guard:** `start_server`, `import_world`, and `switch_world` automatically upgrade legacy pre-26.1 world datapacks (e.g. WorldPainter `worldpainter.zip` custom height overrides) to Minecraft `26.1–26.4+` `dimension_type` JSON before JVM boot (storing originals in `<world>/.aethercore-datapack-backups/`). Additionally, `handle_server_exit` treats exit code `0` with a captured `fatal_reason` (such as `Failed to load datapacks`) as a deterministic startup failure rather than a clean shutdown.
- **Auto Role Sync:** When a server reaches `ServerStatus::Online`, `ServiceRunnerObserver` dispatches persisted Owner/Admin/Survival role rules automatically via LuckPerms + `op`/`deop`.
- **Pre-Restore Snapshot:** `restore_backup` and `download_and_restore_from_gdrive` always stop the server and snapshot the current world before overwriting disk files.
- **No `Arc` Cycles:** `ServiceRunnerObserver` stores `Weak<AppService>` to avoid memory leaks.

## 5. File Map
- `mod.rs` — Declares application submodules.
- `app_service.rs` — Central `AppService` orchestrator, role sync, multi-source mod storefront, watchdog auto-restart, and 2s/30s background schedulers.
- `events.rs` — `EventSink` trait and event payload structs.
- `backup_service.rs` — Hot-backup state machine (`SaveOnGuard`), retention execution, cloud upload, and restore.
- `file_service.rs` — Sandboxed server directory explorer, inline text editor I/O, multi-file uploader, and OS explorer launcher.
- `staging_service.rs` — Live staging queue and atomic file swapper on server boot.
- `world_service.rs` — Multi-dimension world inspection, creation, import/export, and Nether/End resets.
