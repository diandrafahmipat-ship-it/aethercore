# Package: `src/features/servers`

## 1. Purpose
Implements multi-server navigation, primary lifecycle actions, and the 3-step Universal Server Creation Wizard.

## 2. Public Interface / Exports
- `ServerSidebar` — Slim 252px left server list with live status dots, pending change counts, quick duplicate/delete, download progress bar, and pinned host CPU/RAM/Thermal/Java summary.
- `ServerHeader` — Active server header with Engine+Version badge, Play/Stop/Restart/Kill buttons, Pending Changes Safe-Restart CTA, and workspace tab navigation.
- `NewServerWizard` — 3-step modal wizard (Engine & Version -> Universal Cross-Play Preset & Network -> RAM/JVM/Chunk Optimization).

## 3. Dependencies & Data Flow
- Uses `api` (`listServers`, `fetchEngineVersions`, `getRamRecommendation`, `createServer`, `duplicateServer`, `deleteServer`, `startServer`, `stopServer`, `restartServer`, `killServer`) and `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Duplicate and delete buttons only appear when a server is `offline` to protect live world integrity.
- Wizard defaults to Paper + Universal Cross-Play enabled + Playit.gg tunnel + Generational ZGC + host-safe RAM ceiling.

## 5. File Map
- `ServerSidebar.tsx` — Left navigation rail and host telemetry footer.
- `ServerHeader.tsx` — Action header, Safe Restart staging banner, and tab bar.
- `NewServerWizard.tsx` — 3-step server creation modal wizard.
