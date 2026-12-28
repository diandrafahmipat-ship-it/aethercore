# Package: `src/stores`

## 1. Purpose
Manages lightweight global client state (server inventory, active selection, workspace tab, real-time telemetry, bounded console log ring buffers, tunnel states, download/backup progress, and toast notifications) via Zustand.

## 2. Public Interface / Exports
- `useStudioStore` — Zustand store hook and `getState()` reducer entrypoint.
- `WorkspaceTab` — Union of main workspace tab IDs (`overview`, `network`, `mods`, `worlds`, `backups`, `config`).
- `ToastNotice` — Toast notification payload shape.

## 3. Dependencies & Data Flow
- Calls `src/services/api.ts` for initial hydration (`refreshServers`, `refreshSystemInfo`, `loadServerConsole`, `loadTunnelStatus`).
- Receives live pushes from `src/hooks/useTauriEvents.ts`.

## 4. Key Invariants & Edge Cases
- Per-server console buffers are capped at `2500` lines in UI memory so 24/7 sessions never leak browser heap.
- `pushConsoleLogBatch` ingests 60ms event batches from `src/hooks/useTauriEvents.ts` in a single state update so high-volume warning bursts never stutter the UI.
- Switching `selectedServerId` automatically hydrates recent console logs and tunnel state for the newly selected server.

## 5. File Map
- `useStudioStore.ts` — Zustand store definition, async loaders, and event reducers.
