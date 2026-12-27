# Minecraft Universal Cross-Play & 24/7 Operations Standards

## Universal Cross-Play Topology
1. **Engines Supported:** Paper (default), Purpur, Folia, Spigot, CraftBukkit, Fabric, Forge, NeoForge, Vanilla.
2. **Cross-Play Stack (Auto-provisioned when enabled):**
   - **GeyserMC:** Platform-matched jar (`Geyser-Spigot.jar` / `Geyser-Fabric.jar`). `config.yml` synced automatically:
     - `bedrock.port`: customizable UDP port (default `19132`, supports custom e.g. `25579`).
     - `remote.address`: `auto` when Floodgate is active (or explicit `127.0.0.1` fallback if configured).
     - `remote.port`: synced with `server.properties` `server-port` (or `auto` for Spigot/Paper plugin mode, keeping valid handshake topology).
     - `remote.auth-type`: `floodgate` (when Floodgate active) or `online` / `offline`.
   - **Floodgate:** Syncs `username-prefix: "."` (user configurable). Bedrock players need no Java account.
   - **ViaVersion + ViaBackwards + ViaRewind:** Cross-version client support.
   - **SkinsRestorer:** Consistent skins for Bedrock, offline/non-premium, and Rust/custom clients (e.g., Horizon).
   - **Rust/Third-Party Client Compatibility:** Safe `online-mode` toggle, `enforce-secure-profile=false`, safe `network-compression-threshold` (`256` default), avoiding false-positive disconnects.
3. **Long-Distance Chunk Smoothness (Coords A & B):**
   - Split `view-distance` (default 12–16) and `simulation-distance` (default 6–8).
   - Auto-tune `paper-global.yml` (`chunk-system.io-threads` & `worker-threads` scaled to host CPU cores).
   - One-click **Chunky** integration (radius pre-gen control + live progress) and optional **Distant Horizons Server Support** / **BlueMap** / **Squaremap**.
   - JVM Presets: `Low Latency (Generational ZGC)` (`-XX:+UseZGC -XX:+ZGenerational`), `Balanced (Aikar's G1GC)`, `Low RAM Laptop`.
4. **Atomic Hot-Backup Protocol:**
   - When server is running: send `save-off` -> send `save-all flush` -> await save confirmation (with safe timeout) -> stream tar+zstd or zip async with low priority -> ALWAYS send `save-on` via RAII Drop guard.
5. **Smart Mod/Plugin Staging:**
   - Installing/removing/toggling `.jar` files while server is running queues changes into `.aethercore/staging/` and applies atomically during Safe Restart so open JAR handles never corrupt.
