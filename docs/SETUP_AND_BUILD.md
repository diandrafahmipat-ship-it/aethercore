# Setup & Cross-Platform Build Guide

AetherCore builds natively for **Linux** (`.deb`, `.AppImage`), **Windows 10/11** (`.msi`, `.exe`), and **macOS** (`.dmg`), and integrates automatically with **Linux Application Search** (elementary OS / GNOME / KDE / XFCE) and **Windows Start Menu / Windows Search** so you never need to open a terminal to launch it.

## Prerequisites (All Platforms)
- **Rust:** `1.80+` (`rustup` recommended)
- **Node.js:** `20+` or `22+` (`npm`)
- **Java:** Optional — AetherCore automatically downloads SHA256-verified **Eclipse Temurin JDK 21/22** at runtime if none is installed.

---

## 1. Linux (elementary OS / Ubuntu / Debian / Arch)

### Debian / Ubuntu / elementary OS
```bash
sudo apt-get update && sudo apt-get install -y \
  libwebkit2gtk-4.1-dev \
  build-essential \
  curl \
  wget \
  file \
  libxdo-dev \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  patchelf \
  pkg-config \
  libgtk-3-dev \
  libdbus-1-dev
```

### Arch Linux / Manjaro / EndeavourOS
```bash
sudo pacman -S --needed \
  webkit2gtk-4.1 \
  base-devel \
  curl \
  wget \
  file \
  openssl \
  appmenu-gtk-module \
  libappindicator-gtk3 \
  librsvg \
  xdotool
```

### Option A — Install Directly into Linux Application Search (No `sudo` Needed)
```bash
npm install
npm run install:linux

# Optional: also auto-launch on login for 24/7 hosting
bash scripts/install-desktop.sh --autostart
```
This builds the release binary into `~/.local/bin/aethercore`, installs icons into `~/.local/share/icons/hicolor/`, registers `~/.local/share/applications/aethercore.desktop` (searchable by `AetherCore`, `Minecraft`, `Server`, `Geyser`, `Bedrock`), and refreshes desktop/icon caches immediately.

To uninstall later:
```bash
npm run uninstall:linux
```

### Option B — Build & Install System-Wide `.deb` Package (Debian / Ubuntu / elementary OS)
```bash
npm install
npm run tauri build -- --bundles deb
sudo apt install ./src-tauri/target/release/bundle/deb/AetherCore_1.0.0_amd64.deb
```
The `.deb` package uses [`src-tauri/linux/aethercore.desktop`](../src-tauri/linux/aethercore.desktop) and [`src-tauri/linux/post-install.sh`](../src-tauri/linux/post-install.sh) to register AetherCore globally in `/usr/share/applications/` and refresh desktop search automatically.

### Development Mode
```bash
npm run tauri dev
```

> **Note for elementary OS / Wayland:** If WebKitGTK experiences GPU compositing flicker on hybrid Intel/NVIDIA laptops, launch with:
> `WEBKIT_DISABLE_DMABUF_RENDERER=1 npm run tauri dev`

---

## 2. Windows 10 / 11 (Start Menu & Windows Search)

1. Install **Visual Studio Build Tools 2022** with the **Desktop development with C++** workload.
2. Install **WebView2 Runtime** (pre-installed on Windows 11).
3. Install **Rustup** (MSVC toolchain) and **Node.js 22 LTS**.

### Option A — Build & Run Native NSIS `.exe` / `.msi` Installer (Recommended)
```powershell
npm install
npm run tauri build
```
Run `src-tauri\target\release\bundle\nsis\AetherCore_1.0.0_x64-setup.exe` (or the `.msi` under `bundle\msi\`). It installs per-user without Admin prompts and automatically creates **Start Menu**, **Windows Search**, and **Desktop** shortcuts.

### Option B — 1-Click Direct Source Install into Start Menu & Windows Search
```powershell
npm install
npm run install:windows

# Optional: also auto-launch on Windows login for 24/7 hosting
powershell -ExecutionPolicy Bypass -File scripts/install-desktop.ps1 -Autostart
```
Installs `AetherCore.exe` to `%LOCALAPPDATA%\Programs\AetherCore\`, creates shortcuts in Start Menu (`%APPDATA%\Microsoft\Windows\Start Menu\Programs\AetherCore.lnk`) and Desktop, and registers `App Paths` so even `Win+R` → `aethercore` works directly.

To uninstall later:
```powershell
npm run uninstall:windows
```

---

## 3. macOS (Apple Silicon & Intel — `.dmg`)

1. Install Xcode Command Line Tools:
```bash
xcode-select --install
```
2. Install Rust (`rustup`) and Node.js 22.
3. Build:
```bash
npm install
npm run tauri build
```
Drag `AetherCore.app` from `src-tauri/target/release/bundle/dmg/` into `/Applications` so Spotlight indexes it immediately.

---

## 4. Verification Checklist Before Release
```bash
npm run typecheck
npm run test
npm run build
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
```
