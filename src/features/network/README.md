# Package: `src/features/network`

## 1. Purpose
Provides the 3-mode Public Connectivity & Tunnel Manager (Playit.gg, Direct/Auto-UPnP, Custom Relay), local port/RTT diagnostics, and Live Player Manager with automatic Bedrock vs. Java/Custom identification.

## 2. Public Interface / Exports
- `NetworkPlayersTab` — Network mode switcher, tunnel lifecycle controls, port check UI, and live player moderation table.

## 3. Dependencies & Data Flow
- Calls `api` (`updateServerConfig`, `startTunnel`, `stopTunnel`, `checkServerPorts`, `playerAction`, `openExternalUrl`) and reads `tunnelStatus` + `serverMetrics` from `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Displays Playit.gg first-time Claim URL directly with a 1-click external browser button whenever an unclaimed agent emits a claim token.
- Online player rows display a **Bedrock** badge when matched by Floodgate's prefix and **Java / Custom** otherwise, with quick OP/De-OP/TP/Kick/Ban actions.

## 5. File Map
- `NetworkPlayersTab.tsx` — Tunnel manager, port/latency diagnostics, and live player moderation UI.
