# Package: `src/features/console`

## 1. Purpose
Provides the primary Overview & Live Console workspace: Connection Share Card, real-time TPS/Hardware/Thermal telemetry strip, Chunky pre-generator controls, virtualized interactive terminal, and 1-click diagnostic log copying (`Salin Semua Log` & `Salin Error`).

## 2. Public Interface / Exports
- `OverviewConsoleTab` — Full dashboard tab for the currently selected server.
- `formatDiagnosticLogReport`, `copyTextWithFallback` (`logExport.ts`) — Formats full or error-only diagnostic log bundles and copies resiliently with WebKitGTK textarea fallback.

## 3. Dependencies & Data Flow
- Uses `@tanstack/react-virtual` for smooth rendering of thousands of log rows, `api` (`sendConsoleCommand`, `exportConsoleLogs`, `startChunkyPregen`, `cancelChunkyPregen`), `soundEngine`, and `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Connection Share Card clearly separates **Java / Rust Client (Horizon)** (`host:port`) from **Bedrock (Mobile/PC)** (`host` + `UDP port`) with 1-click clipboard copy.
- Console supports level filters (`ALL`, `INFO`, `WARN`, `ERROR`), text search, follow-tail toggle, Arrow Up/Down command history, 1-click **Salin Semua Log** / **Salin Error**, and file export without freezing the UI.

## 5. File Map
- `OverviewConsoleTab.tsx` — Connection card, telemetry grid, Chunky bar, and virtualized interactive console.
- `logExport.ts` — Diagnostic log bundle formatter and cross-platform clipboard copy helper.
