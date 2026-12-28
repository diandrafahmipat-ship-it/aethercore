# Package: `src/features/console`

## 1. Purpose
Provides the primary Overview & Live Console workspace: Connection Share Card, real-time TPS/Hardware/Thermal telemetry strip, Chunky pre-generator controls, virtualized interactive terminal, and 1-click diagnostic log copying (`Salin Semua Log` & `Salin Error`).

## 2. Public Interface / Exports
- `OverviewConsoleTab` — Full dashboard tab for the currently selected server.
- `formatDiagnosticLogReport`, `copyTextWithFallback` (`logExport.ts`) — Formats full or error-only diagnostic log bundles and copies resiliently with WebKitGTK textarea fallback.

## 3. Dependencies & Data Flow
- Uses `@tanstack/react-virtual` for smooth rendering of thousands of log rows, `api` (`sendConsoleCommand`, `exportConsoleLogs`, `startChunkyPregen`, `cancelChunkyPregen`), `soundEngine`, and `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Connection Share Card defaults to **AetherNet Mandiri (Zero-Website)** — showing **Java / TLauncher / Rust (Public Global)** (`*.e4mc.link` or Direct IPv4), **Bedrock HP / PC (Direct P2P Global)** (`*.wdn.gg` Port `443` via WebRTC P2P), live Edge RTT + NAT badges, and compact 1-click **LAN 1 Wi-Fi (1 ms)** / Direct IPv4 / Direct IPv6 copy pills with zero Playit.gg claim clutter unless legacy Playit mode is explicitly chosen.
- Console supports level filters (`ALL`, `INFO`, `WARN`, `ERROR`), text search, follow-tail toggle, Arrow Up/Down command history, 1-click **Salin Semua Log** / **Salin Error**, and file export without freezing the UI.

## 5. File Map
- `OverviewConsoleTab.tsx` — Connection card, telemetry grid, Chunky bar, and virtualized interactive console.
- `logExport.ts` — Diagnostic log bundle formatter and cross-platform clipboard copy helper.
