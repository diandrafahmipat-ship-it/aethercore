# Package: `src-tauri/src/infrastructure/crossplay`

## 1. Purpose
Automates installation and configuration synchronization for Universal Cross-Play (GeyserMC, Floodgate, ViaVersion/Backwards/Rewind, SkinsRestorer, Rust client compatibility) and Paper async chunk optimizations.

## 2. Public Interface / Exports
- `installer::{CLICK_GUARD_JAR_NAME, ensure_click_guard_plugin, CrossPlayInstallOutcome, CrossPlayProgressUpdate, install_crossplay_suite, heal_unstable_via_snapshots, has_luckperms_installed, install_curated_addon}` — Downloads platform-matched GeyserMC/Floodgate/ViaVersion/ViaBackwards/ViaRewind/SkinsRestorer/LuckPerms/Chunky/DistantHorizons/AuthMe/BlueMap/Squaremap binaries concurrently (up to 4 parallel downloads with local cache reuse), auto-heals unstable `-SNAPSHOT.jar` Via builds, and deploys the embedded `AetherCoreClickGuard.jar` Netty crafting guard.
- `config_patcher::{write_eula, parse_properties, patch_properties_content, sync_server_properties, patch_geyser_yaml, patch_geyser_yaml_with_advertise, sync_geyser_config_with_advertise, patch_floodgate_yaml, patch_viaversion_yaml, patch_viabackwards_yaml, patch_paper_global_yaml, patch_paper_world_defaults_yaml, sync_all_server_configs, sync_all_server_configs_with_advertise}` — Structured config patchers preserving unrelated keys/comments and cleanly managing `bedrock.signaling.advertise-addresses` + `stun-discovery`.

## 3. Dependencies & Data Flow
- Uses `serde_yaml`, `tokio::sync::Semaphore`, `providers::http::HttpClient`, and `providers::modrinth`.
- Called during server creation and every `update_server_config` / `start_server` / live Bedrock UDP booster sync (`geyser reload`).

## 4. Key Invariants & Edge Cases
- Uses native **Geyser v2.13 (`config-version: 12`)** schema: sets `bedrock.transport: both` (classic RakNet UDP on `bedrock.port` + NetherNet WebRTC on `bedrock.webrtc-port = port + 100`), `bedrock.signaling.mode: hybrid` (built-in `:19132` + anonymous Warden NXS `https://agent.warden.cloud` for `*.wdn.gg:443`), `bedrock.signaling.advertise-addresses` (with `stun-discovery: false` when explicitly backed by UPnP Public IPv4 or Hybrid Bedrock UDP Booster; removed with `stun-discovery: true` otherwise), `advanced.bedrock.compression-level: 2`, `advanced.bedrock.mtu: 1350`, `advanced.bedrock.validate-bedrock-login` (`false` when non-Xbox/cracked Bedrock enabled), and `advanced.nxs.assisted-joins: true`.
- **Anti-Crafting-Crash Guard (`container_click`):** `ensure_click_guard_plugin` deploys `AetherCoreClickGuard.jar` (compiled Java 17 bytecode, Paper/Purpur/Folia/Spigot compatible) right before Paper's Netty `PacketDecoder` so any malformed `serverbound/minecraft:container_click` packet is rewritten to a spec-valid authoritative click (`stateId=-1`, empty `changedSlots`, empty `carriedItem`) instead of kicking with `DecoderException`. In addition, `patch_viaversion_yaml` enforces `handle-invalid-item-count: true`, `ignore-1_20_5-1_21_4-click-items: true`, and `packet-limiter.max-per-second: -1`; `patch_viabackwards_yaml` enforces `handle-pings-as-inv-acknowledgements: true`; and `heal_unstable_via_snapshots` replaces dev `-SNAPSHOT.jar` Via builds with stable releases.
- **Anti-Lag WAN Pacing:** `server.properties` enables `use-native-transport=true`, `entity-broadcast-range-percentage=85`, and default `network-compression-threshold=128`; `paper-global.yml` paces `chunk-loading-basic.player-max-chunk-send-rate: 60.0` (preventing home Wi-Fi/ISP upload bufferbloat disconnects) and sets `packet-limiter.all-packets.max-packet-rate: 1500.0`.
- In default non-premium/non-Xbox mode (`allow_cracked_bedrock: true` and `online_mode: false`), Geyser writes `java.auth-type: offline` and `server.properties` writes `online-mode=false`, `enforce-secure-profile=false`, and `prevent-proxy-connections=false` so cracked Java (TLauncher), non-Xbox Bedrock Mobile/PC, Xbox Bedrock, and Rust clients (Horizon) all connect seamlessly.
- `simulation-distance` is always clamped `<= view-distance` to avoid invalid Paper/Vanilla server configs.
- `paper-global.yml` scales `chunk-system.worker-threads` (`2..=8`) and `io-threads` (`1..=4`) automatically to host CPU cores.

## 5. File Map
- `mod.rs` — Exports crossplay submodules.
- `installer.rs` — Universal Cross-Play suite, `AetherCoreClickGuard.jar` deployer, LuckPerms detection, Via snapshot auto-healer, & curated performance/map plugin installer.
- `config_patcher.rs` — Comment-preserving `.properties` and structured YAML config patchers (Geyser, Floodgate, ViaVersion, ViaBackwards, Paper).
