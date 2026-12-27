# Package: `src/features/backups`

## 1. Purpose
Provides local atomic hot-backup management, schedule & retention policy controls, 1-click safety restore, and optional Google Drive OAuth 2.0 + PKCE cloud backup sync and restore.

## 2. Public Interface / Exports
- `BackupsDriveTab` — Dual-pane workspace switching between **Local Hot-Backups** and **Cloud Backup (Google Drive)** with live progress tracking.

## 3. Dependencies & Data Flow
- Calls `api` (`listBackups`, `createBackup`, `restoreBackup`, `deleteBackup`, `getGdriveConfig`, `saveGdriveConfig`, `connectGdrive`, `disconnectGdrive`, `syncBackupToGdrive`, `listGdriveBackups`, `restoreFromGdrive`) and subscribes to `backupProgress` in `useStudioStore`.

## 4. Key Invariants & Edge Cases
- Works 100% locally out of the box with zero sign-in required; Google Drive integration is strictly opt-in.
- Both local and cloud restores require confirmation and rely on backend pre-restore safety snapshots.

## 5. File Map
- `BackupsDriveTab.tsx` — Local snapshots, retention policy editor, live progress bar, and Google Drive PKCE sync/restore UI.
