# Package: `src/features/config`

## 1. Purpose
Exposes visual configuration editors for Managed Eclipse Temurin JDK provisioning, Universal Cross-Play & Rust Client Compatibility, RAM/JVM/Chunk distance optimization, 24/7 Watchdog/Anti-Sleep/Thermal settings, plus a direct raw config file editor.

## 2. Public Interface / Exports
- `ConfigEngineTab` — Structured visual settings form synchronized with disk configs plus direct editor for `server.properties`, `Geyser/config.yml`, `floodgate/config.yml`, and `paper-*.yml`.

## 3. Dependencies & Data Flow
- Calls `api` (`updateServerConfig`, `provisionJavaRuntime`, `listConfigFiles`, `readConfigFile`, `writeConfigFile`) and syncs with `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Configuration saves remain accessible even while a server is running, synchronizing disk configs cleanly without interrupting gameplay.
- Raw file selection is constrained to allowlisted relative config files validated by backend path-containment guards.

## 5. File Map
- `ConfigEngineTab.tsx` — Managed JDK provisioner, visual Cross-Play/JVM/24-7 config sections, and monospace raw file editor.
