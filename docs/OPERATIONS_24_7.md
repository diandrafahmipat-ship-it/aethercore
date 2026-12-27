# 24/7 Laptop Hosting & Operations Guide

Running a Minecraft server 24/7 on a laptop (elementary OS, Ubuntu, Windows, or macOS) requires balancing performance, thermal longevity, and OS power management.

---

## 1. Built-In AetherCore 24/7 Protections

- **Crash Watchdog Auto-Restart:** Detects non-zero JVM exits and `OutOfMemoryError` crashes, saves a diagnostic report in `<server_dir>/crash-reports/aethercore-watchdog-*.log`, and restarts with exponential backoff (`5s -> 10s -> 20s -> 40s -> 60s`).
- **Scheduled Graceful Maintenance Restarts:** Configure a quiet off-peak time (e.g., `04:00`) in **Config & Engine**. AetherCore broadcasts automatic in-game warnings at `5 minutes`, `1 minute`, and `10 seconds` before performing a clean restart.
- **OS Anti-Sleep Inhibitor:** Automatically engages while any server runs:
  - **Linux:** `systemd-inhibit --what=idle:sleep --mode=block`
  - **Windows:** `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_AWAYMODE_REQUIRED)`
  - **macOS:** `caffeinate -di`
- **System Tray Mode:** Closing the AetherCore window minimizes it silently into the System Tray so servers keep running undisturbed.
- **Thermal Guard:** Polls hardware CPU temperature sensors every 2 seconds and displays an Amber warning toast whenever temperatures reach your threshold (default `85°C`).

---

## 2. Keeping a Linux Laptop Awake When the Lid Is Closed (`logind.conf`)

While `systemd-inhibit` prevents idle sleep, closing a laptop lid on Linux (`elementary OS` / `Ubuntu` / `Debian`) may still suspend unless configured in `systemd-logind`:

1. Edit `/etc/systemd/logind.conf`:
```bash
sudo nano /etc/systemd/logind.conf
```
2. Uncomment and set these lines (recommended: ignore lid close only when plugged into AC power):
```ini
HandleLidSwitch=suspend
HandleLidSwitchExternalPower=ignore
HandleLidSwitchDocked=ignore
```
3. Apply the change (note: restarts desktop session, save work first):
```bash
sudo systemctl restart systemd-logind
```

### Battery Health Tip for 24/7 Plugged-In Laptops
On ThinkPad, ASUS, Acer, or modern Linux kernels (`5.4+`), cap battery charging to **60%–80%** (via `tlp`, `asusctl`, or `/sys/class/power_supply/BAT0/charge_control_end_threshold`) to prevent battery swelling during 24/7 AC operation.

---

## 3. Smooth Rendering for Distant Players (Coords A & B)

When Player A is at `(0, 0)` and Player B explores `(8000, -5000)`:
1. **Use Paper, Purpur, or Folia** (Folia shines when many players are spread far apart because each region ticks on its own CPU thread).
2. **Pre-Generate Your World with Chunky:** In **Overview & Console**, select `Radius 5,000 blocks` and run Chunky once overnight. Reading pre-generated chunks from SSD takes microseconds compared to live terrain generation.
3. **Split View vs. Simulation Distance:** Keep `view-distance` at `12–16` for crisp horizons while setting `simulation-distance` to `6–8` so distant mob AI/redstone never drags down TPS.
4. **Select Generational ZGC (Java 21+):** Eliminates GC stop-the-world lag spikes during rapid Elytra flight.
