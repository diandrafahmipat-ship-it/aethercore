import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import {
  Check,
  ChevronLeft,
  ChevronRight,
  Cpu,
  Globe,
  Loader2,
  Server,
  X,
} from 'lucide-react';
import { api, formatIpcError, isTauriRuntime } from '../../services/api';
import type {
  CreateServerRequest,
  CrossPlayConfig,
  JvmPreset,
  NetworkMode,
  ServerEngine,
} from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { TaskProgressPanel } from '../../components/TaskProgressPanel';
import { Toggle } from '../../components/Toggle';

const ENGINES: Array<{
  id: ServerEngine;
  name: string;
  tag: string;
  desc: string;
}> = [
  { id: 'paper', name: 'Paper', tag: 'Recommended', desc: 'High performance & richest plugin ecosystem.' },
  { id: 'purpur', name: 'Purpur', tag: 'Paper Fork', desc: 'Extra gameplay tuning & performance tweaks.' },
  { id: 'folia', name: 'Folia', tag: 'Multi-Thread', desc: 'Regionized multithreading for far-apart players.' },
  { id: 'fabric', name: 'Fabric', tag: 'Mods', desc: 'Lightweight modern mod loader.' },
  { id: 'neoforge', name: 'NeoForge', tag: 'Mods', desc: 'Next-gen Forge mod platform for 1.20.4+.' },
  { id: 'forge', name: 'Forge', tag: 'Mods', desc: 'Classic large modpack loader.' },
  { id: 'spigot', name: 'Spigot', tag: 'Classic', desc: 'Traditional Bukkit/Spigot compatibility.' },
  { id: 'craftbukkit', name: 'CraftBukkit', tag: 'Legacy', desc: 'Classic Bukkit plugin compatibility.' },
  { id: 'vanilla', name: 'Vanilla', tag: 'Official', desc: 'Pure unmodified Mojang server.' },
];

const FALLBACK_VERSIONS = ['1.21.4', '1.21.3', '1.21.1', '1.20.6', '1.20.4', '1.20.1', '1.19.4'];

