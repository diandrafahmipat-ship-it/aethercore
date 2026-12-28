# Universal Cross-Play & Public Networking Guide

AetherCore is engineered so **Java Edition (PC)**, **Bedrock Edition (Android, iOS, Windows, Console)**, and **third-party / Rust protocol clients (such as Horizon)** play together inside the exact same world with **zero VPN software on players' devices**.

---

## 1. Universal Cross-Play Architecture

When the **Universal Cross-Play Preset** is enabled during server creation (default ON), AetherCore automatically downloads and synchronizes:

| Component | Role | Managed Config Path |
|---|---|---|
| **GeyserMC** | Translates Bedrock UDP (RakNet) packets to Java protocol | `plugins/Geyser-Spigot/config.yml` (or `config/Geyser-Fabric/config.yml`) |
| **Floodgate** | Allows Bedrock players to join without owning a Java account | `plugins/floodgate/config.yml` |
| **ViaVersion + ViaBackwards + ViaRewind** | Allows older and newer Minecraft clients to connect to your base server version (auto-healed to STABLE releases) | `plugins/ViaVersion/config.yml`, `plugins/ViaBackwards/config.yml` |
| **AetherCoreClickGuard** | Bundled Netty guard that rescues malformed `container_click` crafting/inventory packets before `PacketDecoder` can kick players | Auto-deployed (`plugins/AetherCoreClickGuard.jar`) |
| **SkinsRestorer** | Displays skins properly for Bedrock, offline, and custom/Rust clients | Automatic |
| **Chunky** | Pre-generates world chunks so far-apart players never trigger CPU spikes | Controlled directly from UI |

### GeyserMC & Floodgate Topology Synchronization (Geyser v2.13 / Config v12)
AetherCore automatically patches Geyser's `config.yml` using the native v12 schema so handshake failures never happen:
- `bedrock.port`: synced to your conflict-free UDP port (default `19132`, automatically shifted if occupied by another server).
- `bedrock.transport`: `both` — enables **BOTH classic RakNet UDP** (for Android/iOS/PC Bedrock, non-Xbox clients, and Playit.gg UDP tunnels) AND **modern NetherNet WebRTC** (bound cleanly on `bedrock.webrtc-port = port + 100`).
- `bedrock.clone-remote-port`: `false` (explicit port control).
- `java.address` / `java.port`: synced to `127.0.0.1` and the server's active Java TCP port.
- `java.auth-type`: `offline` by default when `allowCrackedBedrock` is enabled and `onlineMode` is disabled (allows **non-Xbox/cracked Bedrock mobile/PC**, **Xbox Bedrock**, **TLauncher/non-premium Java**, and **Rust clients** in one world), or `floodgate` when Xbox Live verification is explicitly required.
- `floodgate/config.yml` -> `username-prefix`: `.` (customizable in **Config & Engine**).

### Non-Premium (TLauncher / Cracked), Non-Xbox Bedrock & Rust Client Compatibility (e.g., Horizon)
To guarantee every launcher version and account type connects smoothly without version switching or false-positive kicks:
- `online-mode=false` (default ON for non-premium / TLauncher / non-Xbox Bedrock support; toggleable anytime in **Config & Engine**)
- `enforce-secure-profile=false` (prevents chat signature kicks on TLauncher, older versions, and Rust clients)
- `prevent-proxy-connections=false` (prevents Geyser/Playit/relay false-positive disconnects)
- `network-compression-threshold=256` (safe packet framing across Java/Bedrock/Rust clients)
- Optional **AuthMeReloaded** (`/register` & `/login`) can be enabled directly in the server wizard or **Mods & Plugins** tab for extra nickname protection on public non-premium servers.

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
