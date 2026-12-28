# Package: `src-tauri/src/infrastructure/crossplay`

## 1. Purpose
Automates installation and configuration synchronization for Universal Cross-Play (GeyserMC, Floodgate, ViaVersion/Backwards/Rewind, SkinsRestorer, Rust client compatibility) and Paper async chunk optimizations.

## 2. Public Interface / Exports
- `installer::{CLICK_GUARD_JAR_NAME, ensure_click_guard_plugin, CrossPlayInstallOutcome, CrossPlayProgressUpdate, install_crossplay_suite, heal_unstable_via_snapshots, has_luckperms_installed, install_curated_addon}` — Downloads platform-matched GeyserMC/Floodgate/ViaVersion/ViaBackwards/ViaRewind/SkinsRestorer/LuckPerms/Chunky/DistantHorizons/AuthMe/BlueMap/Squaremap binaries concurrently (up to 4 parallel downloads with local cache reuse), auto-heals unstable `-SNAPSHOT.jar` Via builds, and deploys the embedded `AetherCoreClickGuard.jar` Netty crafting guard.
- `config_patcher::{write_eula, parse_properties, patch_properties_content, sync_server_properties, patch_geyser_yaml, patch_floodgate_yaml, patch_viaversion_yaml, patch_viabackwards_yaml, patch_paper_global_yaml, patch_paper_world_defaults_yaml, sync_all_server_configs}` — Structured config patchers preserving unrelated keys/comments.

## 3. Dependencies & Data Flow
- Uses `serde_yaml`, `tokio::sync::Semaphore`, `providers::http::HttpClient`, and `providers::modrinth`.
- Called during server creation and every `update_server_config` / `start_server` sync.

## 4. Key Invariants & Edge Cases
- Uses native **Geyser v2.13 (`config-version: 12`)** schema: sets `bedrock.transport: both` (enabling BOTH classic RakNet UDP on `bedrock.port` and NetherNet WebRTC on dedicated `bedrock.webrtc-port` = `port + 100`) and `bedrock.clone-remote-port: false`.
- **Anti-Crafting-Crash Guard (`container_click`):** `ensure_click_guard_plugin` deploys `AetherCoreClickGuard.jar` (compiled Java 17 bytecode, Paper/Purpur/Folia/Spigot compatible) right before Paper's Netty `PacketDecoder` so any malformed `serverbound/minecraft:container_click` packet (bad item/component ID, truncated `HashedStack`, trailing bytes, client protocol mismatch) is rewritten to a spec-valid authoritative click (`stateId=-1`, empty `changedSlots`, empty `carriedItem`) instead of kicking the player with `DecoderException`. In addition, `patch_viaversion_yaml` enforces `handle-invalid-item-count: true`, `ignore-1_20_5-1_21_4-click-items: true`, and `packet-limiter.max-per-second: -1`; `patch_viabackwards_yaml` enforces `handle-pings-as-inv-acknowledgements: true`; `patch_paper_global_yaml` sets `packet-limiter.all-packets.max-packet-rate: 1000.0`; and `heal_unstable_via_snapshots` replaces dev `-SNAPSHOT.jar` Via builds with stable releases.
- In default non-premium/non-Xbox mode (`allow_cracked_bedrock: true` and `online_mode: false`), Geyser writes `java.auth-type: offline` and `server.properties` writes `online-mode=false`, `enforce-secure-profile=false`, and `prevent-proxy-connections=false` so cracked Java (TLauncher), non-Xbox Bedrock Mobile/PC, Xbox Bedrock, and Rust clients (Horizon) all connect seamlessly.
- When `allow_cracked_bedrock: false` and Floodgate is enabled, Geyser writes `java.auth-type: floodgate`.
- `simulation-distance` is always clamped `<= view-distance` to avoid invalid Paper/Vanilla server configs.
- `paper-global.yml` scales `chunk-system.worker-threads` (`2..=8`) and `io-threads` (`1..=4`) automatically to host CPU cores.

## 5. File Map
- `mod.rs` — Exports crossplay submodules.
- `installer.rs` — Universal Cross-Play suite, `AetherCoreClickGuard.jar` deployer, LuckPerms detection, Via snapshot auto-healer, & curated performance/map plugin installer.
- `config_patcher.rs` — Comment-preserving `.properties` and structured YAML config patchers (Geyser, Floodgate, ViaVersion, ViaBackwards, Paper).
