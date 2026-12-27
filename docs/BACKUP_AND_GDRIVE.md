# Atomic Hot-Backup & Google Drive Cloud Sync Guide

## 1. Zero-Corruption Atomic Hot-Backup Protocol

Taking a naive file copy of a running Minecraft world risks chunk corruption because the JVM continuously flushes `.mca` region files mid-copy.

Whenever a backup runs while a server is **Online**, AetherCore strictly enforces this 4-step protocol:
1. **Pause Auto-Save (`save-off`):** Protected by Rust's RAII `SaveOnGuard`.
2. **Flush Dirty Chunks (`save-all flush`):** Awaits the server console acknowledgement (`Saved the game`) with a bounded 20-second safety timeout.
3. **Low-Priority Async Compression:** Streams the active world (`world`, `world_nether`, `world_the_end`) plus critical configs (`server.properties`, `ops.json`, `whitelist.json`, `config/`, Geyser & Floodgate configs) into `.tar.zst` (Zstd level 3) or `.zip`, skipping `session.lock`, on a background blocking thread pool.
4. **Guaranteed Re-Enable (`save-on`):** Even if compression fails (e.g., disk full) or the task cancels, `SaveOnGuard::drop` unconditionally sends `save-on` back to the JVM.

### 1-Click Restore Safety
Before restoring any local or Google Drive snapshot, AetherCore:
1. Gracefully stops the server if online.
2. Automatically creates a **Pre-Restore Safety Snapshot** (`PreRestoreSafety`).
3. Validates every archive entry against Zip-Slip / path-traversal / symlink escapes before extracting.

---

## 2. 1-Minute Setup: Google Drive Cloud Backup (OAuth 2.0 + PKCE)

AetherCore runs **100% locally by default** with zero login required. To enable automatic encrypted cloud backups to your personal Google Drive:

1. Open [Google Cloud Console](https://console.cloud.google.com/) and create (or select) a free project.
2. Go to **APIs & Services -> Library**, search for **Google Drive API**, and click **Enable**.
3. Go to **APIs & Services -> OAuth consent screen**:
   - Choose **External**, fill in App Name (`AetherCore`), and add your own Google email under **Test Users**.
4. Go to **APIs & Services -> Credentials -> + Create Credentials -> OAuth client ID**:
   - Application type: **Desktop app** (no client secret needed — AetherCore uses OAuth 2.0 + PKCE with localhost loopback).
   - Copy the generated **Client ID** (`xxxx.apps.googleusercontent.com`).
5. In AetherCore, open **Backups & Drive -> Cloud Backup (Google Drive)**:
   - Paste your **Client ID** and click **Connect Google Drive**.
   - Approve access in your browser (`drive.file` scope — AetherCore can ONLY view/manage files it creates inside `AetherCore Backups/<ServerName>`).
   - Enable **Auto-Sync to Google Drive** under the Local Hot-Backups policy card.

### Resumable Chunked Upload Reliability
Uploads stream in **8 MiB chunks** (`uploadType=resumable`) with HTTP `308 Resume Incomplete` tracking and exponential retry (2s, 4s, 8s) so multi-gigabyte worlds upload cleanly even over unstable home Wi-Fi.
