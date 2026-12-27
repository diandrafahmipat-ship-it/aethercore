# Package: `src/features/console`

## 1. Purpose
Provides the primary Overview & Live Console workspace: Connection Share Card, real-time TPS/Hardware/Thermal telemetry strip, Chunky pre-generator controls, and a virtualized interactive terminal.

## 2. Public Interface / Exports
- `OverviewConsoleTab` — Full dashboard tab for the currently selected server.

## 3. Dependencies & Data Flow
- Uses `@tanstack/react-virtual` for smooth rendering of thousands of log rows, `api` (`sendConsoleCommand`, `exportConsoleLogs`, `startChunkyPregen`, `cancelChunkyPregen`), and `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Connection Share Card clearly separates **Java / Rust Client (Horizon)** (`host:port`) from **Bedrock (Mobile/PC)** (`host` + `UDP port`) with 1-click clipboard copy.
- Console supports level filters (`ALL`, `INFO`, `WARN`, `ERROR`), text search, follow-tail toggle, Arrow Up/Down command history, and log export without freezing the UI.

## 5. File Map
- `OverviewConsoleTab.tsx` — Connection card, telemetry grid, Chunky bar, and virtualized interactive console.
