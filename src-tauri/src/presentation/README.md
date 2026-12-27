# Package: `src-tauri/src/presentation`

## 1. Purpose
Thin Tauri v2 IPC boundary exposing typed commands, structured event emission (`aethercore://*`), and persistent System Tray background controls to the React frontend.

## 2. Public Interface / Exports
- `commands::*` — All `#[tauri::command]` handlers delegating directly to `Arc<AppService>`.
- `events::{TauriEventSink, EVENT_CONSOLE_LOG, EVENT_SERVER_STATUS, EVENT_HOST_TELEMETRY, EVENT_SERVER_METRICS, EVENT_DOWNLOAD_PROGRESS, EVENT_BACKUP_PROGRESS, EVENT_TUNNEL_STATUS, EVENT_PENDING_CHANGES, EVENT_THERMAL_ALERT}` — Tauri `EventSink` adapter and canonical event channel names.
- `dto::{RamRecommendationDto, AddonMutationResultDto}` — IPC response envelopes.
- `tray::setup_system_tray` — Native System Tray icon with Show/Hide/Quit actions.

## 3. Dependencies & Data Flow
- Depends on `tauri`, `application`, and `domain`.
- Registered in `src-tauri/src/lib.rs` alongside `tauri-plugin-dialog` and `tauri-plugin-opener`.

## 4. Key Invariants & Edge Cases
- Command handlers contain zero business logic and map every `DomainError` into serializable `IpcError`.
- Closing the main window hides to System Tray (`api.prevent_close()`) so running 24/7 servers stay alive until explicitly stopped or Quit from the tray menu.

## 5. File Map
- `mod.rs` — Exports presentation submodules.
- `commands.rs` — 70+ typed Tauri IPC commands for servers, lifecycle, roles/permissions, networking, mods/versions, Aternos file manager, worlds, backups, Drive, and configs.
- `events.rs` — `TauriEventSink` adapter and `aethercore://*` event constants.
- `dto.rs` — Thin camelCase IPC DTO wrappers.
- `tray.rs` — Cross-platform System Tray menu and left-click restore handler.
