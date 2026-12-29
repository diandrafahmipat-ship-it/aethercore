import { useEffect, useMemo, useRef, useState } from 'react';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  Activity,
  AlertTriangle,
  Check,
  ClipboardCopy,
  Compass,
  Copy,
  Cpu,
  Download,
  ExternalLink,
  Flame,
  HardDrive,
  MemoryStick,
  Search,
  Send,
  Smartphone,
  Terminal as TerminalIcon,
  Wifi,
} from 'lucide-react';
import { api, formatIpcError, isTauriRuntime } from '../../services/api';
import { soundEngine } from '../../services/soundEngine';
import type { LogLevel, ServerSummary } from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { MetricCard } from '../../components/MetricCard';
import { formatDuration } from '../../components/format';
import { copyTextWithFallback, formatDiagnosticLogReport } from './logExport';

interface OverviewConsoleTabProps {
  server: ServerSummary;
}

const LOG_LEVEL_STYLE: Record<LogLevel, string> = {
  INFO: 'text-[#D1D5DB]',
  WARN: 'text-amber-300',
  ERROR: 'text-rose-400',
  DEBUG: 'text-[#6B7280]',
  SYSTEM: 'text-emerald-400',
};

export function OverviewConsoleTab({ server }: OverviewConsoleTabProps) {
  const sid = server.instance.id;
  const rawLogs = useStudioStore((s) => s.consoleLogs[sid]);
  const logs = useMemo(() => rawLogs ?? [], [rawLogs]);
  const host = useStudioStore((s) => s.hostTelemetry);
  const metrics = useStudioStore((s) => s.serverMetrics[sid]);
  const tunnel = useStudioStore((s) => s.tunnelStatus[sid]);
  const pushToast = useStudioStore((s) => s.pushToast);
  const setActiveTab = useStudioStore((s) => s.setActiveTab);

  const [filterLevel, setFilterLevel] = useState<'ALL' | LogLevel>('ALL');
  const [searchTerm, setSearchTerm] = useState('');
  const [autoScroll, setAutoScroll] = useState(true);
  const [commandInput, setCommandInput] = useState('');
  const [cmdHistory, setCmdHistory] = useState<string[]>([]);
  const [historyIdx, setHistoryIdx] = useState(-1);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [chunkyRadius, setChunkyRadius] = useState(3000);
  const [polledLanIp, setPolledLanIp] = useState<string | null>(null);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    let active = true;
    const refreshLan = () => {
      api
        .suggestFreePorts(server.instance.network.javaPort, server.instance.crossplay.bedrockPort)
        .then((res) => {
          if (active) setPolledLanIp(res.lanIp);
        })
        .catch(() => {});
    };
    refreshLan();
    window.addEventListener('online', refreshLan);
    return () => {
      active = false;
      window.removeEventListener('online', refreshLan);
    };
  }, [server.instance.network.javaPort, server.instance.crossplay.bedrockPort]);

  const lanIp = tunnel?.lanIp ?? polledLanIp;

  const filteredLogs = useMemo(() => {
    const q = searchTerm.trim().toLowerCase();
    return logs.filter((line) => {
      if (filterLevel !== 'ALL' && line.level !== filterLevel) return false;
      if (q && !line.clean.toLowerCase().includes(q)) return false;
      return true;
    });
  }, [logs, filterLevel, searchTerm]);

  const errorWarnCount = useMemo(
    () => logs.filter((l) => l.level === 'ERROR' || l.level === 'WARN').length,
    [logs],
  );

  const parentRef = useRef<HTMLDivElement | null>(null);
  const virtualizer = useVirtualizer({
    count: filteredLogs.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => 22,
    overscan: 20,
  });

  useEffect(() => {
    if (autoScroll && filteredLogs.length > 0) {
      virtualizer.scrollToIndex(filteredLogs.length - 1, { align: 'end' });
    }
  }, [filteredLogs.length, autoScroll, virtualizer]);

  const isAutonomousMode = server.instance.network.mode === 'aether-direct';
  const isLegacyPlayit = server.instance.network.mode === 'playit-tunnel';
  const isHybridBooster =
    isAutonomousMode && server.instance.network.bedrockRelayMode === 'playit-udp-hybrid';
  const advertisedEndpoints = tunnel?.bedrockAdvertisedEndpoints ?? [];
  const hasBedrock4gReady = advertisedEndpoints.length > 0 || Boolean(tunnel?.bedrockVerified);
  const webrtcPort =
    tunnel?.bedrockWebrtcPort ??
    (server.instance.crossplay.bedrockPort <= 65435
      ? server.instance.crossplay.bedrockPort + 100
      : server.instance.crossplay.bedrockPort - 100);

  const publicJavaEndpoint =
    tunnel?.javaEndpoint ??
    (isLegacyPlayit ? server.instance.network.playitJavaAddress : null) ??
    null;
  const hasPublicJava = Boolean(
    publicJavaEndpoint &&
      !publicJavaEndpoint.startsWith('localhost') &&
      !publicJavaEndpoint.startsWith('127.0.0.1'),
  );

  const publicBedrockHost =
    tunnel?.bedrockHost ??
    (isLegacyPlayit ? server.instance.network.playitBedrockAddress : null) ??
    null;
  const hasPublicBedrock = Boolean(
    publicBedrockHost &&
      publicBedrockHost !== 'localhost' &&
      publicBedrockHost !== '127.0.0.1',
  );
  const hasPublicEndpoint = hasPublicJava || hasPublicBedrock;

  const localHostDisplay = lanIp ?? 'localhost';
  const javaEndpoint =
    publicJavaEndpoint ?? `${localHostDisplay}:${server.instance.network.javaPort}`;
  const bedrockHost = publicBedrockHost ?? localHostDisplay;
  const bedrockPort =
    (hasPublicBedrock ? tunnel?.bedrockPort : null) ??
    (isLegacyPlayit ? server.instance.network.playitBedrockPort : null) ??
    server.instance.crossplay.bedrockPort;
  const isNetherNetP2p =
    hasPublicBedrock &&
    (bedrockPort === 443 ||
      (tunnel?.bedrockTransport ?? '').includes('WebRTC') ||
      (tunnel?.bedrockTransport ?? '').includes('NetherNet'));

  const copyText = async (key: string, value: string) => {
    const ok = await copyTextWithFallback(value);
    if (ok) {
      soundEngine.playCopy();
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1600);
    } else {
      pushToast('warning', 'Clipboard unavailable', value.slice(0, 120));
    }
  };

  const handleCopyAllLogs = async (onlyErrors = false) => {
    const report = formatDiagnosticLogReport(server, logs, onlyErrors);
    const key = onlyErrors ? 'copy-errors' : 'copy-all-logs';
    const ok = await copyTextWithFallback(report);
    if (ok) {
      soundEngine.playCopy();
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey(null), 1800);
      pushToast(
        'success',
        onlyErrors ? 'Log Error/Warn disalin!' : 'Seluruh log konsol disalin!',
        onlyErrors
          ? `${errorWarnCount} baris peringatan/error + info server siap ditempel.`
          : `${logs.length} baris log + info server siap ditempel untuk pelaporan.`,
      );
    } else {
      pushToast('error', 'Gagal menyalin log', 'Gunakan tombol Export untuk menyimpan file log.');
    }
  };

  const handleSendCommand = async () => {
    const trimmed = commandInput.trim();
    if (!trimmed) return;
    try {
      await api.sendConsoleCommand(sid, trimmed);
      setCmdHistory((prev) => [trimmed, ...prev.slice(0, 49)]);
      setHistoryIdx(-1);
      setCommandInput('');
    } catch (err) {
      pushToast('error', 'Command failed', formatIpcError(err));
    }
  };

  const handleExportLogs = async () => {
    try {
      const dest = await api.pickSavePath(`${server.instance.slug}-console.log`, 'log');
      if (!dest) return;
      const count = await api.exportConsoleLogs(sid, dest);
      pushToast('success', 'Console logs exported', `Saved ${count} lines cleanly.`);
    } catch (err) {
      pushToast('error', 'Export failed', formatIpcError(err));
    }
  };

  const handleStartChunky = async () => {
    try {
      await api.startChunkyPregen(sid, server.instance.activeWorld, chunkyRadius);
      pushToast(
        'info',
        'Chunky pre-generation started',
        `Pre-generating radius ${chunkyRadius} blocks on "${server.instance.activeWorld}".`,
      );
    } catch (err) {
      pushToast('error', 'Chunky failed', formatIpcError(err));
    }
  };

  const handleCancelChunky = async () => {
    try {
      await api.cancelChunkyPregen(sid);
      pushToast('info', 'Chunky cancelled', 'World pre-generation paused.');
    } catch (err) {
      pushToast('error', 'Cancel failed', formatIpcError(err));
    }
  };

  const tpsVal = metrics?.tps ?? server.tps;
  const tpsTone =
    tpsVal === null
      ? 'default'
      : tpsVal >= 19.0
        ? 'emerald'
        : tpsVal >= 16.0
          ? 'amber'
          : 'rose';

  const hostRamPct =
    host && host.ramTotalMb > 0 ? (host.ramUsedMb / host.ramTotalMb) * 100 : undefined;

  return (
    <div className="flex flex-col gap-4 h-full min-h-0">
      {/* Connection Share Card */}
      <section className="panel p-4 flex flex-col gap-3">
        <div className="flex flex-col lg:flex-row lg:items-center justify-between gap-4">
          <div className="space-y-1.5 min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <Wifi
                className={`h-4 w-4 ${hasPublicEndpoint && tunnel?.active ? 'text-emerald-400' : 'text-amber-400'}`}
              />
              <span className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB]">
                Connection Share Card
              </span>
              <span
                className={`px-2 py-0.5 rounded text-[10.5px] font-mono ${
                  hasPublicEndpoint && tunnel?.active
                    ? 'bg-emerald-500/12 text-emerald-400 border border-emerald-500/25'
                    : (isLegacyPlayit || isHybridBooster) && tunnel?.claimUrl
                      ? 'bg-amber-500/12 text-amber-300 border border-amber-500/25'
                      : 'bg-[#1B1E25] text-[#9CA3AF] border border-white/[0.07]'
                }`}
              >
                {hasPublicEndpoint && tunnel?.active
                  ? isAutonomousMode
                    ? 'AetherNet Mandiri Online'
                    : 'Public Online'
                  : (isLegacyPlayit || isHybridBooster) && tunnel?.claimUrl
                    ? isHybridBooster
                      ? 'Booster Perlu 1x Setup'
                      : 'Perlu Klaim Playit.gg'
                    : isAutonomousMode
                      ? server.status === 'online' || server.status === 'starting'
                        ? 'Menghubungkan Node Tercepat...'
                        : 'AetherNet Mandiri (Siap)'
                      : lanIp
                        ? 'Lokal & 1 Wi-Fi (LAN)'
                        : server.instance.network.mode}
              </span>
              {tunnel?.relayRegion && (
                <span className="px-2 py-0.5 rounded text-[10.5px] font-mono bg-emerald-500/[0.07] text-emerald-300 border border-emerald-500/20">
                  {tunnel.relayRegion}
                  {tunnel.latencyMs !== null && tunnel.latencyMs !== undefined
                    ? ` · ${tunnel.latencyMs} ms`
                    : ''}
                </span>
              )}
              {server.instance.crossplay.enabled && hasBedrock4gReady && (
                <span className="px-2 py-0.5 rounded text-[10.5px] font-mono bg-emerald-500/12 text-emerald-400 border border-emerald-500/25">
                  Bedrock 4G/5G Verified ✓
                </span>
              )}
              {isAutonomousMode && tunnel?.active && (
                <span
                  className="px-2 py-0.5 rounded text-[10.5px] font-mono bg-emerald-500/[0.06] text-emerald-300/90 border border-emerald-500/15"
                  title="Otomatis mendeteksi perubahan Wi-Fi/Router, menyinkronkan ulang UPnP, IPv4/IPv6, QUIC, dan Geyser secara real-time"
                >
                  Auto-Sync Wi-Fi ✓
                </span>
              )}
              {tunnel?.natType && (
                <span className="px-2 py-0.5 rounded text-[10.5px] font-mono bg-[#0E1014] text-[#9CA3AF] border border-white/[0.07]">
                  {tunnel.natType}
                </span>
              )}
              <span className="px-2 py-0.5 rounded text-[10.5px] font-mono tabular-nums bg-[#0E1014] text-[#9CA3AF] border border-white/[0.07]">
                Bind TCP :{server.instance.network.javaPort} · UDP :{server.instance.crossplay.bedrockPort} · WebRTC :{webrtcPort}
              </span>
            </div>
            <p className="text-xs text-[#9CA3AF]">
              {hasPublicEndpoint
                ? isAutonomousMode
                  ? tunnel?.directJavaEndpoint && javaEndpoint === tunnel.directJavaEndpoint
                    ? hasBedrock4gReady
                      ? `Mode 0-Relay Direct IPv4 aktif — tanpa website & tanpa relay perantara! Bedrock terverifikasi 4G/5G${advertisedEndpoints[0] ? ` (${advertisedEndpoints[0]})` : ' (Warden NXS ✓)'}. Untuk main di laptop/Wi-Fi ini, pakai tombol 0–1ms di bawah agar bebas hairpin lag.`
                      : 'Mode 0-Relay Direct IPv4 aktif untuk Java/TLauncher/Rust; Bedrock via NetherNet Direct WebRTC P2P.'
                    : hasBedrock4gReady
                      ? `Java berjalan via AetherNet QUIC Anti-Bufferbloat (Cubic · MTU 1280); Bedrock terverifikasi lintas jaringan & 4G/5G${advertisedEndpoints[0] ? ` (${advertisedEndpoints[0]})` : ' via Warden NXS P2P ✓'}. Main dari laptop/Wi-Fi ini? Pakai tombol 0–1ms di bawah!`
                      : '100% Mandiri tanpa website/login — teman dari luar Wi-Fi & luar negeri bisa langsung masuk via AetherNet QUIC (Cubic · MTU 1280) & Bedrock NetherNet WebRTC P2P.'
                  : 'Alamat publik siap dibagikan ke teman lintas wilayah — tanpa VPN/Hamachi di HP maupun PC.'
                : isLegacyPlayit && tunnel?.claimUrl
                  ? `Klik Claim Link di bawah untuk menghubungkan Playit.gg, atau pindah ke mode AetherNet Mandiri (tanpa website) di tab Network.`
                  : `Mode AetherNet Mandiri (Zero-Website) akan otomatis memilih jalur Direct 0-Relay atau QUIC Anti-Bufferbloat tercepat saat server dinyalakan.`}
            </p>
            {/* Compact 1-click Local (0ms), LAN (1ms) & Direct IPv4/IPv6 helper pills */}
            <div className="pt-0.5 flex flex-wrap items-center gap-2 text-[11px] font-mono">
              <span className="text-[10px] uppercase tracking-wider text-emerald-400/90 font-sans font-semibold">
                Lokal / 1 Wi-Fi (0–1ms):
              </span>
              <button
                type="button"
                onClick={() =>
                  void copyText('local-java', `localhost:${server.instance.network.javaPort}`)
                }
                className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-emerald-500/[0.08] hover:bg-emerald-500/15 text-emerald-300 border border-emerald-500/20 transition-colors cursor-pointer"
                title="WAJIB gunakan ini saat main Java di laptop yang sama (0ms langsung tanpa putar ke internet/hairpin)"
              >
                <span>Laptop Ini (0ms): localhost:{server.instance.network.javaPort}</span>
                {copiedKey === 'local-java' ? (
                  <Check className="h-3 w-3 text-emerald-400" />
                ) : (
                  <Copy className="h-3 w-3" />
                )}
              </button>
              {lanIp && (
                <button
                  type="button"
                  onClick={() =>
                    void copyText('lan-java', `${lanIp}:${server.instance.network.javaPort}`)
                  }
                  className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-[#0E1014] hover:bg-white/[0.06] text-[#9CA3AF] hover:text-[#F3F4F6] border border-white/[0.07] transition-colors cursor-pointer"
                  title="Salin alamat Java 1 Wi-Fi (LAN 1ms tanpa internet)"
                >
                  <span>Java 1 Wi-Fi: {lanIp}:{server.instance.network.javaPort}</span>
                  {copiedKey === 'lan-java' ? (
                    <Check className="h-3 w-3 text-emerald-400" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                </button>
              )}
              {lanIp && server.instance.crossplay.enabled && (
                <button
                  type="button"
                  onClick={() =>
                    void copyText(
                      'lan-bedrock',
                      `${lanIp} (Port: ${server.instance.crossplay.bedrockPort})`,
                    )
                  }
                  className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-[#0E1014] hover:bg-white/[0.06] text-[#9CA3AF] hover:text-[#F3F4F6] border border-white/[0.07] transition-colors cursor-pointer"
                  title="Gunakan ini di HP/PC Bedrock yang berada di Wi-Fi yang sama (1ms tanpa lag)"
                >
                  <span>
                    Bedrock 1 Wi-Fi: {lanIp} · UDP {server.instance.crossplay.bedrockPort}
                  </span>
                  {copiedKey === 'lan-bedrock' ? (
                    <Check className="h-3 w-3 text-emerald-400" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                </button>
              )}
              {tunnel?.directJavaEndpoint && tunnel.directJavaEndpoint !== javaEndpoint && (
                <button
                  type="button"
                  onClick={() => void copyText('direct-v4', tunnel.directJavaEndpoint!)}
                  className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-emerald-500/[0.08] hover:bg-emerald-500/15 text-emerald-300 border border-emerald-500/20 transition-colors cursor-pointer"
                  title="Salin alamat Direct Public IPv4 (0 Relay)"
                >
                  <span>Direct IPv4 (0-Relay): {tunnel.directJavaEndpoint}</span>
                  {copiedKey === 'direct-v4' ? (
                    <Check className="h-3 w-3 text-emerald-400" />
                  ) : (
                    <Copy className="h-3 w-3" />
                  )}
                </button>
              )}
              {tunnel?.directIpv6Endpoint && (
                <button
                  type="button"
                  onClick={() => void copyText('direct-v6', tunnel.directIpv6Endpoint!)}
                  className="inline-flex items-center gap-1.5 px-2 py-0.5 rounded bg-emerald-500/[0.06] hover:bg-emerald-500/15 text-emerald-300/90 border border-emerald-500/20 transition-colors cursor-pointer max-w-[290px]"
                  title={`Salin alamat Direct Public IPv6 (0-Relay Global/Luar Negeri): ${tunnel.directIpv6Endpoint}`}
                >
                  <span className="truncate">
                    0-Relay IPv6: {tunnel.directIpv6Endpoint}
                  </span>
                  {copiedKey === 'direct-v6' ? (
                    <Check className="h-3 w-3 text-emerald-400 shrink-0" />
                  ) : (
                    <Copy className="h-3 w-3 shrink-0" />
                  )}
                </button>
              )}
            </div>
            {(isLegacyPlayit || isHybridBooster) && tunnel?.claimUrl && (
              <div className="pt-1 flex flex-wrap items-center gap-2">
                <Button
                  variant="amber"
                  size="xs"
                  icon={<ExternalLink className="h-3 w-3" />}
                  onClick={() => void api.openExternalUrl(tunnel.claimUrl!)}
                >
                  {isHybridBooster
                    ? `Setup Playit UDP Booster (Port ${webrtcPort})`
                    : 'Open Playit.gg First-Time Claim Link'}
                </Button>
                <span className="text-[11px] text-amber-300/90 font-mono truncate max-w-xs">
                  {tunnel.claimUrl}
                </span>
              </div>
            )}
          </div>

          <div className="flex flex-wrap items-stretch gap-2.5 shrink-0">
            {/* Java / Rust Client Card */}
            <div className="panel-elevated px-3 py-2 flex items-center gap-3 min-w-[235px]">
              <TerminalIcon className="h-4 w-4 text-[#9CA3AF] shrink-0" />
              <div className="min-w-0 flex-1">
                <div className="text-[10px] uppercase tracking-wider text-[#9CA3AF]">
                  Java / TLauncher / Rust ({hasPublicJava ? 'Public Global' : lanIp ? 'LAN' : 'Local'})
                </div>
                <div className="text-xs font-mono text-[#F3F4F6] truncate select-all">
                  {javaEndpoint}
                </div>
              </div>
              <button
                type="button"
                onClick={() => void copyText('java', javaEndpoint)}
                className="p-1.5 rounded-md hover:bg-white/[0.08] text-zinc-400 hover:text-white cursor-pointer"
                title="Copy Java / Rust endpoint"
              >
                {copiedKey === 'java' ? (
                  <Check className="h-3.5 w-3.5 text-emerald-400" />
                ) : (
                  <Copy className="h-3.5 w-3.5" />
                )}
              </button>
            </div>

            {/* Bedrock Client Card */}
            {server.instance.crossplay.enabled && (
              <div className="panel-elevated px-3 py-2 flex items-center gap-3 min-w-[265px]">
                <Smartphone className="h-4 w-4 text-emerald-400 shrink-0" />
                <div className="min-w-0 flex-1">
                  <div className="text-[10px] uppercase tracking-wider text-[#9CA3AF]">
                    Bedrock HP / PC ({hasBedrock4gReady ? '4G/5G Ready' : isNetherNetP2p ? 'Direct P2P Global' : hasPublicBedrock ? 'Public' : lanIp ? 'LAN' : 'Local'})
                  </div>
                  <div className="flex items-center gap-2 text-xs font-mono text-[#F3F4F6]">
                    <span className="truncate select-all">{bedrockHost}</span>
                    <span className="text-white/20">|</span>
                    <span className="tabular-nums text-emerald-400 select-all">
                      {isNetherNetP2p ? `Port ${bedrockPort}` : `UDP ${bedrockPort}`}
                    </span>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => void copyText('bedrock', `${bedrockHost} (Port: ${bedrockPort})`)}
                  className="p-1.5 rounded-md hover:bg-white/[0.08] text-zinc-400 hover:text-white cursor-pointer"
                  title="Copy Bedrock address & port"
                >
                  {copiedKey === 'bedrock' ? (
                    <Check className="h-3.5 w-3.5 text-emerald-400" />
                  ) : (
                    <Copy className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
            )}
          </div>
        </div>

        {/* Live Bedrock NAT / Door (InitialConnection-83) Diagnostic Banner */}
        {server.instance.crossplay.enabled && tunnel?.bedrockNatWarning && !hasBedrock4gReady && (
          <div className="rounded-lg border border-amber-500/25 bg-amber-500/[0.06] px-3.5 py-2.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
            <div className="flex items-start gap-2.5 min-w-0">
              <AlertTriangle className="h-4 w-4 text-amber-400 shrink-0 mt-0.5" />
              <div className="min-w-0">
                <div className="text-xs font-semibold text-amber-200">
                  Bedrock Lintas Jaringan / Data Seluler 4G-5G Terbatas (Anti-Error &ldquo;Door&rdquo;)
                </div>
                <p className="text-[11px] text-amber-100/80 mt-0.5 leading-relaxed">
                  {tunnel.bedrockNatWarning}
                </p>
                {tunnel.firewallWarning && (
                  <p className="text-[10.5px] font-mono text-amber-300/90 mt-1">
                    {tunnel.firewallWarning}
                  </p>
                )}
              </div>
            </div>
            <Button
              variant="amber"
              size="xs"
              className="shrink-0"
              onClick={() => setActiveTab('network')}
            >
              Atasi Error Door (Bedrock Booster)
            </Button>
          </div>
        )}
      </section>

      {/* Real-time Telemetry Grid */}
      <section className="grid grid-cols-2 lg:grid-cols-5 gap-3">
        <MetricCard
          label="Server TPS"
          value={tpsVal !== null ? tpsVal.toFixed(1) : '—'}
          sublabel={
            metrics?.mspt !== null && metrics?.mspt !== undefined
              ? `${metrics.mspt.toFixed(1)} mspt`
              : server.status === 'online'
                ? formatDuration(metrics?.uptimeSecs ?? 0)
                : 'Offline'
          }
          progressPct={tpsVal !== null ? (tpsVal / 20) * 100 : undefined}
          tone={tpsTone}
          icon={<Activity className="h-3.5 w-3.5" />}
        />
        <MetricCard
          label="JVM Memory"
          value={metrics ? `${metrics.processRamMb} MB` : '0 MB'}
          sublabel={`Max ${server.instance.performance.maxRamMb} MB`}
          progressPct={
            metrics
              ? (metrics.processRamMb / Math.max(1, server.instance.performance.maxRamMb)) * 100
              : 0
          }
          icon={<MemoryStick className="h-3.5 w-3.5" />}
        />
        <MetricCard
          label="Host CPU"
          value={host ? `${host.cpuUsagePct.toFixed(0)}%` : '—'}
          sublabel={host ? `${host.cpuCores} cores` : undefined}
          progressPct={host?.cpuUsagePct}
          tone={host && host.cpuUsagePct > 85 ? 'amber' : 'default'}
          icon={<Cpu className="h-3.5 w-3.5" />}
        />
        <MetricCard
          label="Thermal Guard"
          value={
            host?.cpuTempCelsius !== null && host?.cpuTempCelsius !== undefined
              ? `${host.cpuTempCelsius.toFixed(1)}°C`
              : 'N/A'
          }
          sublabel={
            host?.thermalWarning
              ? 'Above 85°C threshold'
              : host?.antiSleepActive
                ? 'Anti-Sleep Active'
                : 'Normal'
          }
          tone={host?.thermalWarning ? 'amber' : 'default'}
          icon={<Flame className="h-3.5 w-3.5" />}
        />
        <MetricCard
          label="Disk Free"
          value={host ? `${host.diskFreeGb.toFixed(1)} GB` : '—'}
          sublabel={
            hostRamPct !== undefined
              ? `Host RAM ${hostRamPct.toFixed(0)}%`
              : undefined
          }
          icon={<HardDrive className="h-3.5 w-3.5" />}
        />
      </section>

      {/* Chunky Distant-Map Pre-Generator Bar */}
      <section className="panel px-4 py-2.5 flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2.5">
          <Compass className="h-4 w-4 text-emerald-400 shrink-0" />
          <div>
            <div className="text-xs font-medium text-[#F3F4F6]">
              Chunky World Pre-Generator
              {metrics?.chunky?.running && (
                <span className="ml-2 font-mono tabular-nums text-emerald-400">
                  {metrics.chunky.progressPct.toFixed(1)}% • {metrics.chunky.rateCps.toFixed(1)} cps • ETA {metrics.chunky.eta}
                </span>
              )}
            </div>
            <div className="text-[11px] text-[#9CA3AF]">
              Pre-generate chunks so players at distant Coordinates A &amp; B experience zero chunk lag.
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2">
          <select
            className="input-field py-1 text-xs font-mono"
            value={chunkyRadius}
            onChange={(e) => setChunkyRadius(Number(e.target.value))}
          >
            <option value={2000}>Radius 2,000 blocks</option>
            <option value={3000}>Radius 3,000 blocks</option>
            <option value={5000}>Radius 5,000 blocks</option>
            <option value={8000}>Radius 8,000 blocks</option>
            <option value={10000}>Radius 10,000 blocks</option>
          </select>
          {metrics?.chunky?.running ? (
            <Button variant="danger" size="xs" onClick={() => void handleCancelChunky()}>
              Stop Pre-Gen
            </Button>
          ) : (
            <Button
              variant="secondary"
              size="xs"
              disabled={server.status !== 'online'}
              onClick={() => void handleStartChunky()}
            >
              Pre-Generate
            </Button>
          )}
        </div>
      </section>

      {/* Virtualized Interactive Console */}
      <section className="panel flex-1 min-h-[280px] flex flex-col overflow-hidden">
        {/* Console Toolbar */}
        <div className="px-3.5 py-2 border-b border-white/[0.07] bg-[#0F1116] flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-1">
            {(['ALL', 'INFO', 'WARN', 'ERROR'] as const).map((lvl) => (
              <button
                key={lvl}
                type="button"
                onClick={() => setFilterLevel(lvl)}
                className={`px-2 py-0.5 rounded text-[11px] font-mono transition-colors cursor-pointer ${
                  filterLevel === lvl
                    ? 'bg-[#1B1E25] text-[#F3F4F6] border border-white/15'
                    : 'text-[#6B7280] hover:text-[#D1D5DB]'
                }`}
              >
                {lvl}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-2">
            <div className="relative">
              <Search className="h-3 w-3 text-[#6B7280] absolute left-2.5 top-2" />
              <input
                value={searchTerm}
                onChange={(e) => setSearchTerm(e.target.value)}
                placeholder="Filter logs..."
                className="input-field pl-7 py-1 text-xs w-44"
              />
            </div>
            <label className="inline-flex items-center gap-1.5 text-[11px] text-[#9CA3AF] cursor-pointer select-none">
              <input
                type="checkbox"
                checked={autoScroll}
                onChange={(e) => setAutoScroll(e.target.checked)}
                className="accent-emerald-500"
              />
              Follow
            </label>
            {errorWarnCount > 0 && (
              <Button
                variant="amber"
                size="xs"
                silent
                icon={
                  copiedKey === 'copy-errors' ? (
                    <Check className="h-3 w-3 text-emerald-400" />
                  ) : (
                    <AlertTriangle className="h-3 w-3" />
                  )
                }
                onClick={() => void handleCopyAllLogs(true)}
                title="Salin semua baris WARN & ERROR beserta info server untuk pelaporan cepat"
              >
                {copiedKey === 'copy-errors' ? 'Disalin!' : `Salin Error (${errorWarnCount})`}
              </Button>
            )}
            <Button
              variant="emerald"
              size="xs"
              silent
              icon={
                copiedKey === 'copy-all-logs' ? (
                  <Check className="h-3 w-3" />
                ) : (
                  <ClipboardCopy className="h-3 w-3" />
                )
              }
              onClick={() => void handleCopyAllLogs(false)}
              title="Salin seluruh log konsol & info server sekaligus ke clipboard"
            >
              {copiedKey === 'copy-all-logs' ? 'Tersalin!' : 'Salin Semua Log'}
            </Button>
            <Button
              variant="ghost"
              size="xs"
              icon={<Download className="h-3 w-3" />}
              onClick={() => void handleExportLogs()}
            >
              Export
            </Button>
          </div>
        </div>

        {/* Virtualized Log Stream */}
        <div
          ref={parentRef}
          className="flex-1 overflow-y-auto bg-[#0A0B0E] px-3.5 py-2 font-mono text-[12px]"
        >
          {filteredLogs.length === 0 ? (
            <div className="h-full flex items-center justify-center text-xs text-[#6B7280]">
              {server.status === 'offline'
                ? 'Server is offline. Click Start to stream live console output.'
                : 'Waiting for console output...'}
            </div>
          ) : (
            <div
              style={{
                height: `${virtualizer.getTotalSize()}px`,
                width: '100%',
                position: 'relative',
              }}
            >
              {virtualizer.getVirtualItems().map((vRow) => {
                const entry = filteredLogs[vRow.index];
                if (!entry) return null;
                return (
                  <div
                    key={entry.id}
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      transform: `translateY(${vRow.start}px)`,
                    }}
                    className={`whitespace-pre leading-[22px] truncate ${LOG_LEVEL_STYLE[entry.level]}`}
                    title={entry.clean}
                  >
                    <span className="text-[#4B5563] mr-2 select-none tabular-nums">
                      {entry.timestamp.slice(11, 19)}
                    </span>
                    {entry.clean}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Command Input */}
        <div className="px-3 py-2 border-t border-white/[0.07] bg-[#0F1116] flex items-center gap-2">
          <span className="font-mono text-xs text-emerald-400 select-none pl-1">&gt;</span>
          <input
            value={commandInput}
            onChange={(e) => setCommandInput(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                void handleSendCommand();
              } else if (e.key === 'ArrowUp' && cmdHistory.length > 0) {
                e.preventDefault();
                const next = Math.min(historyIdx + 1, cmdHistory.length - 1);
                setHistoryIdx(next);
                setCommandInput(cmdHistory[next] ?? '');
              } else if (e.key === 'ArrowDown') {
                e.preventDefault();
                const next = historyIdx - 1;
                setHistoryIdx(next);
                setCommandInput(next >= 0 ? (cmdHistory[next] ?? '') : '');
              }
            }}
            disabled={server.status !== 'online' && server.status !== 'starting'}
            placeholder={
              server.status === 'online'
                ? 'Type Minecraft console command (e.g., tps, list, say Hello, op Steve)...'
                : 'Start the server to send console commands'
            }
            className="flex-1 bg-transparent text-xs font-mono text-[#F3F4F6] outline-none placeholder:text-[#6B7280] disabled:opacity-50"
          />
          <Button
            variant="secondary"
            size="xs"
            disabled={!commandInput.trim() || server.status === 'offline'}
            icon={<Send className="h-3 w-3" />}
            onClick={() => void handleSendCommand()}
          >
            Send
          </Button>
        </div>
      </section>
    </div>
  );
}
