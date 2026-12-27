# Universal Cross-Play & Public Networking Guide

AetherCore is engineered so **Java Edition (PC)**, **Bedrock Edition (Android, iOS, Windows, Console)**, and **third-party / Rust protocol clients (such as Horizon)** play together inside the exact same world with **zero VPN software on players' devices**.

---

## 1. Universal Cross-Play Architecture

When the **Universal Cross-Play Preset** is enabled during server creation (default ON), AetherCore automatically downloads and synchronizes:

| Component | Role | Managed Config Path |
|---|---|---|
| **GeyserMC** | Translates Bedrock UDP (RakNet) packets to Java protocol | `plugins/Geyser-Spigot/config.yml` (or `config/Geyser-Fabric/config.yml`) |
| **Floodgate** | Allows Bedrock players to join without owning a Java account | `plugins/floodgate/config.yml` |
| **ViaVersion + ViaBackwards + ViaRewind** | Allows older and newer Minecraft clients to connect to your base server version | Automatic |
| **SkinsRestorer** | Displays skins properly for Bedrock, offline, and custom/Rust clients | Automatic |
| **Chunky** | Pre-generates world chunks so far-apart players never trigger CPU spikes | Controlled directly from UI |

### GeyserMC & Floodgate Topology Synchronization
AetherCore automatically patches Geyser's `config.yml` to prevent handshake failures:
- `bedrock.port`: synced to your chosen UDP port (default `19132`, customizable e.g. `25579`).
- `bedrock.clone-remote-port`: `false` (explicit port control).
- `remote.address`: `auto` when running in Paper/Purpur/Spigot plugin mode with Floodgate, or `127.0.0.1` in explicit mode.
- `remote.port`: `auto` in plugin auto-mode, or synced numeric Java TCP port in explicit mode.
- `remote.auth-type`: `floodgate` when Floodgate is enabled.
- `floodgate/config.yml` -> `username-prefix`: `.` (customizable in **Config & Engine**).

### Third-Party & Rust Client Compatibility (e.g., Horizon)
To prevent false-positive disconnects on standard protocol clients:
- `enforce-secure-profile=false` (prevents chat signature kicks)
- `network-compression-threshold=256` (safe packet framing)
- Configurable `online-mode` toggle in **Config & Engine** (for offline/non-premium servers, install an auth plugin like `AuthMeReloaded` via the **Mods & Plugins** tab).

---

## 2. Public Connectivity Modes (Zero Client VPN)

### Mode 1: Playit.gg Public Tunnel (Default — Works Behind CGNAT)
1. Start your server (or click **Start Tunnel** under **Network & Players**).
2. AetherCore downloads the native `playit` binary for your OS/CPU and launches it with a per-server secret file (`.aethercore/playit.toml`).
3. **First-time setup (30 seconds):**
   - Click the amber **Open Playit.gg First-Time Claim Link** button in the dashboard.
   - Sign in (or create a free Playit.gg account) and add two tunnels pointing to this agent:
     - **Minecraft Java (TCP)** -> Local Port `25565` (your Java TCP port)
     - **Minecraft Bedrock (UDP)** -> Local Port `19132` (your Bedrock UDP port, e.g., `19132` or `25579`)
   - Save the generated public addresses in **Network & Players** (or let AetherCore auto-detect them from agent output).
4. Share the **Connection Share Card** with friends!

### Mode 2: Direct / Auto-UPnP IGD
For users with a public IPv4 address (non-CGNAT) and a UPnP-enabled router:
- Select **Direct / Auto-UPnP** in **Network & Players**.
- AetherCore automatically maps both TCP (`javaPort`) and UDP (`bedrockPort`) on your gateway router and unmaps them cleanly when stopped.

### Mode 3: Custom Relay / FRP / VPS
For advanced users running an FRP/Nginx/Velocity relay on a VPS:
- Select **Custom Relay**, enter your external domain/IP and forwarded Java TCP + Bedrock UDP ports, and AetherCore updates the Connection Share Card accordingly.
