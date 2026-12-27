# AGENTS.md — AI Context Navigation Index for AetherCore

> Read this file first before scanning source files. Every package directory contains its own `README.md` documenting its single responsibility, public interface, dependencies, invariants, and 1-line file map.

## 1. Project Snapshot
**AetherCore** is a cross-platform (Linux, Windows, macOS) 24/7 Minecraft Universal Server Studio built with **Rust + Tauri v2** (backend) and **React 19 + TypeScript (strict) + Vite + Tailwind CSS v4 + Zustand** (frontend).

## 2. Fast Task-to-Module Routing Map

| If your task involves... | Start by reading this `README.md` |
|---|---|
| Core entities, roles (`Owner`/`Admin`/`Survival`), ports, security guards, domain errors | `src-tauri/src/domain/README.md` |
| Server lifecycle, watchdog, hot-staging, backup orchestration, Aternos file manager, worlds | `src-tauri/src/application/README.md` |
| JVM runner, Eclipse Temurin/Zulu JRE auto-downloader, GC flags, anti-sleep | `src-tauri/src/infrastructure/process/README.md` |
| Engine APIs (Paper/Purpur/Folia/Fabric/Forge/NeoForge/Spigot/Vanilla), Modrinth, Hangar, Spiget | `src-tauri/src/infrastructure/providers/README.md` |
| GeyserMC, Floodgate, ViaVersion (stable auto-heal), LuckPerms, SkinsRestorer, YAML/`.properties` patcher | `src-tauri/src/infrastructure/crossplay/README.md` |
| Playit.gg agent manager, UPnP IGD TCP+UDP mapping, port/latency checker | `src-tauri/src/infrastructure/networking/README.md` |
| Zstd/Zip archiver, retention pruner, OS keyring vault, Google Drive OAuth2 PKCE | `src-tauri/src/infrastructure/backup/README.md` |
| SQLite schema, WAL storage, CRUD repositories (including `server_roles`) | `src-tauri/src/infrastructure/storage/README.md` |
| Real-time CPU/RAM/Disk/Thermal monitor & Minecraft/Chunky/TPS log parser | `src-tauri/src/infrastructure/telemetry/README.md` |
| Tauri IPC commands, event names (`aethercore://*`), system tray | `src-tauri/src/presentation/README.md` |
| Frontend IPC contracts, Tauri invoke wrappers & soothing Web Audio engine | `src/services/README.md` |
| Frontend Zustand state & live event wiring | `src/stores/README.md` & `src/hooks/README.md` |
| Reusable Warm Obsidian minimalist UI primitives | `src/components/README.md` |
| Server sidebar (with audio controls), header, 3-step creation wizard | `src/features/servers/README.md` |
| Connection Share Card, Chunky bar, virtualized console, Copy All Logs | `src/features/console/README.md` |
| Tunnel manager, port checks, live players & Owner/Admin/Survival Role Manager | `src/features/network/README.md` |
| Visual Modrinth/Hangar/SpigotMC storefront, version picker, curated tools, Hot-Staging | `src/features/mods/README.md` |
| Aternos-style full Server File Manager & inline text/YAML editor | `src/features/files/README.md` |
| World switcher, creator, importer/exporter, Nether/End reset | `src/features/worlds/README.md` |
| Local hot-backups & Google Drive Cloud Backup UI | `src/features/backups/README.md` |
| Managed JDK provisioner, Cross-Play/JVM/Watchdog settings, raw editor | `src/features/config/README.md` |

## 3. Non-Negotiable Engineering Invariants
1. **Rust Production Safety:** ZERO `.unwrap()`, `.expect()`, `panic!()`, or `todo!()` outside `#[cfg(test)]` / `tests/`. Return `DomainResult<T>` mapped to `IpcError`.
2. **TypeScript Strictness:** `strict: true`, ZERO `any`. Keep `src/services/types.ts` 1:1 synchronized with Rust camelCase serde types.
3. **Atomic Hot-Backup Invariant:** Live backups MUST run through `run_hot_backup_protocol` (`save-off` -> `save-all flush` -> archive -> RAII `SaveOnGuard` Drop guaranteeing `save-on`).
4. **Live Mod/Plugin Safety:** Mutating `.jar` files while a server is running MUST go through `staging_service` (`.aethercore/staging/` + SQLite queue) and apply atomically during Safe Restart.
5. **Path & Archive Security:** Every archive entry and relative config/world path MUST pass `domain::security::sanitize_relative_path` + `ensure_contained_path`. Symlinks in archives are rejected.
6. **Minimalist UI Guardrail:** Warm Obsidian `#0C0D10` / `#14161B` / `#1B1E25`, hairline borders `rgba(255,255,255,0.07)`, semantic status colors only (Emerald/Amber/Rose), `tabular-nums` for telemetry.

## 4. Verification Commands
```bash
# Frontend strict typecheck + Vitest + Vite production build
npm run typecheck && npm run test && npm run build

# Rust tests + strict Clippy check
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
```

## 5. Human Documentation Map
- `docs/ARCHITECTURE.md` — Hexagonal architecture, Mermaid flow diagrams, ADRs
- `docs/SETUP_AND_BUILD.md` — Linux (`.deb`/`.AppImage`), Windows (`.msi`), macOS (`.dmg`) builds
- `docs/CROSSPLAY_AND_NETWORKING.md` — GeyserMC, Floodgate, ViaVersion, Rust client compat, Playit.gg & UPnP
- `docs/BACKUP_AND_GDRIVE.md` — Hot-backup protocol & Google Drive OAuth2 PKCE setup
- `docs/OPERATIONS_24_7.md` — 24/7 laptop hosting, Linux `logind.conf`, cooling, watchdog
- `docs/CONTRIBUTING.md` — Code standards, testing expectations, commit conventions
