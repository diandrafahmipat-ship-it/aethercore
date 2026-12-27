# Package: `src/features/mods`

## 1. Purpose
Provides live Mod & Plugin management: Modrinth & PaperMC Hangar search browser, 1-click curated world-performance/map installers, local `.jar` upload, Enable/Disable toggles, and the Smart Hot-Staging queue banner.

## 2. Public Interface / Exports
- `ModsPluginsTab` — Full addon browser, curated installer bar, installed list, and pending staged operations panel.

## 3. Dependencies & Data Flow
- Calls `api` (`listInstalledAddons`, `listStagedOperations`, `discardStagedOperation`, `searchRemoteAddons`, `installRemoteAddon`, `uploadLocalAddon`, `toggleAddon`, `removeAddon`, `installCuratedTool`, `restartServer`) and refreshes global pending counts.

## 4. Key Invariants & Edge Cases
- Users can browse, install, toggle, or delete addons **while the server is online**; mutations automatically appear in the Amber **Pending Changes — Apply on Safe Restart** queue without corrupting live JARs.

## 5. File Map
- `ModsPluginsTab.tsx` — Pending staging banner, curated performance tools, Modrinth/Hangar browser, and installed addons table.
