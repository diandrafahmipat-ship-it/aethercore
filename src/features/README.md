# Package: `src/features`

## 1. Purpose
Groups domain-aligned feature slices matching the 6 primary AetherCore workspace tabs plus multi-server chrome and creation wizard.

## 2. Public Interface / Exports
- `servers/` — `ServerSidebar`, `ServerHeader`, `NewServerWizard`
- `console/` — `OverviewConsoleTab`
- `network/` — `NetworkPlayersTab`
- `mods/` — `ModsPluginsTab`
- `worlds/` — `WorldsTab`
- `backups/` — `BackupsDriveTab`
- `config/` — `ConfigEngineTab`

## 3. Dependencies & Data Flow
- Each slice imports primitives from `src/components`, IPC methods from `src/services/api.ts`, and live state from `src/stores/useStudioStore.ts`.
- Assembled cleanly in `src/App.tsx`.

## 4. Key Invariants & Edge Cases
- Feature slices do not cross-import internal components from sibling slices; shared state flows through Zustand (`useStudioStore`) and shared primitives live in `src/components`.

## 5. File Map
- `servers/` — Sidebar, header, and 3-step server wizard.
- `console/` — Connection Share Card, hardware telemetry, Chunky bar, and virtualized console.
- `network/` — Playit.gg/UPnP/Relay tunnel manager and live player controls.
- `mods/` — Modrinth/Hangar browser, curated tools, and Smart Hot-Staging panel.
- `worlds/` — World switcher, creator, import/export, and Nether/End resetter.
- `backups/` — Local atomic hot-backups and Google Drive PKCE cloud sync.
- `config/` — Temurin JDK provisioner, Cross-Play/JVM/24-7 visual editors, and raw config editor.
