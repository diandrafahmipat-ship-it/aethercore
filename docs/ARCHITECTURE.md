# AetherCore Architecture & Design Decisions

## 1. Hexagonal (Clean) Architecture Overview

AetherCore separates pure business rules, orchestration use cases, external infrastructure adapters, and Tauri IPC presentation cleanly so core logic remains deterministic, testable, and portable across Linux, Windows, and macOS.

```mermaid
flowchart TD
    UI["React 19 + TypeScript UI\n(Zustand + Virtualized Console)"]
    IPC["Presentation Layer\n(Tauri v2 Commands, Events, System Tray)"]
    APP["Application Layer\n(AppService, BackupService, StagingService, WorldService)"]
    DOM["Domain Layer\n(Pure Entities, Security Guards, Trait Ports, DomainError)"]

    PROC["Process Infra\n(JVM Runner, Temurin JDK, Anti-Sleep)"]
    PROV["Providers Infra\n(Paper/Purpur/Folia/Fabric/Modrinth/Hangar)"]
    XP["Cross-Play Infra\n(Geyser/Floodgate/Paper YAML Patcher)"]
    NET["Networking Infra\n(Playit.gg Agent, UPnP IGD, Port Probe)"]
    BKP["Backup Infra\n(Zstd/Zip, Retention, Keyring, GDrive PKCE)"]
    DB["Storage Infra\n(SQLite WAL)"]
    TEL["Telemetry Infra\n(sysinfo Hardware/Thermal, Log Parser)"]

    UI <--> IPC
    IPC --> APP
    APP --> DOM
    APP --> PROC
    APP --> PROV
    APP --> XP
    APP --> NET
    APP --> BKP
    APP --> DB
    APP --> TEL
```

## 2. Atomic Hot-Backup Data Flow

```mermaid
sequenceDiagram
    participant User as User / Scheduler
    participant App as BackupService
    participant Guard as SaveOnGuard (RAII Drop)
    participant JVM as Running Minecraft JVM
    participant Arch as Zstd/Zip Archiver
    participant Cloud as Google Drive (Resumable)

    User->>App: Trigger Hot Backup
    App->>Guard: SaveOnGuard::engage()
    Guard->>JVM: stdin "save-off"
    App->>JVM: stdin "save-all flush"
    JVM-->>App: stdout "Saved the game" (Notify)
    App->>Arch: Compress world + configs (skip session.lock)
    Arch-->>App: Archive + SHA256
    App->>Guard: disarm_and_reenable() [or Drop on error]
    Guard->>JVM: stdin "save-on" (GUARANTEED)
    App->>App: Prune local retention (max count & max GB)
    opt Cloud Sync Enabled
        App->>Cloud: 8 MiB Resumable Chunked Upload (HTTP 308 retries)
        Cloud-->>App: Drive File ID
    end
```

## 3. Architecture Decision Records (ADRs)

### ADR-001: Rust + Tauri v2 over Electron
- **Decision:** Use Tauri v2 + native Rust backend.
- **Rationale:** Idle memory footprint stays around ~40–60 MB (critical on 8–16 GB laptops dedicating RAM to the Minecraft JVM), native `tokio` async I/O handles console streams and Zstd backups without blocking the UI, and native binaries ship cleanly as `.deb`, `.AppImage`, `.msi`, and `.dmg`.

### ADR-002: Smart Hot-Staging Queue for Live Addon Mutations
- **Decision:** Never modify `.jar` files inside `plugins/` or `mods/` while the JVM holds open file descriptors (which causes file locks on Windows and classloader corruption on Linux/macOS).
- **Rationale:** Live installs, toggles, and removals write to `<server_dir>/.aethercore/staging/` and SQLite `staged_operations`. On Safe Restart, `apply_all_staged_operations` atomically swaps files before launching the next JVM.

### ADR-003: Hybrid OS Keyring + AES-256-GCM Local Vault
- **Decision:** Store Google Drive OAuth refresh/access tokens in the OS Keyring (`keyring` crate) first, falling back transparently to a locally generated AES-256-GCM encrypted file (`0600` permissions) when headless/minimal Linux sessions lack an active Secret Service daemon.

### ADR-004: RAII Drop Guards for Critical Side-Effects
- **Decision:** Both hot-backup (`SaveOnGuard`) and OS sleep inhibition (`AntiSleepController`) rely on Rust ownership/Drop semantics so early returns, I/O failures, or task cancellations never leave a live server with `save-off` stuck disabled or zombie inhibitor processes behind.
