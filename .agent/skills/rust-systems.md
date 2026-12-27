# Rust Systems & Tauri v2 Standards — AetherCore

## Core Invariants
1. **Zero Panics in Production Paths:** Never use `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()` in runtime code (`src-tauri/src/**` outside `#[cfg(test)]`). Use `thiserror::Error` for domain errors (`DomainError`) and map errors cleanly to user-facing `IpcError` structs.
2. **Cross-Platform Path Safety:** Always use `std::path::PathBuf` and `tauri::Manager::path()` (app data dir, cache dir, resource dir). Never hardcode `/` separators or OS-specific prefixes. Validate every user-supplied archive entry or relative path with `sanitize_relative_path()` + canonical containment checks to block path traversal (`../` or symlink escapes).
3. **Async Concurrency Discipline:**
   - Never hold a `std::sync::Mutex` across an `.await` point. Use `tokio::sync::RwLock`/`Mutex` for async-held locks, or scope synchronous locks tightly.
   - Offload CPU-heavy compression (`zstd`, `zip`), hashing (`sha2`), and SQLite blocking calls onto `tokio::task::spawn_blocking`.
4. **Drop Guards for Critical Invariants:** Any paired server operation (e.g., `save-off` -> backup -> `save-on`, or OS anti-sleep lock acquisition -> release) MUST guarantee cleanup even on early error return or task cancellation.
5. **Typed IPC Boundary:** All Tauri commands accept and return strongly typed `serde::{Serialize, Deserialize}` DTOs with `#[serde(rename_all = "camelCase")]` matching TypeScript interfaces 1:1.
6. **Clippy Cleanliness:** All Rust code must compile cleanly under `cargo clippy --all-targets -- -D warnings`.