export function NewServerWizard() {
  const open = useStudioStore((s) => s.wizardOpen);
  const setOpen = useStudioStore((s) => s.setWizardOpen);
  const activeDownload = useStudioStore((s) => s.activeDownload);
  const clearDownloadProgress = useStudioStore((s) => s.clearDownloadProgress);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const setSelected = useStudioStore((s) => s.setSelectedServerId);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [step, setStep] = useState<1 | 2 | 3>(1);
  const [name, setName] = useState('Aether Survival');
  const [motd, setMotd] = useState('AetherCore Universal Cross-Play Studio');
  const [engine, setEngine] = useState<ServerEngine>('paper');
  const [versions, setVersions] = useState<string[]>(FALLBACK_VERSIONS);
  const [loadingVersions, setLoadingVersions] = useState(false);
  const [mcVersion, setMcVersion] = useState('1.21.4');
  const [javaPort, setJavaPort] = useState(25565);
  const [maxPlayers, setMaxPlayers] = useState(20);
  const [networkMode, setNetworkMode] = useState<NetworkMode>('aether-direct');

  const [crossplay, setCrossplay] = useState<CrossPlayConfig>({
    enabled: true,
    installGeyser: true,
    installFloodgate: true,
    installViaversion: true,
    installSkinsRestorer: true,
    installChunky: true,
    installDistantHorizons: false,
    installAuthme: false,
    bedrockPort: 19132,
    floodgatePrefix: '.',
    geyserRemoteMode: 'auto',
    rustClientCompat: true,
    onlineMode: false,
    allowCrackedBedrock: true,
    enforceSecureProfile: false,
    networkCompressionThreshold: 128,
  });

  const [safeMaxRam, setSafeMaxRam] = useState(8192);
  const [maxRamMb, setMaxRamMb] = useState(4096);
  const [minRamMb, setMinRamMb] = useState(2048);
  const [jvmPreset, setJvmPreset] = useState<JvmPreset>('low-latency-zgc');
  const [viewDistance, setViewDistance] = useState(10);
  const [simDistance, setSimDistance] = useState(6);
  const [acceptEula, setAcceptEula] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [portStatusNote, setPortStatusNote] = useState<{
    tone: 'emerald' | 'amber';
    text: string;
  } | null>(null);

  useEffect(() => {
    if (!open || !isTauriRuntime()) return;
    api
      .getRamRecommendation()
      .then((rec) => {
        setSafeMaxRam(rec.safeMaxMb);
        setMaxRamMb(rec.recommendedMb);
        setMinRamMb(Math.min(2048, rec.recommendedMb));
      })
      .catch(() => {});

    api
      .suggestFreePorts(25565, 19132)
      .then((res) => {
        setJavaPort(res.javaPort);
        setCrossplay((prev) => ({ ...prev, bedrockPort: res.bedrockPort }));
        if (res.javaWasBusy || res.bedrockWasBusy) {
          setPortStatusNote({
            tone: 'amber',
            text: `Port standar terdeteksi dipakai server/proses lain — otomatis dialihkan ke TCP :${res.javaPort} & UDP :${res.bedrockPort} agar tidak bentrok.`,
          });
        } else {
          setPortStatusNote({
            tone: 'emerald',
            text: `Port TCP :${res.javaPort} & UDP :${res.bedrockPort} diverifikasi kosong dan bebas bentrok di sistem ini.`,
          });
        }
      })
      .catch(() => {});
  }, [open]);

  useEffect(() => {
    if (!open || !isTauriRuntime()) return;
    let active = true;
    setLoadingVersions(true);
    api
      .fetchEngineVersions(engine)
      .then((list) => {
        if (!active) return;
        const next = list.length > 0 ? list : FALLBACK_VERSIONS;
        setVersions(next);
        setMcVersion(next[0] ?? '1.21.4');
      })
      .catch(() => {
        if (active) setVersions(FALLBACK_VERSIONS);
      })
      .finally(() => {
        if (active) setLoadingVersions(false);
      });
    return () => {
      active = false;
    };
  }, [engine, open]);

  const handleCreate = async () => {
    clearDownloadProgress();
    setSubmitting(true);
    try {
      const req: CreateServerRequest = {
        name: name.trim(),
        engine,
        minecraftVersion: mcVersion,
        motd,
        maxPlayers,
        javaPort,
        crossplay,
        performance: {
          minRamMb,
          maxRamMb,
          jvmPreset,
          viewDistance,
          simulationDistance: Math.min(simDistance, viewDistance),
          asyncChunkThreads: null,
          customJvmArgs: [],
        },
        networkMode,
        acceptEula,
      };
      const created = await api.createServer(req);
      await refreshServers();
      setSelected(created.id);
      setOpen(false);
      setStep(1);
      pushToast(
        'success',
        'Server siap dimainkan!',
        `"${created.name}" (${created.engine} ${created.minecraftVersion}) telah dikonfigurasi untuk Java, Bedrock (Non-Xbox/Xbox), TLauncher & Rust Client.`,
      );
    } catch (err) {
      clearDownloadProgress();
      pushToast('error', 'Server creation failed', formatIpcError(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.14 }}
          className="fixed inset-0 z-40 bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
        >
          <motion.div
            initial={{ opacity: 0, scale: 0.98, y: 8 }}
            animate={{ opacity: 1, scale: 1, y: 0 }}
            exit={{ opacity: 0, scale: 0.98, y: 6 }}
            transition={{ duration: 0.16 }}
            className="w-full max-w-2xl bg-[#14161B] border border-white/10 rounded-xl shadow-2xl overflow-hidden flex flex-col max-h-[90vh]"
          >
            {/* Wizard Header */}
            <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between">
              <div>
                <h2 className="text-[15px] font-semibold text-[#F3F4F6]">
                  {submitting ? 'Provisioning Universal Server' : 'Create Universal Server'}
                </h2>
                <p className="text-xs text-[#9CA3AF] mt-0.5">
                  {submitting
                    ? 'Progres real-time unduhan core engine, Cross-Play paralel, dan sinkronisasi konfigurasi'
                    : `Step ${step} of 3 — ${
                        step === 1
                          ? 'Engine & Version'
                          : step === 2
                            ? 'Universal Cross-Play, Non-Premium & Public Tunnel'
                            : 'RAM, JVM & Chunk Optimization'
                      }`}
                </p>
              </div>
              <button
                type="button"
                disabled={submitting}
                onClick={() => !submitting && setOpen(false)}
                className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.06] disabled:opacity-30"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            {/* Stepper Pills (hidden while provisioning live view is shown) */}
            {!submitting && (
              <div className="px-5 py-2.5 bg-[#0F1116] border-b border-white/[0.06] flex items-center gap-3 text-xs">
                {[
                  { n: 1 as const, label: '1. Engine', icon: Server },
                  { n: 2 as const, label: '2. Cross-Play & Network', icon: Globe },
                  { n: 3 as const, label: '3. Performance', icon: Cpu },
                ].map((s) => {
                  const Icon = s.icon;
                  const done = step > s.n;
                  const active = step === s.n;
                  return (
                    <button
                      key={s.n}
                      type="button"
                      onClick={() => setStep(s.n)}
                      className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md transition-colors cursor-pointer ${
                        active
                          ? 'bg-[#1B1E25] text-[#F3F4F6] border border-white/10'
                          : done
                            ? 'text-emerald-400'
                            : 'text-[#6B7280]'
                      }`}
                    >
                      {done ? <Check className="h-3.5 w-3.5" /> : <Icon className="h-3.5 w-3.5" />}
                      {s.label}
                    </button>
                  );
                })}
              </div>
            )}

            {/* Body */}
            <div className="p-5 overflow-y-auto space-y-5 flex-1">
              {submitting ? (
                <TaskProgressPanel
                  progress={activeDownload}
                  fallbackTitle={`Menyiapkan ${engine} ${mcVersion}...`}
                  fallbackNextGoal="Berikutnya: Mengunduh Core Engine, memasang paket Cross-Play secara paralel, dan menyinkronkan konfigurasi Non-Premium/Non-Xbox."
                />
              ) : (
                <>
                  {step === 1 && (
                    <>
                      <div className="grid grid-cols-2 gap-3.5">
                        <label className="space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">Server Name</span>
                          <input
                            className="input-field w-full"
                            value={name}
                            onChange={(e) => setName(e.target.value)}
                            placeholder="e.g., Aether Survival"
                          />
                        </label>
                        <label className="space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">
                            Minecraft Version
                          </span>
                          <div className="relative">
                            <select
                              className="input-field w-full font-mono"
                              value={mcVersion}
                              onChange={(e) => setMcVersion(e.target.value)}
                              disabled={loadingVersions}
                            >
                              {versions.slice(0, 60).map((v) => (
                                <option key={v} value={v}>
                                  {v}
                                </option>
                              ))}
                            </select>
                            {loadingVersions && (
                              <Loader2 className="h-3.5 w-3.5 animate-spin text-zinc-400 absolute right-8 top-2.5" />
                            )}
                          </div>
                        </label>
                      </div>

                      <div className="space-y-2">
                        <span className="text-xs font-medium text-[#D1D5DB]">Core Engine</span>
                        <div className="grid grid-cols-3 gap-2">
                          {ENGINES.map((eng) => {
                            const selected = engine === eng.id;
                            return (
                              <button
                                key={eng.id}
                                type="button"
                                onClick={() => setEngine(eng.id)}
                                className={`text-left p-2.5 rounded-lg border transition-colors cursor-pointer ${
                                  selected
                                    ? 'bg-[#1B1E25] border-white/25'
                                    : 'bg-[#0E1014] border-white/[0.06] hover:border-white/[0.14]'
                                }`}
                              >
                                <div className="flex items-center justify-between gap-1">
                                  <span className="text-xs font-semibold text-[#F3F4F6]">
                                    {eng.name}
                                  </span>
                                  <span className="text-[10px] font-mono text-[#9CA3AF]">
                                    {eng.tag}
                                  </span>
                                </div>
                                <p className="text-[11px] text-[#9CA3AF] mt-1 leading-snug">
                                  {eng.desc}
                                </p>
                              </button>
                            );
                          })}
                        </div>
                      </div>

                      <div className="grid grid-cols-3 gap-3.5">
                        <label className="col-span-2 space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">MOTD</span>
                          <input
                            className="input-field w-full"
                            value={motd}
                            onChange={(e) => setMotd(e.target.value)}
                          />
                        </label>
                        <label className="space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">Max Players</span>
                          <input
                            type="number"
                            min={1}
                            max={500}
                            className="input-field w-full font-mono tabular-nums"
                            value={maxPlayers}
                            onChange={(e) => setMaxPlayers(Number(e.target.value) || 20)}
                          />
                        </label>
                      </div>
                    </>
                  )}

                  {step === 2 && (
                    <>
                      <div className="panel-elevated p-4 space-y-3.5">
                        <Toggle
                          checked={crossplay.enabled}
                          onChange={(enabled) => setCrossplay({ ...crossplay, enabled })}
                          label="Universal Cross-Play Preset (Recommended)"
                          description="Otomatis memasang & menyinkronkan GeyserMC, Floodgate, ViaVersion/Backwards/Rewind, SkinsRestorer & Chunky agar pemain HP (Bedrock), PC (Java/TLauncher), dan klien Rust (Horizon) masuk ke dunia yang sama tanpa ganti versi."
                        />

                        {crossplay.enabled && (
                          <div className="pt-3 border-t border-white/[0.07] space-y-3">
                            <div className="rounded-lg bg-emerald-500/[0.07] border border-emerald-500/20 p-3">
                              <Toggle
                                checked={!crossplay.onlineMode && crossplay.allowCrackedBedrock}
                                onChange={(allowAll) =>
                                  setCrossplay({
                                    ...crossplay,
                                    onlineMode: !allowAll,
                                    allowCrackedBedrock: allowAll,
                                    enforceSecureProfile: !allowAll,
                                    rustClientCompat: allowAll,
                                  })
                                }
                                label="Izinkan Akun Non-Premium, TLauncher, Bajakan & Non-Xbox Bedrock"
                                description="Mengatur server online-mode=false, enforce-secure-profile=false, dan Geyser auth-type=offline agar akun TLauncher, Bedrock HP tanpa login Xbox, maupun akun original & Rust Client semuanya bisa langsung join."
                              />
                            </div>

                            <div className="grid grid-cols-2 gap-3">
                              <Toggle
                                checked={crossplay.installGeyser}
                                onChange={(v) => setCrossplay({ ...crossplay, installGeyser: v })}
                                label="GeyserMC"
                                description="Bridge pemain HP & Bedrock"
                              />
                              <Toggle
                                checked={crossplay.installFloodgate}
                                onChange={(v) => setCrossplay({ ...crossplay, installFloodgate: v })}
                                label="Floodgate"
                                description="Dukungan akun Bedrock tanpa Java"
                              />
                              <Toggle
                                checked={crossplay.installViaversion}
                                onChange={(v) => setCrossplay({ ...crossplay, installViaversion: v })}
                                label="ViaVersion + Backwards + Rewind"
                                description="Semua versi lama & terbaru tanpa ganti versi"
                              />
                              <Toggle
                                checked={crossplay.installSkinsRestorer}
                                onChange={(v) =>
                                  setCrossplay({ ...crossplay, installSkinsRestorer: v })
                                }
                                label="SkinsRestorer"
                                description="Skin tampil normal untuk TLauncher & Bedrock"
                              />
                              <Toggle
                                checked={crossplay.installChunky}
                                onChange={(v) => setCrossplay({ ...crossplay, installChunky: v })}
                                label="Chunky Pre-Gen"
                                description="Render mulus di koordinat berjauhan"
                              />
                              <Toggle
                                checked={crossplay.installAuthme}
                                onChange={(v) => setCrossplay({ ...crossplay, installAuthme: v })}
                                label="AuthMe (/register & /login)"
                                description="Opsional: proteksi password akun non-premium"
                              />
                            </div>
                          </div>
                        )}
                      </div>

                      <div className="grid grid-cols-3 gap-3.5">
                        <label className="space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">Java TCP Port</span>
                          <input
                            type="number"
                            className="input-field w-full font-mono tabular-nums"
                            value={javaPort}
                            onChange={(e) => setJavaPort(Number(e.target.value) || 25565)}
                          />
                        </label>
                        <label className="space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">
                            Bedrock UDP Port
                          </span>
                          <input
                            type="number"
                            className="input-field w-full font-mono tabular-nums"
                            value={crossplay.bedrockPort}
                            onChange={(e) =>
                              setCrossplay({
                                ...crossplay,
                                bedrockPort: Number(e.target.value) || 19132,
                              })
                            }
                          />
                        </label>
                        <label className="space-y-1.5">
                          <span className="text-xs font-medium text-[#D1D5DB]">
                            Floodgate Prefix
                          </span>
                          <input
                            className="input-field w-full font-mono"
                            value={crossplay.floodgatePrefix}
                            onChange={(e) =>
                              setCrossplay({ ...crossplay, floodgatePrefix: e.target.value })
                            }
                          />
                        </label>
                      </div>

                      {portStatusNote && (
                        <div
                          className={`rounded-lg px-3 py-2 text-[11.5px] border ${
                            portStatusNote.tone === 'amber'
                              ? 'bg-amber-500/10 border-amber-500/25 text-amber-300'
                              : 'bg-emerald-500/[0.07] border-emerald-500/20 text-emerald-300'
                          }`}
                        >
                          {portStatusNote.text}
                        </div>
                      )}

                      <div className="space-y-2">
                        <span className="text-xs font-medium text-[#D1D5DB]">
                          Public Connectivity Mode (Zero Website · Zero Client VPN)
                        </span>
                        <div className="grid grid-cols-2 gap-2">
                          {[
                            {
                              id: 'aether-direct' as NetworkMode,
                              title: 'AetherNet Mandiri (Default)',
                              sub: 'Tanpa website • QUIC Edge terdekat + Direct WebRTC P2P',
                            },
                            {
                              id: 'direct-upnp' as NetworkMode,
                              title: 'Direct IPv4/IPv6 (0 Relay)',
                              sub: 'UPnP IGD / NAT-PMP langsung ke router Anda',
                            },
                            {
                              id: 'custom-relay' as NetworkMode,
                              title: 'Custom Relay / VPS',
                              sub: 'FRP / VPS domain sendiri',
                            },
                            {
                              id: 'playit-tunnel' as NetworkMode,
                              title: 'Playit.gg (Opsional)',
                              sub: 'Perlu klaim di website Playit.gg',
                            },
                          ].map((m) => (
                            <button
                              key={m.id}
                              type="button"
                              onClick={() => setNetworkMode(m.id)}
                              className={`text-left p-2.5 rounded-lg border transition-colors cursor-pointer ${
                                networkMode === m.id
                                  ? 'bg-[#1B1E25] border-emerald-500/40'
                                  : 'bg-[#0E1014] border-white/[0.06]'
                              }`}
                            >
                              <div className="text-xs font-semibold text-[#F3F4F6]">{m.title}</div>
                              <div className="text-[11px] text-[#9CA3AF] mt-0.5">{m.sub}</div>
                            </button>
                          ))}
                        </div>
                      </div>
                    </>
                  )}

                  {step === 3 && (
                    <>
                      <div className="panel-elevated p-4 space-y-3">
                        <div className="flex items-center justify-between">
                          <div>
                            <div className="text-xs font-medium text-[#F3F4F6]">
                              RAM Allocation (Safe Host Cap: {safeMaxRam} MB)
                            </div>
                            <div className="text-[11px] text-[#9CA3AF]">
                              Automatically bounded so your laptop OS never stalls under 24/7 load.
                            </div>
                          </div>
                          <span className="font-mono tabular-nums text-sm font-semibold text-emerald-400">
                            {(maxRamMb / 1024).toFixed(1)} GB
                          </span>
                        </div>
                        <input
                          type="range"
                          min={1024}
                          max={safeMaxRam}
                          step={512}
                          value={maxRamMb}
                          onChange={(e) => {
                            const v = Number(e.target.value);
                            setMaxRamMb(v);
                            setMinRamMb(Math.min(minRamMb, v));
                          }}
                          className="w-full accent-emerald-500"
                        />
                      </div>

                      <div className="space-y-2">
                        <span className="text-xs font-medium text-[#D1D5DB]">
                          JVM Garbage Collector Preset
                        </span>
                        <div className="grid grid-cols-3 gap-2">
                          {[
                            {
                              id: 'low-latency-zgc' as JvmPreset,
                              title: 'Low Latency (ZGC)',
                              sub: 'Generational ZGC (Java 21+) — sub-ms pauses',
                            },
                            {
                              id: 'balanced-aikars' as JvmPreset,
                              title: "Balanced (Aikar's)",
                              sub: 'Battle-tested G1GC tuning for Paper/Purpur',
                            },
                            {
                              id: 'low-ram-laptop' as JvmPreset,
                              title: 'Low RAM Laptop',
                              sub: 'Conservative heap growth for 8GB hosts',
                            },
                          ].map((p) => (
                            <button
                              key={p.id}
                              type="button"
                              onClick={() => setJvmPreset(p.id)}
                              className={`text-left p-2.5 rounded-lg border transition-colors cursor-pointer ${
                                jvmPreset === p.id
                                  ? 'bg-[#1B1E25] border-white/25'
                                  : 'bg-[#0E1014] border-white/[0.06]'
                              }`}
                            >
                              <div className="text-xs font-semibold text-[#F3F4F6]">{p.title}</div>
                              <div className="text-[11px] text-[#9CA3AF] mt-0.5">{p.sub}</div>
                            </button>
                          ))}
                        </div>
                      </div>

                      <div className="grid grid-cols-2 gap-4">
                        <div className="panel-elevated p-3.5 space-y-2">
                          <div className="flex justify-between text-xs">
                            <span className="text-[#D1D5DB]">View Distance (Visual Chunks)</span>
                            <span className="font-mono tabular-nums text-[#F3F4F6]">
                              {viewDistance} chunks
                            </span>
                          </div>
                          <input
                            type="range"
                            min={6}
                            max={24}
                            value={viewDistance}
                            onChange={(e) => setViewDistance(Number(e.target.value))}
                            className="w-full accent-emerald-500"
                          />
                        </div>
                        <div className="panel-elevated p-3.5 space-y-2">
                          <div className="flex justify-between text-xs">
                            <span className="text-[#D1D5DB]">Simulation Distance (Tick)</span>
                            <span className="font-mono tabular-nums text-[#F3F4F6]">
                              {simDistance} chunks
                            </span>
                          </div>
                          <input
                            type="range"
                            min={4}
                            max={Math.min(16, viewDistance)}
                            value={Math.min(simDistance, viewDistance)}
                            onChange={(e) => setSimDistance(Number(e.target.value))}
                            className="w-full accent-emerald-500"
                          />
                        </div>
                      </div>

                      <label className="flex items-center gap-2.5 text-xs text-[#D1D5DB] cursor-pointer pt-1">
                        <input
                          type="checkbox"
                          checked={acceptEula}
                          onChange={(e) => setAcceptEula(e.target.checked)}
                          className="accent-emerald-500 h-4 w-4"
                        />
                        I accept the Minecraft End User License Agreement (EULA).
                      </label>
                    </>
                  )}
                </>
              )}
            </div>

            {/* Wizard Footer */}
            {!submitting && (
              <div className="px-5 py-3.5 bg-[#0F1116] border-t border-white/[0.07] flex items-center justify-between">
                <Button
                  variant="ghost"
                  disabled={step === 1}
                  icon={<ChevronLeft className="h-3.5 w-3.5" />}
                  onClick={() => setStep((s) => (s > 1 ? ((s - 1) as 1 | 2 | 3) : s))}
                >
                  Back
                </Button>

                {step < 3 ? (
                  <Button
                    variant="primary"
                    disabled={step === 1 && !name.trim()}
                    onClick={() => setStep((s) => ((s + 1) as 1 | 2 | 3))}
                  >
                    Continue
                    <ChevronRight className="h-3.5 w-3.5" />
                  </Button>
                ) : (
                  <Button
                    variant="primary"
                    disabled={!acceptEula || !name.trim()}
                    icon={<Check className="h-3.5 w-3.5" />}
                    onClick={() => void handleCreate()}
                  >
                    Create &amp; Prepare Server
                  </Button>
                )}
              </div>
            )}
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
