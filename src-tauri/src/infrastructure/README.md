# Package: `src-tauri/src/infrastructure`

## 1. Purpose
Houses all concrete external adapters implementing I/O, OS process control, upstream Minecraft/Mod/JDK APIs, Cross-Play YAML patching, public tunneling, archival/cloud storage, SQLite persistence, and hardware telemetry.

## 2. Public Interface / Exports
- `process` — JVM execution, Temurin JDK auto-provisioning, GC flag builder, OS anti-sleep.
- `providers` — Streaming SHA256 HTTP downloader and Engine/Modrinth/Hangar clients.
- `crossplay` — GeyserMC/Floodgate/ViaVersion/SkinsRestorer/Chunky installers and YAML/`.properties` patcher.
- `networking` — Playit.gg agent manager, UPnP IGD mapper, port/latency checker.
- `backup` — Zstd/Zip archiver, retention policy pruner, OS keyring vault, Google Drive OAuth2 PKCE + resumable uploader.
- `storage` — SQLite WAL repository.
- `telemetry` — `sysinfo` hardware/thermal monitor and Minecraft/Chunky/TPS regex log parser.

## 3. Dependencies & Data Flow
- Implements `domain::ports` traits and exposes adapter modules called by `application`.
- Each sub-package maintains its own detailed `README.md`.

## 4. Key Invariants & Edge Cases
- Never panics (`.unwrap()`/`.expect()` forbidden in production paths).
- Uses `std::path::PathBuf` everywhere for Linux, Windows, and macOS portability.
- Blocking CPU/disk tasks are isolated so the Tokio async runtime stays responsive.

## 5. File Map
- `mod.rs` — Exports all 7 infrastructure sub-packages (`backup`, `crossplay`, `networking`, `process`, `providers`, `storage`, `telemetry`).
