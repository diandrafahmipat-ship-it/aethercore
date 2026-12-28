# AetherCore — Cross-Platform 24/7 Minecraft Universal Server Studio

**AetherCore** is a native, ultra-low-latency desktop studio built with **Rust + Tauri v2** and **React 19 + TypeScript** for creating, tuning, tunneling, and running 24/7 Minecraft servers across **Linux, Windows, and macOS**.

Players on **Mobile (Bedrock)**, **PC/Laptop (Java & Bedrock)**, and **third-party / Rust protocol clients (such as Horizon)** join the exact same world without installing VPNs (Hamachi/ZeroTier) on client devices.

---

## Key Capabilities

- **Multi-Engine Support (Official APIs):** Paper (default), Purpur, Folia (multi-threaded regionized), Spigot, CraftBukkit, Fabric, Forge, NeoForge, and Vanilla — with dynamic version lookup and SHA256-verified downloads.
- **Universal Cross-Play Preset (Auto-Configured):** One-click provisioning and YAML synchronization for **GeyserMC**, **Floodgate**, **ViaVersion + ViaBackwards + ViaRewind**, **AetherCoreClickGuard** (anti-crash crafting Netty guard), **SkinsRestorer**, and Rust/custom client compatibility (`online-mode`, `enforce-secure-profile=false`, safe `network-compression-threshold`).
- **Zero-Website, Zero-VPN Public Connectivity (`AetherNet Mandiri`):** Works 100% autonomously inside AetherCore without website login or claim links — combines **UPnP IGD / RFC 6886 NAT-PMP / Global IPv6**, pure-Rust **RFC 5389 STUN**, an embedded **QUIClime** lowest-latency regional edge (auto-benchmarks Singapore/Asia/EU/US PoPs for Java/TLauncher/Rust), and **Geyser Hybrid NetherNet WebRTC P2P** (`*.wdn.gg:443`, zero relay hops for Bedrock gameplay), with Direct 0-Relay, Custom Relay/VPS, and optional Playit.gg modes.
- **Smooth Distant-Coordinate Rendering (Coords A & B):** Split `view-distance` / `simulation-distance`, auto-scaled Paper async chunk threads, **Generational ZGC** & **Aikar's G1GC** JVM presets, 1-click **Chunky** world pre-generator with live progress bar, plus **Distant Horizons Support**, **BlueMap**, and **Squaremap** installers.
- **Live Operations & Smart Hot-Staging:** Browse & install mods/plugins from **Modrinth** and **PaperMC Hangar** (or upload local `.jar` files) even while a server is running — live mutations queue safely into `.aethercore/staging/` and swap atomically on Safe Restart.
- **Atomic Hot-Backups + Google Drive Sync:** Crash-proof `save-off` -> `save-all flush` -> Zstd (`.tar.zst`) / ZIP -> guaranteed `save-on` Drop guard, automatic retention pruning, 1-click restore with pre-restore safety snapshot, and optional **Google Drive OAuth 2.0 + PKCE** resumable chunked cloud sync.
- **24/7 Laptop Protection:** Crash Watchdog with exponential backoff, scheduled graceful maintenance restarts with in-game countdowns (`5m`, `1m`, `10s`), OS Anti-Sleep (`systemd-inhibit` / `SetThreadExecutionState` / `caffeinate`), System Tray background mode, and real-time Thermal Guard (>85°C warning).
- **Managed JVM Auto-Provisioner:** Automatically detects local Java runtimes and downloads SHA256-verified **Eclipse Temurin JDK 21/22** from Adoptium when needed.

---

## Quick Start (Linux / elementary OS / Ubuntu / Debian)

```bash
# 1. Install Tauri v2 system prerequisites (Debian/Ubuntu/elementary OS)
sudo apt-get update && sudo apt-get install -y \
  libwebkit2gtk-4.1-dev build-essential curl wget file libxdo-dev \
  libssl-dev libayatana-appindicator3-dev librsvg2-dev patchelf \
  pkg-config libgtk-3-dev libdbus-1-dev

# 2. Install frontend packages
npm install

# 3. Install directly into Linux Application Launcher (no terminal needed afterwards!)
npm run install:linux

# Or build native installers (.deb / .AppImage on Linux, .exe / .msi on Windows)
npm run tauri build

# On Windows (PowerShell) — 1-click Start Menu & Windows Search install:
# npm run install:windows
```

For full Windows, macOS, and Arch Linux instructions, see [`docs/SETUP_AND_BUILD.md`](docs/SETUP_AND_BUILD.md).

---

## Documentation
- [`AGENTS.md`](AGENTS.md) — AI Agent quick routing & architectural invariants
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) — System design, Mermaid diagrams & ADRs
- [`docs/SETUP_AND_BUILD.md`](docs/SETUP_AND_BUILD.md) — Cross-platform build & packaging guide
- [`docs/CROSSPLAY_AND_NETWORKING.md`](docs/CROSSPLAY_AND_NETWORKING.md) — Cross-Play, Rust clients, Playit.gg & UPnP
- [`docs/BACKUP_AND_GDRIVE.md`](docs/BACKUP_AND_GDRIVE.md) — Atomic hot-backups & 1-minute Google Drive setup
- [`docs/OPERATIONS_24_7.md`](docs/OPERATIONS_24_7.md) — 24/7 laptop hosting & Linux lid-close tuning
- [`docs/CONTRIBUTING.md`](docs/CONTRIBUTING.md) — Code standards & test verification
