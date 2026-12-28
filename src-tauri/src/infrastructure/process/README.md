# Package: `src-tauri/src/infrastructure/process`

## 1. Purpose
Manages JVM discovery & Eclipse Temurin JDK auto-provisioning, GC flag tuning, async Minecraft server process execution with log rotation, and cross-platform OS anti-sleep hooks.

## 2. Public Interface / Exports
- `jvm_provisioner::{detect_java_runtimes, probe_java_binary, parse_java_major, required_java_major, select_best_java, provision_temurin_jdk}` — Maps Minecraft versions to required Java (`25` for MC `26.1+`, `21` for `1.20.5–1.21.x`, `17` for older), selects compatible runtimes, and downloads compact (~55 MB) SHA256-verified JREs via Cloudflare-backed Azul Zulu JRE primary mirror with Adoptium Eclipse Temurin JRE/JDK fallback.
- `jvm_flags::build_jvm_flags` — Produces Java-version-safe Generational ZGC, Aikar's G1GC, or Low-RAM Laptop flags clamped to safe host RAM bounds.
- `runner::{RunningServerHandle, RunnerObserver, ConsoleLogStore, spawn_jvm_server, wait_for_save_flush}` — Spawns JVM, pipes stdin/stdout/stderr, rotates 10 MiB log files, tracks players/TPS/Chunky, and notifies `save-all flush` waiters.
- `anti_sleep::AntiSleepController` — Reference-counted OS sleep inhibitor (`systemd-inhibit` / `SetThreadExecutionState` / `caffeinate`).

## 3. Dependencies & Data Flow
- Uses `tokio::process`, `flate2`/`tar`/`zip` (for JDK extraction), `providers::http::HttpClient`, and `telemetry::log_parser`.
- Reports log lines, status transitions, and exits back to `application::app_service` through `RunnerObserver`.

## 4. Key Invariants & Edge Cases
- `AntiSleepController::drop` always terminates spawned OS inhibitor helpers cleanly.
- `build_jvm_flags` omits `-XX:+ZGenerational` on Java 24/25+ (where Generational ZGC is the sole default mode per JEP 490), passes `-XX:+ZGenerational` only on Java 21–23, enables `-XX:SoftMaxHeapSize` (~75% of Xmx) + `-XX:+ZUncommit` + `-XX:ZUncommitDelay=30` (without `-XX:+AlwaysPreTouch`) so laptops never swap-thrash, and falls back to Aikar's G1GC below Java 21.
- `spawn_jvm_server` streams logs through a dedicated persistent buffered file writer (`BufWriter`, 200ms flush, 10 MiB rotation) so high-volume Forge/entity warning bursts never stall stdout/stderr piping, and sets `CREATE_NO_WINDOW` on Windows and `kill_on_drop(true)` everywhere.

## 5. File Map
- `mod.rs` — Exports process submodules.
- `jvm_provisioner.rs` — Local JDK scanner and Adoptium Eclipse Temurin downloader/extractor.
- `jvm_flags.rs` — GC preset flag builder and safe RAM clamping.
- `runner.rs` — Async JVM child manager, ring-buffer console store, log rotation, and signal dispatch.
- `anti_sleep.rs` — Cross-platform OS sleep prevention controller.
