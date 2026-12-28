# Universal Cross-Play & Autonomous Public Networking Guide

AetherCore is engineered so **Java Edition (PC)**, **Bedrock Edition (Android, iOS, Windows, Console)**, and **third-party / Rust protocol clients (such as Horizon)** play together inside the exact same world — **across Wi-Fi networks and internationally, with ZERO website login and ZERO client VPN**.

---

## 1. Universal Cross-Play Architecture

When the **Universal Cross-Play Preset** is enabled during server creation (default ON), AetherCore automatically downloads and synchronizes:

| Component | Role | Managed Config Path |
|---|---|---|
| **GeyserMC (v2.13+)** | Translates Bedrock UDP (RakNet + NetherNet WebRTC P2P) to Java protocol | `plugins/Geyser-Spigot/config.yml` (or `config/Geyser-Fabric/config.yml`) |
| **Floodgate** | Allows Bedrock players to join without owning a Java account | `plugins/floodgate/config.yml` |
| **ViaVersion + ViaBackwards + ViaRewind** | Allows older and newer Minecraft clients to connect to your base server version (auto-healed to STABLE releases) | `plugins/ViaVersion/config.yml`, `plugins/ViaBackwards/config.yml` |
| **AetherCoreClickGuard** | Bundled Netty guard that rescues malformed `container_click` crafting/inventory packets before `PacketDecoder` can kick players | Auto-deployed (`plugins/AetherCoreClickGuard.jar`) |
| **SkinsRestorer** | Displays skins properly for Bedrock, offline, and custom/Rust clients | Automatic |
| **Chunky** | Pre-generates world chunks so far-apart players never trigger CPU spikes | Controlled directly from UI |

### GeyserMC & Floodgate Low-Latency Topology (Geyser v2.13 / Config v12)
AetherCore automatically patches Geyser's `config.yml` for **zero-website direct WebRTC P2P** and **anti-lag WAN stability**:
- `bedrock.port`: synced to your conflict-free UDP port (default `19132`).
- `bedrock.transport`: `both` — enables **BOTH classic RakNet UDP** (`19132`) AND **NetherNet WebRTC UDP** (`bedrock.webrtc-port = port + 100`).
- `bedrock.signaling.mode`: `hybrid` + `stun-discovery: true` + `nxs.endpoint: https://agent.warden.cloud` (`token: ''`) — enables **BOTH** built-in local/direct signaling (`:19132`) AND anonymous external HTTPS signaling (`*.wdn.gg:443`) so Bedrock players worldwide connect **directly peer-to-peer over WebRTC UDP** (0 relay hops for gameplay, 0 website login).
- `advanced.bedrock.compression-level: 2` — drastically cuts Bedrock encode/decode CPU latency vs. default `6`.
- `advanced.bedrock.mtu: 1350` — avoids UDP packet fragmentation drops over PPPoE (`1492`) and CGNAT ISP links.
- `advanced.bedrock.validate-bedrock-login: false` (when `allowCrackedBedrock && !onlineMode`) — allows **both Xbox and non-Xbox/cracked Bedrock** over NetherNet & RakNet.
- `advanced.nxs.assisted-joins: true` — enables ICE assist for players behind strict cellular 4G/5G NATs.

### Ultra-Low-Latency & Anti-Disconnect Home WAN Tuning
- `server.properties`: `use-native-transport=true`, `network-compression-threshold=128`, `entity-broadcast-range-percentage=85`, `sync-chunk-writes=false`.
- `config/paper-global.yml`: `chunk-loading-basic.player-max-chunk-send-rate: 60.0` (eliminates home Wi-Fi/ISP upload bufferbloat spikes during login/teleport), `packet-limiter.all-packets.max-packet-rate: 1500.0`.
- JVM flags: `-Dpaper.playerconnection.keepalive=60` (prevents false timeout kicks during brief WAN/overseas jitter).

---

## 2. Public Connectivity Modes (Zero Website · Zero Client VPN)

