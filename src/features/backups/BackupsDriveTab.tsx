import { useCallback, useEffect, useState } from 'react';
import {
  Archive,
  CheckCircle2,
  Cloud,
  CloudDownload,
  CloudOff,
  CloudUpload,
  ExternalLink,
  HardDrive,
  History,
  Loader2,
  RefreshCw,
  ShieldCheck,
  Trash2,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import type {
  BackupFormat,
  BackupRecord,
  CloudBackupItem,
  GoogleDriveConfig,
  ServerSummary,
} from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { Toggle } from '../../components/Toggle';
import { formatBytes } from '../../components/format';

interface BackupsDriveTabProps {
  server: ServerSummary;
}

export function BackupsDriveTab({ server }: BackupsDriveTabProps) {
  const sid = server.instance.id;
  const progress = useStudioStore((s) => s.backupProgress[sid]);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [subTab, setSubTab] = useState<'local' | 'gdrive'>('local');
  const [backups, setBackups] = useState<BackupRecord[]>([]);
  const [gdriveCfg, setGdriveCfg] = useState<GoogleDriveConfig>({
    connected: false,
    clientId: '',
    accountEmail: null,
    rootFolderId: null,
    rootFolderName: 'AetherCore Backups',
    autoPruneRemote: true,
    maxRemoteBackups: 10,
  });
  const [cloudBackups, setCloudBackups] = useState<CloudBackupItem[]>([]);
  const [busy, setBusy] = useState<string | null>(null);

  // Local schedule/retention fields
  const [autoEnabled, setAutoEnabled] = useState(server.instance.reliability.autoBackupEnabled);
  const [intervalMins, setIntervalMins] = useState(
    server.instance.reliability.autoBackupIntervalMins,
  );
  const [format, setFormat] = useState<BackupFormat>(server.instance.reliability.backupFormat);
  const [retCount, setRetCount] = useState(server.instance.reliability.backupRetentionCount);
  const [retMaxGb, setRetMaxGb] = useState(server.instance.reliability.backupRetentionMaxGb);
  const [cloudSync, setCloudSync] = useState(server.instance.reliability.backupCloudSync);

  const loadData = useCallback(async () => {
    try {
      const [localList, gcfg] = await Promise.all([
        api.listBackups(sid),
        api.getGdriveConfig(),
      ]);
      setBackups(localList);
      setGdriveCfg(gcfg);
      if (gcfg.connected) {
        const remote = await api.listGdriveBackups(sid).catch(() => []);
        setCloudBackups(remote);
      }
    } catch (err) {
      pushToast('error', 'Failed loading backups', formatIpcError(err));
    }
  }, [sid, pushToast]);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const handleBackupNow = async () => {
    setBusy('backup-now');
    try {
      const rec = await api.createBackup(sid, 'Manual snapshot');
      await loadData();
      pushToast(
        'success',
        'Atomic backup completed',
        `${rec.filename} (${formatBytes(rec.sizeBytes)})`,
      );
    } catch (err) {
      pushToast('error', 'Backup failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleRestoreLocal = async (record: BackupRecord) => {
    if (
      !window.confirm(
        `Restore "${record.filename}"?\nAetherCore will stop the server and automatically take a pre-restore safety backup first.`,
      )
    ) {
      return;
    }
    setBusy(`restore-${record.id}`);
    try {
      await api.restoreBackup(sid, record.id);
      await loadData();
      await refreshServers();
      pushToast('success', 'Backup restored', `World restored from ${record.filename}.`);
    } catch (err) {
      pushToast('error', 'Restore failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleDeleteLocal = async (backupId: string) => {
    try {
      await api.deleteBackup(backupId);
      await loadData();
      pushToast('info', 'Backup deleted', 'Local snapshot removed.');
    } catch (err) {
      pushToast('error', 'Delete failed', formatIpcError(err));
    }
  };

  const handleSyncToDrive = async (backupId: string) => {
    setBusy(`sync-${backupId}`);
    try {
      await api.syncBackupToGdrive(sid, backupId);
      await loadData();
      pushToast('success', 'Uploaded to Google Drive', 'Resumable chunked upload completed.');
    } catch (err) {
      pushToast('error', 'Cloud upload failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleSavePolicy = async () => {
    setBusy('policy');
    try {
      await api.updateServerConfig({
        ...server.instance,
        reliability: {
          ...server.instance.reliability,
          autoBackupEnabled: autoEnabled,
          autoBackupIntervalMins: Math.max(15, intervalMins),
          backupFormat: format,
          backupRetentionCount: Math.max(1, retCount),
          backupRetentionMaxGb: Math.max(1, retMaxGb),
          backupCloudSync: cloudSync,
        },
      });
      await refreshServers();
      pushToast('success', 'Backup policy saved', 'Retention and auto-backup updated.');
    } catch (err) {
      pushToast('error', 'Save failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleConnectGdrive = async () => {
    if (!gdriveCfg.clientId.trim()) {
      pushToast('warning', 'Client ID required', 'Enter your Google OAuth Desktop Client ID first.');
      return;
    }
    setBusy('connect-gdrive');
    try {
      await api.saveGdriveConfig(gdriveCfg);
      const authUrl = await api.connectGdrive(gdriveCfg.clientId.trim());
      await api.openExternalUrl(authUrl);
      pushToast(
        'info',
        'Complete sign-in in browser',
        'Waiting on localhost PKCE callback. Click Refresh once authorized.',
      );
    } catch (err) {
      pushToast('error', 'Google Drive auth failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleDisconnectGdrive = async () => {
    try {
      const next = await api.disconnectGdrive();
      setGdriveCfg(next);
      setCloudBackups([]);
      pushToast('info', 'Google Drive disconnected', 'Stored OAuth tokens cleared securely.');
    } catch (err) {
      pushToast('error', 'Disconnect failed', formatIpcError(err));
    }
  };

  const handleRestoreFromDrive = async (item: CloudBackupItem) => {
    if (
      !window.confirm(
        `Download and restore "${item.name}" from Google Drive?\nA safety snapshot of the current world will be taken first.`,
      )
    ) {
      return;
    }
    setBusy(`cloud-restore-${item.fileId}`);
    try {
      await api.restoreFromGdrive(sid, item.fileId, item.name);
      await loadData();
      pushToast('success', 'Cloud restore complete', `Restored from ${item.name}.`);
    } catch (err) {
      pushToast('error', 'Cloud restore failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="space-y-5 overflow-y-auto pr-1 pb-6">
      {/* Top Bar + Subtabs */}
      <section className="panel p-4 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-1 bg-[#0E1014] p-0.5 rounded-lg border border-white/[0.07]">
          <button
            type="button"
            onClick={() => setSubTab('local')}
            className={`px-3 py-1.5 rounded-md text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer ${
              subTab === 'local'
                ? 'bg-[#1B1E25] text-[#F3F4F6]'
                : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
            }`}
          >
            <HardDrive className="h-3.5 w-3.5" />
            Local Hot-Backups ({backups.length})
          </button>
          <button
            type="button"
            onClick={() => setSubTab('gdrive')}
            className={`px-3 py-1.5 rounded-md text-xs font-medium inline-flex items-center gap-1.5 cursor-pointer ${
              subTab === 'gdrive'
                ? 'bg-[#1B1E25] text-[#F3F4F6]'
                : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
            }`}
          >
            <Cloud className="h-3.5 w-3.5" />
            Cloud Backup (Google Drive)
            {gdriveCfg.connected && (
              <span className="h-1.5 w-1.5 rounded-full bg-emerald-400" />
            )}
          </button>
        </div>

        <Button
          variant="primary"
          size="sm"
          disabled={busy === 'backup-now'}
          icon={
            busy === 'backup-now' ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Archive className="h-3.5 w-3.5" />
            )
          }
          onClick={() => void handleBackupNow()}
        >
          Backup Now
        </Button>
      </section>

      {/* Live Atomic Backup Progress */}
      {progress && progress.stage !== 'completed' && progress.stage !== 'failed' && (
        <section className="panel p-3.5 space-y-2 border-emerald-500/25">
          <div className="flex items-center justify-between text-xs">
            <span className="text-[#F3F4F6] flex items-center gap-2">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-emerald-400" />
              {progress.message}
            </span>
            <span className="font-mono tabular-nums text-emerald-400">
              {progress.progressPct.toFixed(0)}%
            </span>
          </div>
          <div className="h-1.5 rounded-full bg-white/[0.07] overflow-hidden">
            <div
              className="h-full bg-emerald-500 transition-all duration-200"
              style={{ width: `${Math.min(100, progress.progressPct)}%` }}
            />
          </div>
        </section>
      )}

      {subTab === 'local' ? (
        <>
          {/* Policy Card */}
          <section className="panel p-4 space-y-4">
            <div className="flex items-center justify-between">
              <div>
                <h3 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
                  <ShieldCheck className="h-3.5 w-3.5 text-emerald-400" />
                  Atomic Hot-Backup Pipeline &amp; Retention
                </h3>
                <p className="text-[11px] text-[#9CA3AF] mt-0.5">
                  Executes <code className="font-mono">save-off</code> →{' '}
                  <code className="font-mono">save-all flush</code> → async Zstd/Zip →
                  guaranteed <code className="font-mono">save-on</code> Drop guard.
                </p>
              </div>
              <Button
                variant="secondary"
                size="xs"
                disabled={busy === 'policy'}
                onClick={() => void handleSavePolicy()}
              >
                Save Policy
              </Button>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
              <Toggle
                checked={autoEnabled}
                onChange={setAutoEnabled}
                label="Scheduled Auto-Backup"
                description="Automatically snapshot live worlds on your configured interval."
              />
              <Toggle
                checked={cloudSync}
                onChange={setCloudSync}
                label="Auto-Sync to Google Drive"
                description="Upload every new backup via resumable chunks when Drive is connected."
              />
            </div>

            <div className="grid grid-cols-2 md:grid-cols-4 gap-3">
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Interval (minutes)</span>
                <input
                  type="number"
                  min={15}
                  className="input-field w-full font-mono tabular-nums"
                  value={intervalMins}
                  onChange={(e) => setIntervalMins(Number(e.target.value) || 60)}
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Archive Format</span>
                <select
                  className="input-field w-full font-mono"
                  value={format}
                  onChange={(e) => setFormat(e.target.value as BackupFormat)}
                >
                  <option value="tar-zst">.tar.zst (Fastest)</option>
                  <option value="zip">.zip (Universal)</option>
                </select>
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Keep Last N Backups</span>
                <input
                  type="number"
                  min={1}
                  max={100}
                  className="input-field w-full font-mono tabular-nums"
                  value={retCount}
                  onChange={(e) => setRetCount(Number(e.target.value) || 10)}
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Max Disk Quota (GB)</span>
                <input
                  type="number"
                  min={1}
                  className="input-field w-full font-mono tabular-nums"
                  value={retMaxGb}
                  onChange={(e) => setRetMaxGb(Number(e.target.value) || 20)}
                />
              </label>
            </div>
          </section>

          {/* Local Backups List */}
          <section className="panel p-4 space-y-3">
            <h3 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
              <History className="h-4 w-4 text-zinc-400" />
              Local Snapshots
            </h3>
            {backups.length === 0 ? (
              <div className="py-10 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
                No local backups yet. Click <span className="text-[#E5E7EB]">Backup Now</span> to create an atomic snapshot.
              </div>
            ) : (
              <div className="divide-y divide-white/[0.06] border border-white/[0.07] rounded-lg overflow-hidden">
                {backups.map((b) => (
                  <div
                    key={b.id}
                    className="px-3.5 py-2.5 bg-[#0F1116] flex flex-wrap items-center justify-between gap-3"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="text-xs font-mono font-medium text-[#F3F4F6] truncate">
                          {b.filename}
                        </span>
                        <span className="px-1.5 py-0.5 rounded text-[10px] font-mono bg-[#1B1E25] text-[#9CA3AF]">
                          {b.trigger}
                        </span>
                        {b.gdriveFileId && (
                          <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded text-[10px] bg-emerald-500/12 text-emerald-400">
                            <CheckCircle2 className="h-2.5 w-2.5" />
                            Drive Synced
                          </span>
                        )}
                      </div>
                      <div className="text-[11px] font-mono tabular-nums text-[#6B7280] mt-0.5">
                        {formatBytes(b.sizeBytes)} • SHA256 {b.sha256.slice(0, 12)} •{' '}
                        {new Date(b.createdAt).toLocaleString()}
                      </div>
                    </div>

                    <div className="flex items-center gap-1.5">
                      {gdriveCfg.connected && !b.gdriveFileId && (
                        <Button
                          variant="ghost"
                          size="xs"
                          disabled={busy === `sync-${b.id}`}
                          icon={<CloudUpload className="h-3.5 w-3.5" />}
                          onClick={() => void handleSyncToDrive(b.id)}
                        >
                          Sync Drive
                        </Button>
                      )}
                      <Button
                        variant="secondary"
                        size="xs"
                        disabled={busy !== null}
                        onClick={() => void handleRestoreLocal(b)}
                      >
                        1-Click Restore
                      </Button>
                      <Button
                        variant="ghost"
                        size="xs"
                        icon={<Trash2 className="h-3.5 w-3.5 text-rose-400" />}
                        onClick={() => void handleDeleteLocal(b.id)}
                        title="Delete backup"
                      />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>
        </>
      ) : (
        /* Google Drive Cloud Sync Tab */
        <div className="space-y-4">
          <section className="panel p-5 space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h3 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
                  <Cloud className="h-4 w-4 text-emerald-400" />
                  Google Drive Cloud Sync (Optional — OAuth 2.0 + PKCE)
                </h3>
                <p className="text-xs text-[#9CA3AF] mt-0.5">
                  Tokens are encrypted in your OS Keyring / local AES-256 vault. Uses{' '}
                  <code className="font-mono">drive.file</code> least-privilege scope and 8 MB resumable chunks.
                </p>
              </div>
              <div className="flex items-center gap-2">
                <Button
                  variant="ghost"
                  size="xs"
                  icon={<RefreshCw className="h-3.5 w-3.5" />}
                  onClick={() => void loadData()}
                >
                  Refresh
                </Button>
                {gdriveCfg.connected ? (
                  <Button
                    variant="danger"
                    size="xs"
                    icon={<CloudOff className="h-3.5 w-3.5" />}
                    onClick={() => void handleDisconnectGdrive()}
                  >
                    Disconnect
                  </Button>
                ) : (
                  <Button
                    variant="emerald"
                    size="xs"
                    disabled={busy === 'connect-gdrive'}
                    icon={<ExternalLink className="h-3.5 w-3.5" />}
                    onClick={() => void handleConnectGdrive()}
                  >
                    Connect Google Drive
                  </Button>
                )}
              </div>
            </div>

            {gdriveCfg.connected && (
              <div className="px-3.5 py-2.5 rounded-lg bg-emerald-500/10 border border-emerald-500/20 text-xs text-emerald-300 flex items-center justify-between">
                <span>
                  Connected as{' '}
                  <strong className="font-mono">
                    {gdriveCfg.accountEmail ?? 'Google Account'}
                  </strong>{' '}
                  → <code className="font-mono">{gdriveCfg.rootFolderName}/{server.instance.name}</code>
                </span>
              </div>
            )}

            <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
              <label className="md:col-span-2 space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">
                  Google OAuth 2.0 Desktop Client ID (from Google Cloud Console)
                </span>
                <input
                  className="input-field w-full font-mono text-xs"
                  placeholder="1234567890-xxxx.apps.googleusercontent.com"
                  value={gdriveCfg.clientId}
                  onChange={(e) =>
                    setGdriveCfg({ ...gdriveCfg, clientId: e.target.value })
                  }
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Root Drive Folder</span>
                <input
                  className="input-field w-full text-xs"
                  value={gdriveCfg.rootFolderName}
                  onChange={(e) =>
                    setGdriveCfg({ ...gdriveCfg, rootFolderName: e.target.value })
                  }
                />
              </label>
            </div>

            <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
              <Toggle
                checked={gdriveCfg.autoPruneRemote}
                onChange={(v) => setGdriveCfg({ ...gdriveCfg, autoPruneRemote: v })}
                label="Auto-Prune Old Cloud Backups"
                description={`Keep newest ${gdriveCfg.maxRemoteBackups} backups in Google Drive folder.`}
              />
              <Button
                variant="secondary"
                size="xs"
                onClick={async () => {
                  await api.saveGdriveConfig(gdriveCfg);
                  pushToast('success', 'Cloud settings saved');
                }}
              >
                Save Cloud Settings
              </Button>
            </div>
          </section>

          {/* Cloud Backups List */}
          <section className="panel p-4 space-y-3">
            <h3 className="text-sm font-semibold text-[#F3F4F6]">
              Remote Google Drive Snapshots ({cloudBackups.length})
            </h3>
            {cloudBackups.length === 0 ? (
              <div className="py-8 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
                {gdriveCfg.connected
                  ? 'No backups uploaded for this server yet.'
                  : 'Connect Google Drive above to browse and restore cloud snapshots.'}
              </div>
            ) : (
              <div className="divide-y divide-white/[0.06] border border-white/[0.07] rounded-lg overflow-hidden">
                {cloudBackups.map((item) => (
                  <div
                    key={item.fileId}
                    className="px-3.5 py-2.5 bg-[#0F1116] flex items-center justify-between gap-3"
                  >
                    <div className="min-w-0">
                      <div className="text-xs font-mono text-[#F3F4F6] truncate">
                        {item.name}
                      </div>
                      <div className="text-[11px] font-mono tabular-nums text-[#6B7280]">
                        {formatBytes(item.sizeBytes)} • {item.createdTime}
                      </div>
                    </div>
                    <Button
                      variant="secondary"
                      size="xs"
                      disabled={busy === `cloud-restore-${item.fileId}`}
                      icon={<CloudDownload className="h-3.5 w-3.5" />}
                      onClick={() => void handleRestoreFromDrive(item)}
                    >
                      Download &amp; Restore
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      )}
    </div>
  );
}
