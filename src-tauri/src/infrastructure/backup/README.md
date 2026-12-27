# Package: `src-tauri/src/infrastructure/backup`

## 1. Purpose
Implements fast Zstd (`.tar.zst`) and ZIP backup archival/extraction with strict security checks, deterministic retention pruning, encrypted OS/vault secret storage, and Google Drive OAuth 2.0 + PKCE resumable chunked cloud sync.

## 2. Public Interface / Exports
- `archiver::{ArchiveArtifact, collect_backup_targets, create_backup_archive, extract_archive_safely, export_world_zip, compute_file_artifact}` — Streaming archive creation & path-safe extraction.
- `retention::select_backups_to_prune` — Deterministic retention selector enforcing both max backup count and max disk quota bytes.
- `secret_store::HybridSecretStore` — `SecretStore` implementation using OS Keyring first with AES-256-GCM local vault fallback.
- `gdrive::{PkceAuthSession, begin_pkce_oauth_flow, complete_pkce_oauth_flow, clear_gdrive_tokens, get_valid_access_token, ensure_drive_folder, resumable_upload_file, list_remote_backups, download_remote_backup, delete_remote_file}` — Google Drive OAuth 2.0 PKCE & 8 MiB chunked uploader.

## 3. Dependencies & Data Flow
- Uses `zstd`, `tar`, `zip`, `walkdir`, `sha2`, `aes-gcm`, `keyring`, `rand`, `base64`, and `providers::http::HttpClient`.
- Orchestrated by `application::backup_service` and `application::world_service`.

## 4. Key Invariants & Edge Cases
- **Zero Zip-Slip / Symlink Escape:** `extract_archive_safely` rejects every archive containing symlinks, hard links, `..`, or absolute paths.
- **No `session.lock` Locking:** Archiver always skips `session.lock` and `.tmp` files so hot backups succeed on Windows & Linux.
- **Preserve Newest Snapshot:** `select_backups_to_prune` NEVER deletes the single most recent backup even if its size exceeds the configured quota.
- **Resumable Upload Alignment:** Chunk size is strictly `8 MiB` (multiple of 256 KiB required by Google Drive API) with exponential backoff on HTTP 5xx/network faults.

## 5. File Map
- `mod.rs` — Exports backup submodules.
- `archiver.rs` — Zstd/ZIP creator, Zip-Slip-proof extractor, world zip exporter, SHA256 calculator.
- `retention.rs` — Count + byte-quota retention pruner.
- `secret_store.rs` — OS Keyring + AES-256-GCM fallback vault (`0o600` permissions on Unix).
- `gdrive.rs` — Localhost loopback OAuth 2.0 PKCE auth, token auto-refresh, folder provisioning, resumable chunked upload, download & remote prune.
