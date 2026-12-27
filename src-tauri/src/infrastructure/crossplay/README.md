# Package: `src-tauri/src/infrastructure/crossplay`

## 1. Purpose
Automates installation and configuration synchronization for Universal Cross-Play (GeyserMC, Floodgate, ViaVersion/Backwards/Rewind, SkinsRestorer, Rust client compatibility) and Paper async chunk optimizations.

## 2. Public Interface / Exports
- `installer::{CrossPlayInstallOutcome, CrossPlayProgressUpdate, install_crossplay_suite, install_curated_addon}` — Downloads platform-matched GeyserMC/Floodgate/ViaVersion/SkinsRestorer/Chunky/DistantHorizons/AuthMe/BlueMap/Squaremap binaries concurrently (up to 4 parallel downloads with local cache reuse).
- `config_patcher::{write_eula, parse_properties, patch_properties_content, sync_server_properties, patch_geyser_yaml, patch_floodgate_yaml, patch_paper_global_yaml, patch_paper_world_defaults_yaml, sync_all_server_configs}` — Structured config patchers preserving unrelated keys/comments.

## 3. Dependencies & Data Flow
- Uses `serde_yaml`, `tokio::sync::Semaphore`, `providers::http::HttpClient`, and `providers::modrinth`.
- Called during server creation and every `update_server_config` / `start_server` sync.

## 4. Key Invariants & Edge Cases
- Uses native **Geyser v2.13 (`config-version: 12`)** schema: sets `bedrock.transport: both` (enabling BOTH classic RakNet UDP on `bedrock.port` and NetherNet WebRTC on dedicated `bedrock.webrtc-port` = `port + 100`) and `bedrock.clone-remote-port: false`.
- In default non-premium/non-Xbox mode (`allow_cracked_bedrock: true` and `online_mode: false`), Geyser writes `java.auth-type: offline` and `server.properties` writes `online-mode=false`, `enforce-secure-profile=false`, and `prevent-proxy-connections=false` so cracked Java (TLauncher), non-Xbox Bedrock Mobile/PC, Xbox Bedrock, and Rust clients (Horizon) all connect seamlessly.
- When `allow_cracked_bedrock: false` and Floodgate is enabled, Geyser writes `java.auth-type: floodgate`.
- `simulation-distance` is always clamped `<= view-distance` to avoid invalid Paper/Vanilla server configs.
- `paper-global.yml` scales `chunk-system.worker-threads` (`2..=8`) and `io-threads` (`1..=4`) automatically to host CPU cores.

## 5. File Map
- `mod.rs` — Exports crossplay submodules.
- `installer.rs` — Universal Cross-Play suite & curated performance/map plugin installer.
- `config_patcher.rs` — Comment-preserving `.properties` and structured YAML config patchers.
