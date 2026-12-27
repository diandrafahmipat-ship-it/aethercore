# Package: `src-tauri/src/infrastructure/storage`

## 1. Purpose
Provides durable local SQLite persistence (WAL mode) implementing `ServerRepository`, `BackupRepository`, `StagingRepository`, `RoleRepository`, and key-value application settings.

## 2. Public Interface / Exports
- `sqlite_repo::SqliteRepository` — Thread-safe `Mutex<Connection>` repository implementing `ServerRepository`, `BackupRepository`, `StagingRepository`, and `RoleRepository` (with automatic 4-tier default role seeding), plus `get_setting_json` / `set_setting_json`.

## 3. Dependencies & Data Flow
- Uses `rusqlite` with `bundled` SQLite (zero host SQLite version mismatches across Linux/Windows/macOS).
- Initialized once by `application::app_service::AppService::initialize` at `<app_data_dir>/aethercore.db`.

## 4. Key Invariants & Edge Cases
- Enables `PRAGMA journal_mode = WAL`, `PRAGMA foreign_keys = ON`, and `PRAGMA busy_timeout = 5000` on open.
- Deleting a server cascades cleanly to `backups`, `staged_operations`, `server_roles`, and `player_role_assignments` rows via foreign keys.
- `delete_role` forbids deleting built-in `Owner` or `Survival` (`is_default`) roles and safely reassigns players to the server's default `Survival` role before deleting custom roles.
- Lock poisoning maps safely to `DomainError::Storage` (never panics).

## 5. File Map
- `mod.rs` — Exports storage submodules.
- `sqlite_repo.rs` — Schema bootstrap, migrations, and trait implementations for servers, backups, staged operations, roles, player role assignments, and settings.
