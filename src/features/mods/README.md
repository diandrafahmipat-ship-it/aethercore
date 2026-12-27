# Package: `src/features/mods`

## 1. Purpose
Provides live visual Mod & Plugin discovery and management across **Modrinth**, **PaperMC Hangar**, and **SpigotMC (Spiget)** with artwork thumbnails, exact-version vs. all-versions filtering, category pills, pagination, per-addon Files/Versions picker modal, 1-click curated installers (including LuckPerms, Chunky, Distant Horizons, BlueMap, Squaremap), local `.jar` upload, Enable/Disable toggles, and the Smart Hot-Staging queue banner.

## 2. Public Interface / Exports
- `ModsPluginsTab` — Full visual addon storefront, version/file selector modal, curated installer bar, installed list, and pending staged operations panel.

## 3. Dependencies & Data Flow
- Calls `api` (`listInstalledAddons`, `listStagedOperations`, `discardStagedOperation`, `searchRemoteAddons`, `listRemoteAddonVersions`, `installRemoteAddon`, `installRemoteAddonVersion`, `uploadLocalAddon`, `toggleAddon`, `removeAddon`, `installCuratedTool`, `restartServer`) and refreshes global pending counts.

## 4. Key Invariants & Edge Cases
- Automatically loads trending/popular addons on tab open (empty query sorted by downloads) so the storefront is immediately browsable.
- Users can toggle `"Khusus <mcVersion>"` vs `"Semua Versi"` globally and inside each addon's **Files / Versi** modal.
- Users can browse, install, toggle, or delete addons **while the server is online**; mutations automatically appear in the Amber **Pending Changes — Apply on Safe Restart** queue without corrupting live JARs.

## 5. File Map
- `ModsPluginsTab.tsx` — Pending staging banner, curated performance/role tools, Modrinth/Hangar/SpigotMC visual storefront, version modal, and installed addons table.
