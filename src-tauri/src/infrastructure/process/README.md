# Package: `src-tauri/src/infrastructure/process`

## 1. Purpose
Manages JVM discovery & Eclipse Temurin JDK auto-provisioning, GC flag tuning, async Minecraft server process execution with log rotation, and cross-platform OS anti-sleep hooks.

## 2. Public Interface / Exports
- `jvm_provisioner::{detect_java_runtimes, probe_java_binary, parse_java_major, provision_temurin_jdk}` — Scans host/managed Java installations and downloads SHA256-verified Temurin JDK 17/21/22 from Adoptium.
- `jvm_flags::build_jvm_flags` — Produces Generational ZGC, Aikar's G1GC, or Low-RAM Laptop flags clamped to safe host RAM bounds.
- `runner::{RunningServerHandle, RunnerObserver, ConsoleLogStore, spawn_jvm_server, wait_for_save_flush}` — Spawns JVM, pipes stdin/stdout/stderr, rotates 10 MiB log files, tracks players/TPS/Chunky, and notifies `save-all flush` waiters.
- `anti_sleep::AntiSleepController` — Reference-counted OS sleep inhibitor (`systemd-inhibit` / `SetThreadExecutionState` / `caffeinate`).

## 3. Dependencies & Data Flow
- Uses `tokio::process`, `flate2`/`tar`/`zip` (for JDK extraction), `providers::http::HttpClient`, and `telemetry::log_parser`.
- Reports log lines, status transitions, and exits back to `application::app_service` through `RunnerObserver`.

## 4. Key Invariants & Edge Cases
- `AntiSleepController::drop` always terminates spawned OS inhibitor helpers cleanly.
- `build_jvm_flags` automatically falls back from Generational ZGC to Aikar's G1GC if the selected Java major version is `< 21`.
- `spawn_jvm_server` sets `CREATE_NO_WINDOW` on Windows and `kill_on_drop(true)` everywhere.

## 5. File Map
- `mod.rs` — Exports process submodules.
- `jvm_provisioner.rs` — Local JDK scanner and Adoptium Eclipse Temurin downloader/extractor.
- `jvm_flags.rs` — GC preset flag builder and safe RAM clamping.
- `runner.rs` — Async JVM child manager, ring-buffer console store, log rotation, and signal dispatch.
- `anti_sleep.rs` — Cross-platform OS sleep prevention controller.
