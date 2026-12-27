#!/usr/bin/env bash
set -euo pipefail

# AetherCore Linux Desktop Integration Installer
# Registers AetherCore in your Linux Application Launcher (elementary OS, GNOME, KDE, XFCE, Rofi)
# so you can launch it directly from system search without opening a terminal.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

BIN_DIR="${HOME}/.local/bin"
APPS_DIR="${HOME}/.local/share/applications"
ICON_BASE="${HOME}/.local/share/icons/hicolor"
AUTOSTART_DIR="${HOME}/.config/autostart"

TARGET_BIN="${BIN_DIR}/aethercore"
DESKTOP_FILE="${APPS_DIR}/aethercore.desktop"
AUTOSTART_FILE="${AUTOSTART_DIR}/aethercore.desktop"

DO_UNINSTALL=false
SKIP_BUILD=false
ENABLE_AUTOSTART=false

for arg in "$@"; do
  case "$arg" in
    --uninstall) DO_UNINSTALL=true ;;
    --skip-build) SKIP_BUILD=true ;;
    --autostart) ENABLE_AUTOSTART=true ;;
    -h|--help)
      echo "Usage: $0 [--skip-build] [--autostart] [--uninstall]"
      echo "  --skip-build   Use existing release binary without rebuilding"
      echo "  --autostart    Also launch AetherCore automatically on login (ideal for 24/7 hosting)"
      echo "  --uninstall    Remove AetherCore desktop entry, icons, and installed binary"
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 1
      ;;
  esac
done

refresh_caches() {
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q "${APPS_DIR}" || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f "${ICON_BASE}" || true
  fi
}

if [ "${DO_UNINSTALL}" = true ]; then
  echo "[AetherCore] Removing desktop integration..."
  rm -f "${TARGET_BIN}" "${DESKTOP_FILE}" "${AUTOSTART_FILE}"
  rm -f \
    "${ICON_BASE}/32x32/apps/aethercore.png" \
    "${ICON_BASE}/128x128/apps/aethercore.png" \
    "${ICON_BASE}/256x256/apps/aethercore.png" \
    "${ICON_BASE}/scalable/apps/aethercore.svg"
  refresh_caches
  echo "[AetherCore] Uninstalled cleanly from Application Launcher."
  exit 0
fi

RELEASE_BIN="${PROJECT_ROOT}/src-tauri/target/release/aethercore"

if [ "${SKIP_BUILD}" = false ] || [ ! -x "${RELEASE_BIN}" ]; then
  echo "[AetherCore] Building frontend & native Rust release binary..."
  (cd "${PROJECT_ROOT}" && npm run build)
  (cd "${PROJECT_ROOT}/src-tauri" && cargo build --release)
fi

if [ ! -x "${RELEASE_BIN}" ]; then
  echo "[AetherCore] Error: release binary not found at ${RELEASE_BIN}" >&2
  exit 1
fi

echo "[AetherCore] Installing binary to ${TARGET_BIN}..."
mkdir -p "${BIN_DIR}" "${APPS_DIR}" \
  "${ICON_BASE}/32x32/apps" \
  "${ICON_BASE}/128x128/apps" \
  "${ICON_BASE}/256x256/apps" \
  "${ICON_BASE}/scalable/apps"

install -m 0755 "${RELEASE_BIN}" "${TARGET_BIN}"

echo "[AetherCore] Installing application icons..."
install -m 0644 "${PROJECT_ROOT}/src-tauri/icons/32x32.png" "${ICON_BASE}/32x32/apps/aethercore.png"
install -m 0644 "${PROJECT_ROOT}/src-tauri/icons/128x128.png" "${ICON_BASE}/128x128/apps/aethercore.png"
install -m 0644 "${PROJECT_ROOT}/src-tauri/icons/icon.png" "${ICON_BASE}/256x256/apps/aethercore.png"
if [ -f "${PROJECT_ROOT}/public/favicon.svg" ]; then
  install -m 0644 "${PROJECT_ROOT}/public/favicon.svg" "${ICON_BASE}/scalable/apps/aethercore.svg"
fi

echo "[AetherCore] Creating desktop launcher entry at ${DESKTOP_FILE}..."
cat > "${DESKTOP_FILE}" <<EOF
[Desktop Entry]
Type=Application
Version=1.0
Name=AetherCore
GenericName=Minecraft Universal Server Studio
Comment=24/7 Cross-Play Minecraft Server Studio (Java, Bedrock, Rust)
Keywords=aethercore;minecraft;server;paper;purpur;folia;geyser;floodgate;bedrock;java;playit;host;gaming;
Categories=Game;Utility;Network;
Exec=env WEBKIT_DISABLE_DMABUF_RENDERER=1 ${TARGET_BIN}
Icon=aethercore
Terminal=false
StartupNotify=true
StartupWMClass=aethercore
EOF
chmod 0644 "${DESKTOP_FILE}"

if [ "${ENABLE_AUTOSTART}" = true ]; then
  echo "[AetherCore] Enabling autostart on login at ${AUTOSTART_FILE}..."
  mkdir -p "${AUTOSTART_DIR}"
  cp "${DESKTOP_FILE}" "${AUTOSTART_FILE}"
fi

refresh_caches

if command -v desktop-file-validate >/dev/null 2>&1; then
  desktop-file-validate "${DESKTOP_FILE}"
  echo "[AetherCore] Validated ${DESKTOP_FILE} with desktop-file-validate."
fi

echo ""
echo "✓ AetherCore installed cleanly!"
echo "  Tekan Super/Applications di Linux lalu cari 'AetherCore' atau 'Minecraft' untuk membuka tanpa terminal."
