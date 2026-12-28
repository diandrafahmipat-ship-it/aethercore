# Package: `src-tauri/src/infrastructure/telemetry`

## 1. Purpose
Samples real-time host hardware/thermal metrics (`sysinfo`) and parses structured operational signals (TPS, MSPT, Bedrock/Java players, Chunky progress, save-all flush, crashes) from live Minecraft server logs.

## 2. Public Interface / Exports
- `hardware::HardwareMonitor` — `sample`, `sample_process`, and `recommended_ram_bounds_mb` collecting CPU%, RAM, free disk GB, and CPU temperature sensors.
- `log_parser::{ParsedLogSignal, strip_ansi, detect_log_level, parse_log_signal}` — ANSI sanitizer and compiled-once regex detectors for Minecraft server output.

## 3. Dependencies & Data Flow
- Uses `sysinfo` and `regex` (`std::sync::OnceLock` for zero-cost regex reuse without `.unwrap()`).
- Consumed by `infrastructure::process::runner` (per-line parsing) and `application::app_service` (2-second telemetry broadcast loop).

## 4. Key Invariants & Edge Cases
- Thermal sensor filtering ignores bogus readings outside `5°C..=130°C` and prefers CPU/Package/Tctl/Coretemp labels.
- `recommended_ram_bounds_mb` reserves at least 25% or `2.5 GB` for the host OS so 24/7 laptops never lock up.
- Player platform classification identifies Bedrock players via the active Floodgate `username_prefix` (default `.`).
- Detects Geyser's live external NetherNet signaling registration (`Registered with the external signaling service. Players can join at https://...`) to publish zero-website Direct WebRTC P2P Bedrock endpoints automatically.
- Flags deterministic startup errors (Java version mismatch, port collisions, `Failed to load datapacks`, `Registry loading errors:`) as `FatalCrash` so Watchdog reports the exact error instead of crash-looping.

## 5. File Map
- `mod.rs` — Exports telemetry submodules.
- `hardware.rs` — Cross-platform host CPU/RAM/Disk/Thermal and per-PID process monitor.
- `log_parser.rs` — ANSI stripper, log level detector, and TPS/Player/Chunky/NetherNet/Save/Crash parser.
