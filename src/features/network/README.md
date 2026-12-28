# Package: `src/features/network`

## 1. Purpose
Provides the 4-mode Public Connectivity & Tunnel Manager (**AetherNet Mandiri — Zero-Website**, Direct IPv4/IPv6 0-Relay, Custom Relay/VPS, and optional Playit.gg), real-time NAT/Edge/RTT diagnostics, Live Player Manager with automatic Bedrock vs. Java/Custom identification, and the granular Role & Permission System (`Owner`, `Admin`, `Moderator`, `Survival`, and Custom Roles).

## 2. Public Interface / Exports
- `NetworkPlayersTab` — Network mode switcher (`aether-direct` default), live STUN NAT topology & nearest QUIC edge telemetry cards, port/ping diagnostics, live player moderation table, and embedded role manager.
- `RolesPermissionsPanel` — Role CRUD, per-permission toggles, 1-click LuckPerms installer, and Java/TLauncher/`.Bedrock` player role assignments with live console sync.

## 3. Dependencies & Data Flow
- Calls `api` (`updateServerConfig`, `startTunnel`, `stopTunnel`, `checkServerPorts`, `playerAction`, `getServerRolesState`, `upsertServerRole`, `deleteServerRole`, `assignPlayerRole`, `removePlayerRole`, `syncServerRoles`, `installLuckperms`, `openExternalUrl`) and reads `tunnelStatus` + `serverMetrics` from `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Defaults to `aether-direct` (**AetherNet Mandiri** — zero website, zero claim link, zero client VPN); Playit.gg claim controls only appear if the user explicitly selects legacy `playit-tunnel`.
- Online player rows display a **Bedrock** badge when matched by Floodgate's prefix and **Java / Custom** otherwise, with quick OP/De-OP/TP/Kick/Ban actions.
- `Owner` role is always unrestricted (`*` + OP); general unassigned players remain regular `Survival` with zero cheats.

## 5. File Map
- `NetworkPlayersTab.tsx` — AetherNet connectivity manager, NAT/edge diagnostics, port/latency checker, and live player moderation UI.
- `RolesPermissionsPanel.tsx` — Owner/Admin/Moderator/Survival & custom role editor and player assignment UI.
