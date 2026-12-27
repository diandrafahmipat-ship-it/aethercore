# Package: `src/features/worlds`

## 1. Purpose
Manages multiple Minecraft worlds per server: disk usage breakdown across Overworld/Nether/End, world creation, world switching with automatic safety backups, `.zip`/folder import, `.zip` export, and independent Nether/End resets.

## 2. Public Interface / Exports
- `WorldsTab` — World inventory cards, creation form, import/export actions, and dimension reset triggers.

## 3. Dependencies & Data Flow
- Calls `api` (`listWorlds`, `createWorld`, `switchWorld`, `importWorld`, `exportWorld`, `resetWorldDimension`, `pickWorldSource`, `pickSavePath`) and updates `useStudioStore`.

## 4. Key Invariants & Edge Cases
- World switching and Nether/End resets are disabled while the server is online to prevent region corruption.
- Safety backup before switching worlds is enabled by default.

## 5. File Map
- `WorldsTab.tsx` — Multi-world dashboard, create world drawer, and dimension disk breakdown cards.