### Mode 1: AetherNet Mandiri (`aether-direct` — Default, Zero Website)
Works **100% autonomously inside AetherCore** with **no website signup, no browser claim link, and no VPN on players' devices**:
1. **Direct Router Port Mapping & NAT Discovery:** Automatically attempts **UPnP IGD** + **RFC 6886 NAT-PMP** (Java TCP, Bedrock UDP, Bedrock TCP signaling, and Bedrock WebRTC UDP with 25-minute 24/7 lease renewal), runs pure-Rust **RFC 5389 STUN** (`stun.cloudflare.com` + `stun.l.google.com`) to classify NAT/CGNAT, and discovers **Global IPv6** (`2000::/3`).
2. **Java / TLauncher / Rust Global Edge (Embedded Rust QUIClime):** Benchmarks global QUIC edges (`sg.e4mc.link` Singapore, `ap.e4mc.link`, `jp.e4mc.link`, `eu.e4mc.link`, `na.e4mc.link` + broker) in parallel and automatically connects over **QUIC/UDP** to the strictly lowest-latency edge (e.g., ~15–30ms Singapore for Southeast Asia), issuing a clean port-free `*.e4mc.link` domain with `TCP_NODELAY` proxying and automatic 24/7 reconnect.
3. **Bedrock HP / PC Direct WebRTC P2P:** Geyser's hybrid NXS signaling publishes an instant `*.wdn.gg` (`Port 443`) address directly on the Connection Share Card — gameplay traffic flows peer-to-peer over WebRTC UDP (STUN hole-punched, zero relay latency!).
4. **LAN 1 Wi-Fi (1 ms):** Always shown right below for same-Wi-Fi players.

### Mode 2: Direct IPv4 / IPv6 Only (`direct-upnp` — 0 Relay)
Maps ports via UPnP IGD / NAT-PMP and exposes your Direct Public IPv4 (when not behind ISP CGNAT) or Global IPv6 directly with zero intermediate hops.

### Mode 3: Custom Relay / FRP / VPS (`custom-relay`)
For advanced users running their own FRP/Nginx/Velocity relay on a VPS.

### Mode 4: Playit.gg (`playit-tunnel` — Optional Legacy)
Available if you prefer managing static tunnel addresses through your Playit.gg web dashboard.

---

## 3. Solving Bedrock `Door (InitialConnection-83)` on Cellular 4G/5G & ISP CGNAT

Minecraft Bedrock `1.26.60+` replaced RakNet with **NetherNet** (Stage 1: HTTPS Signaling on `*.wdn.gg:443` via Warden; Stage 2: direct WebRTC UDP media on `bedrock.webrtc-port`, default `19232`).

- **`Door (InitialConnection-83)`** happens when Stage 1 (HTTPS Signaling) succeeds, **but Stage 2 (WebRTC UDP)** cannot hole-punch because the **host is behind ISP CGNAT / closed router** AND the **Bedrock player is on Cellular 4G/5G (Symmetric NAT)** — Warden itself never relays gameplay UDP.
- AetherCore `v1.0.9+` solves this cleanly with two paths inside **AetherNet Mandiri**:
  1. **Pre-Flight UPnP/NAT-PMP + Auto `advertise-addresses` (Zero Website):** Before Geyser boots, AetherCore maps TCP `25565`, UDP `19132`, TCP `19132`, and **WebRTC UDP `19232`** on your router (bound to your active LAN IPv4 interface) and checks Linux `ufw`. If your ISP gives a non-CGNAT Public IPv4 (or Global IPv6), AetherCore writes `bedrock.signaling.advertise-addresses` automatically so Cellular 4G/5G connects with **0 relay**.
  2. **1-Click Hybrid Bedrock CGNAT Booster (`playit-udp-hybrid`) / Custom UDP (`custom-udp`):** For hosts strictly behind ISP CGNAT (e.g. Telkom IndiHome):
     - **Java / TLauncher / Rust** remains on ultra-fast zero-website **AetherNet QUIC (`*.e4mc.link`, ~50–60ms)**.
     - **Bedrock WebRTC UDP (`19232`)** forwards through a free standalone Playit Custom UDP tunnel (or your own VPS/FRP `IP:Port`). AetherCore resolves the public UDP endpoint to a numeric `IPv4:port`, injects it into `Geyser/config.yml` (`bedrock.signaling.advertise-addresses`, `stun-discovery: false`), and sends `geyser reload` live. Bedrock players continue joining cleanly via `*.wdn.gg` Port `443` with **0 `Door` errors on 4G/5G**!

