import { useCallback, useEffect, useState } from 'react';
import {
  Coffee,
  Cpu,
  Download,
  FileCode2,
  Globe,
  Loader2,
  Save,
  Shield,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import type { JvmPreset, ServerInstance, ServerSummary } from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { Toggle } from '../../components/Toggle';

interface ConfigEngineTabProps {
  server: ServerSummary;
}

export function ConfigEngineTab({ server }: ConfigEngineTabProps) {
  const sid = server.instance.id;
  const javaRuntimes = useStudioStore((s) => s.javaRuntimes);
  const refreshSystemInfo = useStudioStore((s) => s.refreshSystemInfo);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [draft, setDraft] = useState<ServerInstance>(server.instance);
  const [saving, setSaving] = useState(false);
  const [installingJdk, setInstallingJdk] = useState<number | null>(null);

  // Raw config file editor
  const [configFiles, setConfigFiles] = useState<string[]>([]);
  const [selectedFile, setSelectedFile] = useState<string>('server.properties');
  const [rawContent, setRawContent] = useState<string>('');
  const [savingRaw, setSavingRaw] = useState(false);

  useEffect(() => {
    setDraft(server.instance);
  }, [server.instance]);

  const loadConfigFiles = useCallback(async () => {
    try {
      const files = await api.listConfigFiles(sid);
      setConfigFiles(files);
      const first = files[0] ?? 'server.properties';
      setSelectedFile(first);
      if (files.length > 0) {
        const text = await api.readConfigFile(sid, first);
        setRawContent(text);
      }
    } catch {
      // ignore if directory uninitialized
    }
  }, [sid]);

  useEffect(() => {
    void loadConfigFiles();
  }, [loadConfigFiles]);

  const handleSelectFile = async (relPath: string) => {
    setSelectedFile(relPath);
    try {
      const text = await api.readConfigFile(sid, relPath);
      setRawContent(text);
    } catch (err) {
      pushToast('error', `Could not read ${relPath}`, formatIpcError(err));
    }
  };

  const handleSaveVisual = async () => {
    setSaving(true);
    try {
      await api.updateServerConfig(draft);
      await refreshServers();
      await loadConfigFiles();
      pushToast(
        'success',
        'Configuration synced',
        'Updated server.properties, GeyserMC, Floodgate, and Paper configs cleanly.',
      );
    } catch (err) {
      pushToast('error', 'Config save failed', formatIpcError(err));
    } finally {
      setSaving(false);
    }
  };

  const handleSaveRaw = async () => {
    setSavingRaw(true);
    try {
      await api.writeConfigFile(sid, selectedFile, rawContent);
      pushToast('success', 'File saved', `Wrote ${selectedFile} to disk.`);
    } catch (err) {
      pushToast('error', 'Save failed', formatIpcError(err));
    } finally {
      setSavingRaw(false);
    }
  };

  const handleProvisionJdk = async (major: number) => {
    setInstallingJdk(major);
    try {
      const info = await api.provisionJavaRuntime(major);
      await refreshSystemInfo();
      setDraft((prev) => ({ ...prev, javaPath: info.path }));
      pushToast(
        'success',
        `Eclipse Temurin JDK ${major} installed`,
        `Verified SHA256 & ready at ${info.path}`,
      );
    } catch (err) {
      pushToast('error', `JDK ${major} download failed`, formatIpcError(err));
    } finally {
      setInstallingJdk(null);
    }
  };

  return (
    <div className="space-y-5 overflow-y-auto pr-1 pb-6">
      {/* Top Save Bar */}
      <section className="panel p-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold text-[#F3F4F6]">
            Engine, Cross-Play &amp; 24/7 Operations Configuration
          </h2>
          <p className="text-xs text-[#9CA3AF] mt-0.5">
            Edits synchronize directly into <code className="font-mono">server.properties</code>,{' '}
            <code className="font-mono">Geyser/config.yml</code>,{' '}
            <code className="font-mono">floodgate/config.yml</code>, and{' '}
            <code className="font-mono">paper-global.yml</code> — even while running.
          </p>
        </div>
        <Button
          variant="primary"
          size="sm"
          disabled={saving}
          icon={
            saving ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Save className="h-3.5 w-3.5" />
          }
          onClick={() => void handleSaveVisual()}
        >
          Save &amp; Sync Configs
        </Button>
      </section>

      {/* Managed JVM Auto-Provisioner */}
      <section className="panel p-4 space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
            <Coffee className="h-3.5 w-3.5 text-emerald-400" />
            Managed JVM Runtime (Adoptium Eclipse Temurin)
          </h3>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="emerald"
              size="xs"
              disabled={installingJdk !== null}
              icon={
                installingJdk === 25 ? (
                  <Loader2 className="h-3 w-3 animate-spin" />
                ) : (
                  <Download className="h-3 w-3" />
                )
              }
              onClick={() => void handleProvisionJdk(25)}
            >
              Install Temurin JDK 25 (LTS · MC 26.1+)
            </Button>
            <Button
              variant="secondary"
              size="xs"
              disabled={installingJdk !== null}
              icon={
                installingJdk === 21 ? (
                  <Loader2 className="h-3 w-3 animate-spin" />
                ) : (
                  <Download className="h-3 w-3" />
                )
              }
              onClick={() => void handleProvisionJdk(21)}
            >
              Install Temurin JDK 21 (LTS · MC 1.21)
            </Button>
          </div>
        </div>

        <label className="block space-y-1">
          <span className="text-[11px] text-[#9CA3AF]">Selected Java Executable</span>
          <select
            className="input-field w-full font-mono text-xs"
            value={draft.javaPath ?? ''}
            onChange={(e) =>
              setDraft({ ...draft, javaPath: e.target.value || null })
            }
          >
            <option value="">
              Auto-detect sesuai versi MC (JDK 25 untuk 26.1+, JDK 21 untuk 1.20.5–1.21.x)
            </option>
            {javaRuntimes.map((rt) => (
              <option key={rt.path} value={rt.path}>
                Java {rt.majorVersion} {rt.managedByAethercore ? '[Managed]' : '[Host]'} — {rt.path}
              </option>
            ))}
          </select>
        </label>
      </section>

      {/* Cross-Play & Rust Client Compatibility */}
      <section className="panel p-4 space-y-4">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
          <Globe className="h-3.5 w-3.5 text-emerald-400" />
          Universal Cross-Play (GeyserMC / Floodgate / Rust Clients)
        </h3>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Java TCP Port</span>
            <input
              type="number"
              className="input-field w-full font-mono tabular-nums"
              value={draft.network.javaPort}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  network: { ...draft.network, javaPort: Number(e.target.value) || 25565 },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Bedrock UDP Port (Geyser)</span>
            <input
              type="number"
              className="input-field w-full font-mono tabular-nums"
              value={draft.crossplay.bedrockPort}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  crossplay: {
                    ...draft.crossplay,
                    bedrockPort: Number(e.target.value) || 19132,
                  },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Floodgate Bedrock Prefix</span>
            <input
              className="input-field w-full font-mono"
              value={draft.crossplay.floodgatePrefix}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  crossplay: { ...draft.crossplay, floodgatePrefix: e.target.value },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Geyser Remote Topology</span>
            <select
              className="input-field w-full font-mono"
              value={draft.crossplay.geyserRemoteMode}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  crossplay: { ...draft.crossplay, geyserRemoteMode: e.target.value },
                })
              }
            >
              <option value="auto">auto (Recommended for Paper/Spigot + Floodgate)</option>
              <option value="local-port">Explicit 127.0.0.1 + Java Port</option>
            </select>
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Network Compression Threshold</span>
            <input
              type="number"
              className="input-field w-full font-mono tabular-nums"
              value={draft.crossplay.networkCompressionThreshold}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  crossplay: {
                    ...draft.crossplay,
                    networkCompressionThreshold: Number(e.target.value) || 256,
                  },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">MOTD</span>
            <input
              className="input-field w-full"
              value={draft.motd}
              onChange={(e) => setDraft({ ...draft, motd: e.target.value })}
            />
          </label>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pt-1">
          <Toggle
            checked={draft.crossplay.allowCrackedBedrock}
            onChange={(v) =>
              setDraft({
                ...draft,
                crossplay: {
                  ...draft.crossplay,
                  allowCrackedBedrock: v,
                  onlineMode: v ? false : draft.crossplay.onlineMode,
                  enforceSecureProfile: v ? false : draft.crossplay.enforceSecureProfile,
                },
              })
            }
            label="Izinkan Bedrock Non-Xbox & Akun Bajakan (Offline Geyser)"
            description="Wajib ON agar pemain Minecraft HP bajakan (tanpa login Xbox) & TLauncher dapat langsung masuk."
          />
          <Toggle
            checked={draft.crossplay.onlineMode}
            onChange={(v) =>
              setDraft({
                ...draft,
                crossplay: {
                  ...draft.crossplay,
                  onlineMode: v,
                  allowCrackedBedrock: v ? false : draft.crossplay.allowCrackedBedrock,
                },
              })
            }
            label="Online Mode (Wajib Akun Asli Mojang)"
            description="Matikan (OFF) untuk mengizinkan TLauncher, akun non-premium, dan klien Rust (Horizon)."
          />
          <Toggle
            checked={draft.crossplay.enforceSecureProfile}
            onChange={(v) =>
              setDraft({
                ...draft,
                crossplay: { ...draft.crossplay, enforceSecureProfile: v },
              })
            }
            label="Enforce Secure Chat Profile"
            description="Tetap OFF untuk mencegah kick chat/join pada TLauncher, Bedrock & klien Rust."
          />
          <Toggle
            checked={draft.whitelistEnabled}
            onChange={(v) => setDraft({ ...draft, whitelistEnabled: v })}
            label="Server Whitelist"
            description="Batasi masuk server hanya untuk username yang didaftarkan."
          />
        </div>
      </section>

      {/* Performance, JVM & Distant Chunks */}
      <section className="panel p-4 space-y-4">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
          <Cpu className="h-3.5 w-3.5 text-zinc-300" />
          Performance, JVM &amp; Distant Chunk Rendering
        </h3>
        <div className="grid grid-cols-2 md:grid-cols-5 gap-3">
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Min RAM (MB)</span>
            <input
              type="number"
              step={256}
              className="input-field w-full font-mono tabular-nums"
              value={draft.performance.minRamMb}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  performance: { ...draft.performance, minRamMb: Number(e.target.value) || 1024 },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Max RAM (MB)</span>
            <input
              type="number"
              step={256}
              className="input-field w-full font-mono tabular-nums"
              value={draft.performance.maxRamMb}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  performance: { ...draft.performance, maxRamMb: Number(e.target.value) || 4096 },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">GC Preset</span>
            <select
              className="input-field w-full"
              value={draft.performance.jvmPreset}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  performance: {
                    ...draft.performance,
                    jvmPreset: e.target.value as JvmPreset,
                  },
                })
              }
            >
              <option value="low-latency-zgc">Low Latency (Gen ZGC)</option>
              <option value="balanced-aikars">Balanced (Aikar&apos;s G1GC)</option>
              <option value="low-ram-laptop">Low RAM Laptop</option>
            </select>
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">View Distance</span>
            <input
              type="number"
              min={4}
              max={32}
              className="input-field w-full font-mono tabular-nums"
              value={draft.performance.viewDistance}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  performance: {
                    ...draft.performance,
                    viewDistance: Number(e.target.value) || 12,
                  },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Simulation Distance</span>
            <input
              type="number"
              min={3}
              max={32}
              className="input-field w-full font-mono tabular-nums"
              value={draft.performance.simulationDistance}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  performance: {
                    ...draft.performance,
                    simulationDistance: Number(e.target.value) || 6,
                  },
                })
              }
            />
          </label>
        </div>
      </section>

      {/* 24/7 Reliability & Laptop Guard */}
      <section className="panel p-4 space-y-4">
        <h3 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
          <Shield className="h-3.5 w-3.5 text-amber-400" />
          24/7 Watchdog &amp; Laptop Protection
        </h3>
        <div className="grid grid-cols-1 md:grid-cols-3 gap-4">
          <Toggle
            checked={draft.reliability.watchdogEnabled}
            onChange={(v) =>
              setDraft({
                ...draft,
                reliability: { ...draft.reliability, watchdogEnabled: v },
              })
            }
            label="Crash Watchdog Auto-Restart"
            description="Restarts server with exponential backoff & saves crash diagnostics."
          />
          <Toggle
            checked={draft.reliability.antiSleepEnabled}
            onChange={(v) =>
              setDraft({
                ...draft,
                reliability: { ...draft.reliability, antiSleepEnabled: v },
              })
            }
            label="OS Anti-Sleep Inhibitor"
            description="Prevents Linux/Windows/macOS suspension while server runs."
          />
          <Toggle
            checked={draft.reliability.scheduledRestartEnabled}
            onChange={(v) =>
              setDraft({
                ...draft,
                reliability: { ...draft.reliability, scheduledRestartEnabled: v },
              })
            }
            label="Scheduled Maintenance Restart"
            description="Announces 5m, 1m, 10s in-game countdown before restarting."
          />
        </div>

        <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Daily Restart Time (Local 24h)</span>
            <input
              type="time"
              className="input-field w-full font-mono"
              value={draft.reliability.scheduledRestartTime}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  reliability: { ...draft.reliability, scheduledRestartTime: e.target.value },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Watchdog Max Restarts</span>
            <input
              type="number"
              min={1}
              max={20}
              className="input-field w-full font-mono tabular-nums"
              value={draft.reliability.watchdogMaxRestarts}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  reliability: {
                    ...draft.reliability,
                    watchdogMaxRestarts: Number(e.target.value) || 5,
                  },
                })
              }
            />
          </label>
          <label className="space-y-1">
            <span className="text-[11px] text-[#9CA3AF]">Thermal Guard Alert (°C)</span>
            <input
              type="number"
              min={65}
              max={105}
              className="input-field w-full font-mono tabular-nums"
              value={draft.reliability.thermalWarnCelsius}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  reliability: {
                    ...draft.reliability,
                    thermalWarnCelsius: Number(e.target.value) || 85,
                  },
                })
              }
            />
          </label>
        </div>
      </section>

      {/* Raw Configuration File Editor */}
      <section className="panel p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h3 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
            <FileCode2 className="h-3.5 w-3.5 text-zinc-400" />
            Direct Config File Editor
          </h3>
          <div className="flex items-center gap-2">
            <select
              className="input-field py-1 text-xs font-mono"
              value={selectedFile}
              onChange={(e) => void handleSelectFile(e.target.value)}
            >
              {configFiles.map((f) => (
                <option key={f} value={f}>
                  {f}
                </option>
              ))}
            </select>
            <Button
              variant="secondary"
              size="xs"
              disabled={savingRaw || configFiles.length === 0}
              icon={<Save className="h-3 w-3" />}
              onClick={() => void handleSaveRaw()}
            >
              Save File
            </Button>
          </div>
        </div>
        <textarea
          value={rawContent}
          onChange={(e) => setRawContent(e.target.value)}
          spellCheck={false}
          rows={14}
          className="w-full rounded-lg bg-[#0A0B0E] border border-white/[0.08] p-3 font-mono text-xs text-[#E5E7EB] leading-relaxed outline-none focus:border-white/25 resize-y"
        />
      </section>
    </div>
  );
}
