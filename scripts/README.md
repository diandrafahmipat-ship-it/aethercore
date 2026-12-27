# Package: `scripts`

## 1. Purpose
Provides 1-click desktop launcher registration scripts for Linux and Windows so AetherCore appears immediately in system application search without using a terminal.

## 2. Public Interface / Exports
- `install-desktop.sh` — Installs release binary (`~/.local/bin/aethercore`), hicolor icons, and `~/.local/share/applications/aethercore.desktop` (with `--skip-build`, `--autostart`, `--uninstall`).
- `install-desktop.ps1` — Installs release binary (`%LOCALAPPDATA%\Programs\AetherCore\AetherCore.exe`), Start Menu & Desktop `.lnk` shortcuts, and `App Paths` registry key (with `-SkipBuild`, `-Autostart`, `-Uninstall`).

## 3. Dependencies & Data Flow
- Invoked directly or via npm scripts (`npm run install:linux`, `npm run uninstall:linux`, `npm run install:windows`, `npm run uninstall:windows`).
- Consumes `src-tauri/target/release/aethercore[.exe]` and icons under `src-tauri/icons/` and `public/favicon.svg`.

## 4. Key Invariants & Edge Cases
- Both scripts require zero administrator/`sudo` elevation by installing into standard per-user launcher directories indexed by OS search.
- Running with `--uninstall` / `-Uninstall` cleanly removes all binaries, shortcuts, icons, and optional autostart entries.

## 5. File Map
- `install-desktop.sh` — Linux Freedesktop `.desktop` + icon cache installer/uninstaller.
- `install-desktop.ps1` — Windows Start Menu, Desktop, Windows Search, and `Win+R` App Paths installer/uninstaller.
