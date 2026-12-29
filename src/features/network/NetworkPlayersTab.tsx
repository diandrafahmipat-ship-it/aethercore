import { useEffect, useState } from 'react';
import {
  Activity,
  AlertTriangle,
  Ban,
  CheckCircle2,
  ExternalLink,
  Laptop,
  MapPin,
  Network,
  Play,
  RefreshCw,
  Shield,
  Smartphone,
  Square,
  UserCheck,
  UserMinus,
  Users,
  Zap,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import type {
  BedrockRelayMode,
  NetworkMode,
  PortCheckReport,
  ServerSummary,
} from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { RolesPermissionsPanel } from './RolesPermissionsPanel';

interface NetworkPlayersTabProps {
  server: ServerSummary;
}

export function NetworkPlayersTab({ server }: NetworkPlayersTabProps) {
  const sid = server.instance.id;
  const tunnel = useStudioStore((s) => s.tunnelStatus[sid]);
  const metrics = useStudioStore((s) => s.serverMetrics[sid]);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const setTunnelStatus = useStudioStore((s) => s.setTunnelStatus);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [mode, setMode] = useState<NetworkMode>(server.instance.network.mode);
  const [bedrockRelayMode, setBedrockRelayMode] = useState<BedrockRelayMode>(
    server.instance.network.bedrockRelayMode ?? 'auto-p2p',
  );
  const [bedrockRelayEndpoint, setBedrockRelayEndpoint] = useState(
    server.instance.network.bedrockRelayEndpoint ?? '',
  );
  const [playitJava, setPlayitJava] = useState(
    server.instance.network.playitJavaAddress ?? '',
  );
  const [playitBedrockHost, setPlayitBedrockHost] = useState(
    server.instance.network.playitBedrockAddress ?? '',
  );
  const [playitBedrockPort, setPlayitBedrockPort] = useState(
    String(server.instance.network.playitBedrockPort ?? server.instance.crossplay.bedrockPort),
  );
  const [relayHost, setRelayHost] = useState(
    server.instance.network.customRelayHost ?? '',
  );
  const [relayJavaPort, setRelayJavaPort] = useState(
    String(server.instance.network.customRelayJavaPort ?? server.instance.network.javaPort),
  );
  const [relayBedrockPort, setRelayBedrockPort] = useState(
    String(server.instance.network.customRelayBedrockPort ?? server.instance.network.bedrockPort),
  );

  const [busyTunnel, setBusyTunnel] = useState(false);
  const [probingNat, setProbingNat] = useState(false);
  const [savingNet, setSavingNet] = useState(false);
  const [portReport, setPortReport] = useState<PortCheckReport | null>(null);
  const [checkingPorts, setCheckingPorts] = useState(false);
  const [tpCoords, setTpCoords] = useState('0 100 0');
  const [manualPlayer, setManualPlayer] = useState('');

  useEffect(() => {
    setMode(server.instance.network.mode);
    setBedrockRelayMode(server.instance.network.bedrockRelayMode ?? 'auto-p2p');
    setBedrockRelayEndpoint(server.instance.network.bedrockRelayEndpoint ?? '');
  }, [
    server.instance.id,
    server.instance.network.mode,
    server.instance.network.bedrockRelayMode,
    server.instance.network.bedrockRelayEndpoint,
  ]);

  const players = metrics?.onlinePlayers ?? [];
  const webrtcPort =
    tunnel?.bedrockWebrtcPort ??
    (server.instance.crossplay.bedrockPort <= 65435
      ? server.instance.crossplay.bedrockPort + 100
      : server.instance.crossplay.bedrockPort - 100);
  const advertisedEndpoints = tunnel?.bedrockAdvertisedEndpoints ?? [];

  const persistNetworkConfig = async (
    nextMode: NetworkMode,
    nextBedrockRelayMode: BedrockRelayMode,
    nextBedrockRelayEndpoint: string,
    toastTitle = 'Pengaturan jaringan disimpan',
  ) => {
    setSavingNet(true);
    try {
      const updated = {
        ...server.instance,
        network: {
          ...server.instance.network,
          mode: nextMode,
          playitJavaAddress: playitJava.trim() || null,
          playitBedrockAddress: playitBedrockHost.trim() || null,
          playitBedrockPort: Number(playitBedrockPort) || null,
          customRelayHost: relayHost.trim() || null,
          customRelayJavaPort: Number(relayJavaPort) || null,
          customRelayBedrockPort: Number(relayBedrockPort) || null,
          upnpEnabled: nextMode === 'aether-direct' || nextMode === 'direct-upnp',
          bedrockRelayMode: nextBedrockRelayMode,
          bedrockRelayEndpoint: nextBedrockRelayEndpoint.trim() || null,
        },
      };
      await api.updateServerConfig(updated);
      await refreshServers();
      pushToast(
        'success',
        toastTitle,
        server.status === 'online'
          ? 'Konfigurasi Geyser & jaringan langsung disinkronkan (geyser reload dikirim).'
          : `Mode aktif: ${nextMode} · Bedrock: ${nextBedrockRelayMode}`,
      );
    } catch (err) {
      pushToast('error', 'Save failed', formatIpcError(err));
    } finally {
      setSavingNet(false);
    }
  };

  const handleSaveNetwork = async () => {
    await persistNetworkConfig(mode, bedrockRelayMode, bedrockRelayEndpoint);
  };

  const handleQuickEnableBooster = async () => {
    setMode('aether-direct');
    setBedrockRelayMode('playit-udp-hybrid');
    await persistNetworkConfig(
      'aether-direct',
      'playit-udp-hybrid',
      bedrockRelayEndpoint,
      'Bedrock CGNAT Booster diaktifkan!',
    );
  };

  const handleProbeNat = async () => {
    setProbingNat(true);
    try {
      const status = await api.probeServerNat(sid);
      setTunnelStatus(status);
      pushToast(
        status.bedrockAdvertisedEndpoints && status.bedrockAdvertisedEndpoints.length > 0
          ? 'success'
          : 'info',
        'Diagnostik NAT & UPnP selesai',
        status.bedrockAdvertisedEndpoints && status.bedrockAdvertisedEndpoints.length > 0
          ? `Jalur Bedrock 4G/5G terverifikasi: ${status.bedrockAdvertisedEndpoints.join(', ')}`
          : status.natType ?? 'Hasil NAT diperbarui.',
      );
    } catch (err) {
      pushToast('error', 'Gagal menguji NAT', formatIpcError(err));
    } finally {
      setProbingNat(false);
    }
  };

  const handleStartTunnel = async () => {
    setBusyTunnel(true);
    try {
      const status = await api.startTunnel(sid);
      setTunnelStatus(status);
      pushToast('success', 'AetherNet aktif', status.message);
    } catch (err) {
      pushToast('error', 'Gagal mengaktifkan jaringan publik', formatIpcError(err));
    } finally {
      setBusyTunnel(false);
    }
  };

  const handleStopTunnel = async () => {
    setBusyTunnel(true);
    try {
      await api.stopTunnel(sid);
      pushToast('info', 'Koneksi publik dihentikan', 'Tunnel / port mapping telah dimatikan.');
    } catch (err) {
      pushToast('error', 'Gagal menghentikan koneksi', formatIpcError(err));
    } finally {
      setBusyTunnel(false);
    }
  };

  const handlePortCheck = async () => {
    setCheckingPorts(true);
    try {
      const report = await api.checkServerPorts(sid);
      setPortReport(report);
    } catch (err) {
      pushToast('error', 'Port check failed', formatIpcError(err));
    } finally {
      setCheckingPorts(false);
    }
  };

  const runPlayerAction = async (action: string, username: string, extra?: string) => {
    if (!username.trim()) return;
    try {
      await api.playerAction(sid, action, username.trim(), extra);
      pushToast('success', `Executed ${action}`, `Target: ${username}`);
    } catch (err) {
      pushToast('error', `Player action failed`, formatIpcError(err));
    }
  };

  return (
    <div className="space-y-5 overflow-y-auto pr-1 pb-6">
      {/* Network & Tunnel Manager */}
      <section className="panel p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
              <Network className="h-4 w-4 text-emerald-400" />
              AetherNet Public Connectivity (Zero-Website)
            </h2>
            <p className="text-xs text-[#9CA3AF] mt-0.5">
              Publikasikan server secara mandiri untuk teman lintas Wi-Fi hingga luar negeri — tanpa website, tanpa login, tanpa VPN di perangkat pemain.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Button
              variant="secondary"
              size="xs"
              disabled={probingNat}
              icon={<RefreshCw className={`h-3.5 w-3.5 ${probingNat ? 'animate-spin' : ''}`} />}
              onClick={() => void handleProbeNat()}
            >
              {probingNat ? 'Menguji NAT...' : 'Test Ulang NAT & UPnP'}
            </Button>
            <Button
              variant="secondary"
              size="xs"
              disabled={checkingPorts}
              icon={<Activity className="h-3.5 w-3.5" />}
              onClick={() => void handlePortCheck()}
            >
              {checkingPorts ? 'Checking...' : 'Check Ports & Ping'}
            </Button>
            {tunnel?.active ? (
              <Button
                variant="danger"
                size="xs"
                disabled={busyTunnel}
                icon={<Square className="h-3 w-3 fill-current" />}
                onClick={() => void handleStopTunnel()}
              >
                Stop Public Net
              </Button>
            ) : (
              <Button
                variant="emerald"
                size="xs"
                disabled={busyTunnel}
                icon={<Play className="h-3 w-3 fill-current" />}
                onClick={() => void handleStartTunnel()}
              >
                Start Public Net
              </Button>
            )}
          </div>
        </div>

        {/* 4 Modes */}
        <div className="grid grid-cols-1 md:grid-cols-2 lg:grid-cols-4 gap-2.5">
          {[
            {
              id: 'aether-direct' as NetworkMode,
              title: 'AetherNet Mandiri (Default)',
              badge: 'Tanpa Website',
              desc: '100% otomatis: UPnP/NAT-PMP Direct + node QUIC tercepat (Asia-Pacific ~50ms) untuk Java/Rust & NetherNet WebRTC untuk Bedrock.',
            },
            {
              id: 'direct-upnp' as NetworkMode,
              title: 'Direct IPv4/IPv6 (0 Relay)',
              badge: 'Latensi 0ms',
              desc: 'Membuka port router otomatis via UPnP IGD / NAT-PMP & mendeteksi IPv6 publik langsung tanpa server perantara.',
            },
            {
              id: 'custom-relay' as NetworkMode,
              title: 'Custom Relay / FRP / VPS',
              badge: 'Lanjutan',
              desc: 'Gunakan domain atau VPS reverse proxy milik Anda sendiri dengan port Java TCP & Bedrock UDP terpisah.',
            },
            {
              id: 'playit-tunnel' as NetworkMode,
              title: 'Playit.gg (Opsional)',
              badge: 'Perlu Website',
              desc: 'Mode tunnel Playit.gg klasik bila Anda ingin memakai alamat statis dari akun Playit.gg Anda.',
            },
          ].map((m) => (
            <button
              key={m.id}
              type="button"
              onClick={() => setMode(m.id)}
              className={`text-left p-3 rounded-lg border transition-colors cursor-pointer ${
                mode === m.id
                  ? 'bg-[#1B1E25] border-emerald-500/40'
                  : 'bg-[#0E1014] border-white/[0.06] hover:border-white/[0.14]'
              }`}
            >
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-semibold text-[#F3F4F6]">{m.title}</span>
                <span className="px-1.5 py-0.5 rounded text-[9.5px] font-mono bg-white/[0.05] text-[#9CA3AF]">
                  {m.badge}
                </span>
              </div>
              <p className="text-[11px] text-[#9CA3AF] mt-1 leading-relaxed">{m.desc}</p>
            </button>
          ))}
        </div>

        {/* Mode-specific status & configuration */}
        {(mode === 'aether-direct' || mode === 'direct-upnp') && (
          <div className="panel-elevated p-4 space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-medium text-[#E5E7EB]">
                Status Jaringan:{' '}
                <span className="text-emerald-400">
                  {tunnel?.message ?? 'Siap aktif otomatis saat Start Server'}
                </span>
              </span>
              {tunnel?.latencyMs !== null && tunnel?.latencyMs !== undefined && (
                <span className="text-xs font-mono tabular-nums text-emerald-400">
                  Edge RTT: {tunnel.latencyMs} ms
                </span>
              )}
            </div>
            <div className="grid grid-cols-1 md:grid-cols-4 gap-2.5 text-xs font-mono">
              <div className="bg-[#0E1014] border border-white/[0.06] rounded-md p-2.5">
                <div className="text-[10px] uppercase text-[#6B7280]">Topologi NAT (STUN)</div>
                <div className="text-[#E5E7EB] mt-0.5 truncate">
                  {tunnel?.natType ?? 'Terdeteksi saat Start'}
                </div>
              </div>
              <div className="bg-[#0E1014] border border-white/[0.06] rounded-md p-2.5">
                <div className="text-[10px] uppercase text-[#6B7280]">Public IPv4 / UPnP</div>
                <div className="text-[#E5E7EB] mt-0.5 truncate">
                  {tunnel?.publicIp ?? '—'} {tunnel?.upnpMapped ? '(Mapped ✓)' : ''}
                </div>
              </div>
              <div className="bg-[#0E1014] border border-white/[0.06] rounded-md p-2.5">
                <div className="text-[10px] uppercase text-[#6B7280]">Java QUIC / Direct Edge</div>
                <div className="text-emerald-400 mt-0.5 truncate">
                  {tunnel?.relayRegion ?? 'Auto-Benchmark Terdekat'}
                </div>
              </div>
              <div className="bg-[#0E1014] border border-white/[0.06] rounded-md p-2.5">
                <div className="text-[10px] uppercase text-[#6B7280]">Bedrock WebRTC UDP</div>
                <div className="text-emerald-400 mt-0.5 truncate">
                  {advertisedEndpoints.length > 0
                    ? `4G/5G ✓ (${advertisedEndpoints[0]})`
                    : tunnel?.bedrockTransport ?? `Lokal UDP :${webrtcPort}`}
                </div>
              </div>
            </div>

            {/* Bedrock Remote Access / Anti-Error "Door" (InitialConnection-83) Section */}
            {server.instance.crossplay.enabled && (
              <div className="border-t border-white/[0.07] pt-4 space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h3 className="text-xs font-semibold text-[#F3F4F6] flex items-center gap-1.5">
                      <Smartphone className="h-3.5 w-3.5 text-emerald-400" />
                      Bedrock Lintas Jaringan &amp; Data Seluler 4G/5G (Solusi Error &ldquo;Door&rdquo;)
                    </h3>
                    <p className="text-[11px] text-[#9CA3AF] mt-0.5">
                      Minecraft Bedrock 1.26.60+ memakai WebRTC UDP (port lokal{' '}
                      <code className="font-mono text-[#E5E7EB]">{webrtcPort}</code>). Jika ISP Anda memakai CGNAT (IndiHome) dan teman di HP data seluler 4G/5G terkena error{' '}
                      <code className="font-mono text-amber-300">Door (InitialConnection-83)</code>, aktifkan{' '}
                      <strong className="text-[#F3F4F6]">Bedrock CGNAT Booster</strong> di bawah — Java tetap 100% tanpa website &amp; super cepat!
                    </p>
                  </div>
                  {(advertisedEndpoints.length > 0 || tunnel?.bedrockVerified) && (
                    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10.5px] font-mono bg-emerald-500/12 text-emerald-400 border border-emerald-500/25">
                      <CheckCircle2 className="h-3 w-3" />
                      {advertisedEndpoints.length > 0
                        ? `Advertised: ${advertisedEndpoints.join(', ')}`
                        : 'Warden NXS 4G/5G Verified ✓'}
                    </span>
                  )}
                </div>

                {/* Live NAT / Firewall warning callout */}
                {tunnel?.bedrockNatWarning &&
                  advertisedEndpoints.length === 0 &&
                  !tunnel?.bedrockVerified && (
                  <div className="rounded-lg border border-amber-500/25 bg-amber-500/[0.06] px-3 py-2.5 flex flex-col sm:flex-row sm:items-center justify-between gap-2.5">
                    <div className="flex items-start gap-2 min-w-0">
                      <AlertTriangle className="h-4 w-4 text-amber-400 shrink-0 mt-0.5" />
                      <div className="text-[11px] text-amber-100/90 leading-relaxed">
                        {tunnel.bedrockNatWarning}
                      </div>
                    </div>
                    {bedrockRelayMode === 'auto-p2p' && (
                      <Button
                        variant="amber"
                        size="xs"
                        disabled={savingNet}
                        className="shrink-0"
                        icon={<Zap className="h-3 w-3" />}
                        onClick={() => void handleQuickEnableBooster()}
                      >
                        Aktifkan Bedrock Booster
                      </Button>
                    )}
                  </div>
                )}

                {tunnel?.firewallWarning && (
                  <div className="rounded-md border border-white/[0.08] bg-[#0E1014] px-3 py-2 text-[11px] font-mono text-amber-300/90">
                    {tunnel.firewallWarning}
                  </div>
                )}

                {/* 3 Bedrock Relay Modes */}
                <div className="grid grid-cols-1 md:grid-cols-3 gap-2.5">
                  {[
                    {
                      id: 'auto-p2p' as BedrockRelayMode,
                      title: 'Auto Direct P2P (0 Website)',
                      badge: '0 Relay',
                      desc: `Otomatis UPnP/NAT-PMP + IPv6 + Warden STUN. Terbaik jika router mendukung UPnP/IPv6 atau non-CGNAT.`,
                    },
                    {
                      id: 'playit-udp-hybrid' as BedrockRelayMode,
                      title: 'Bedrock CGNAT Booster',
                      badge: 'Anti-Door 4G/5G',
                      desc: `Java tetap 58ms tanpa website di AetherNet QUIC; khusus Bedrock UDP :${webrtcPort} melewati Playit Free UDP -> tembus semua jaringan 4G/5G!`,
                    },
                    {
                      id: 'custom-udp' as BedrockRelayMode,
                      title: 'Custom UDP Forward / VPS',
                      badge: 'Manual IP:Port',
                      desc: `Masukkan IP:Port publik dari Port Forward router manual, FRP, atau VPS yang meneruskan UDP ke :${webrtcPort}.`,
                    },
                  ].map((opt) => (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => setBedrockRelayMode(opt.id)}
                      className={`text-left p-2.5 rounded-lg border transition-colors cursor-pointer ${
                        bedrockRelayMode === opt.id
                          ? 'bg-[#161920] border-emerald-500/40'
                          : 'bg-[#0E1014] border-white/[0.06] hover:border-white/[0.14]'
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[11.5px] font-semibold text-[#F3F4F6]">
                          {opt.title}
                        </span>
                        <span className="px-1.5 py-0.5 rounded text-[9px] font-mono bg-white/[0.05] text-[#9CA3AF]">
                          {opt.badge}
                        </span>
                      </div>
                      <p className="text-[10.5px] text-[#9CA3AF] mt-1 leading-relaxed">
                        {opt.desc}
                      </p>
                    </button>
                  ))}
                </div>

                {bedrockRelayMode === 'playit-udp-hybrid' && (
                  <div className="rounded-lg border border-white/[0.07] bg-[#0E1014] p-3 space-y-2.5">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="text-[11px] text-[#D1D5DB]">
                        <strong>Cara 1x Setup Gratis (30 detik):</strong> Klik{' '}
                        <span className="text-emerald-400">Save Network Settings</span>, lalu buka link Playit.gg di kanan &amp; buat <strong>1 tunnel Custom UDP</strong> ke Local Port{' '}
                        <code className="font-mono text-emerald-400">{webrtcPort}</code>. AetherCore otomatis menyuntikkannya ke Geyser — pemain Bedrock tetap masuk via alamat{' '}
                        <code className="font-mono text-[#F3F4F6]">*.wdn.gg</code> Port{' '}
                        <code className="font-mono text-[#F3F4F6]">443</code>!
                      </div>
                      {tunnel?.claimUrl && (
                        <Button
                          variant="amber"
                          size="xs"
                          icon={<ExternalLink className="h-3 w-3" />}
                          onClick={() => void api.openExternalUrl(tunnel.claimUrl!)}
                        >
                          Buka Playit.gg (UDP :{webrtcPort})
                        </Button>
                      )}
                    </div>
                    <label className="block space-y-1">
                      <span className="text-[10.5px] text-[#9CA3AF]">
                        Endpoint UDP Publik Terdeteksi (otomatis terisi oleh agen, atau bisa tempel manual IP:Port)
                      </span>
                      <input
                        className="input-field w-full font-mono text-xs"
                        placeholder="Contoh: 147.185.221.25:51234 atau example.gl.at.ply.gg:51234"
                        value={bedrockRelayEndpoint}
                        onChange={(e) => setBedrockRelayEndpoint(e.target.value)}
                      />
                    </label>
                  </div>
                )}

                {bedrockRelayMode === 'custom-udp' && (
                  <div className="rounded-lg border border-white/[0.07] bg-[#0E1014] p-3 space-y-1.5">
                    <label className="block space-y-1">
                      <span className="text-[11px] text-[#9CA3AF]">
                        Public UDP Endpoint (`IP:Port` yang meneruskan UDP ke port lokal {webrtcPort})
                      </span>
                      <input
                        className="input-field w-full font-mono text-xs"
                        placeholder={`Contoh: 203.0.113.10:${webrtcPort} atau vps.domainanda.com:${webrtcPort}`}
                        value={bedrockRelayEndpoint}
                        onChange={(e) => setBedrockRelayEndpoint(e.target.value)}
                      />
                    </label>
                  </div>
                )}
              </div>
            )}
          </div>
        )}

        {mode === 'playit-tunnel' && (
          <div className="panel-elevated p-4 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-medium text-[#E5E7EB]">
                Playit.gg Agent Status: <span className="text-[#9CA3AF]">{tunnel?.message ?? 'Idle'}</span>
              </span>
              {tunnel?.claimUrl && (
                <Button
                  variant="amber"
                  size="xs"
                  icon={<ExternalLink className="h-3 w-3" />}
                  onClick={() => void api.openExternalUrl(tunnel.claimUrl!)}
                >
                  Claim Agent in Browser
                </Button>
              )}
            </div>
            <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Saved Java/Rust Address</span>
                <input
                  className="input-field w-full font-mono text-xs"
                  placeholder="example.gl.joinmc.link"
                  value={playitJava}
                  onChange={(e) => setPlayitJava(e.target.value)}
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Saved Bedrock Host</span>
                <input
                  className="input-field w-full font-mono text-xs"
                  placeholder="example.gl.at.ply.gg"
                  value={playitBedrockHost}
                  onChange={(e) => setPlayitBedrockHost(e.target.value)}
                />
              </label>
              <label className="space-y-1">
                <span className="text-[11px] text-[#9CA3AF]">Saved Bedrock UDP Port</span>
                <input
                  className="input-field w-full font-mono text-xs tabular-nums"
                  value={playitBedrockPort}
                  onChange={(e) => setPlayitBedrockPort(e.target.value)}
                />
              </label>
            </div>
          </div>
        )}

        {mode === 'custom-relay' && (
          <div className="panel-elevated p-4 grid grid-cols-1 md:grid-cols-3 gap-3">
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">Relay Domain / Public IP</span>
              <input
                className="input-field w-full font-mono text-xs"
                placeholder="play.yourdomain.com"
                value={relayHost}
                onChange={(e) => setRelayHost(e.target.value)}
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">External Java TCP Port</span>
              <input
                className="input-field w-full font-mono text-xs tabular-nums"
                value={relayJavaPort}
                onChange={(e) => setRelayJavaPort(e.target.value)}
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">External Bedrock UDP Port</span>
              <input
                className="input-field w-full font-mono text-xs tabular-nums"
                value={relayBedrockPort}
                onChange={(e) => setRelayBedrockPort(e.target.value)}
              />
            </label>
          </div>
        )}

        <div className="flex items-center justify-between pt-1">
          {portReport ? (
            <div className="flex flex-wrap items-center gap-3 text-xs font-mono tabular-nums">
              <span className={portReport.javaTcpAvailable ? 'text-emerald-400' : 'text-amber-400'}>
                TCP :{portReport.javaPort} {portReport.javaTcpAvailable ? 'Free' : 'In Use'}
              </span>
              <span className={portReport.bedrockUdpAvailable ? 'text-emerald-400' : 'text-amber-400'}>
                UDP :{portReport.bedrockPort} {portReport.bedrockUdpAvailable ? 'Free' : 'In Use'}
              </span>
              {portReport.endpointLatencyMs !== null && (
                <span className="text-emerald-400">
                  Endpoint RTT: {portReport.endpointLatencyMs} ms
                </span>
              )}
            </div>
          ) : (
            <span className="text-xs text-[#6B7280]">
              Save network changes to synchronize Connection Share Card &amp; Geyser config.
            </span>
          )}
          <Button
            variant="primary"
            size="xs"
            disabled={savingNet}
            onClick={() => void handleSaveNetwork()}
          >
            {savingNet ? 'Menyimpan...' : 'Save Network Settings'}
          </Button>
        </div>
      </section>

      {/* Live Player Manager */}
      <section className="panel p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
              <Users className="h-4 w-4 text-zinc-300" />
              Live Player Manager ({players.length} Online)
            </h2>
            <p className="text-xs text-[#9CA3AF] mt-0.5">
              Automatic Bedrock detection via Floodgate prefix (
              <code className="font-mono text-[#E5E7EB]">
                {server.instance.crossplay.floodgatePrefix}
              </code>
              ).
            </p>
          </div>

          <div className="flex items-center gap-2">
            <input
              value={tpCoords}
              onChange={(e) => setTpCoords(e.target.value)}
              className="input-field py-1 text-xs font-mono w-28"
              title="Default Teleport Target (x y z)"
              placeholder="0 100 0"
            />
            <input
              value={manualPlayer}
              onChange={(e) => setManualPlayer(e.target.value)}
              className="input-field py-1 text-xs w-40"
              placeholder="Username (whitelist/op)"
            />
            <Button
              variant="secondary"
              size="xs"
              disabled={!manualPlayer.trim() || server.status !== 'online'}
              icon={<UserCheck className="h-3.5 w-3.5" />}
              onClick={() => void runPlayerAction('whitelist-add', manualPlayer)}
            >
              Whitelist
            </Button>
            <Button
              variant="secondary"
              size="xs"
              disabled={!manualPlayer.trim() || server.status !== 'online'}
              icon={<Shield className="h-3.5 w-3.5" />}
              onClick={() => void runPlayerAction('op', manualPlayer)}
            >
              OP
            </Button>
          </div>
        </div>

        {players.length === 0 ? (
          <div className="py-10 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
            {server.status === 'online'
              ? 'No players currently connected. Players appear here in real time as they join.'
              : 'Server is offline.'}
          </div>
        ) : (
          <div className="divide-y divide-white/[0.06] border border-white/[0.07] rounded-lg overflow-hidden">
            {players.map((p) => (
              <div
                key={p.username}
                className="px-3.5 py-2.5 bg-[#0F1116] flex flex-wrap items-center justify-between gap-3"
              >
                <div className="flex items-center gap-2.5">
                  <span className="text-xs font-mono font-medium text-[#F3F4F6]">
                    {p.username}
                  </span>
                  {p.platform === 'bedrock' ? (
                    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10.5px] bg-emerald-500/12 text-emerald-400 border border-emerald-500/20">
                      <Smartphone className="h-3 w-3" />
                      Bedrock
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10.5px] bg-[#1B1E25] text-[#D1D5DB] border border-white/[0.08]">
                      <Laptop className="h-3 w-3" />
                      Java / Custom
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1.5">
                  <Button
                    variant="ghost"
                    size="xs"
                    icon={<Shield className="h-3 w-3" />}
                    onClick={() => void runPlayerAction('op', p.username)}
                  >
                    OP
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => void runPlayerAction('deop', p.username)}
                  >
                    De-OP
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    icon={<MapPin className="h-3 w-3" />}
                    onClick={() => void runPlayerAction('tp', p.username, tpCoords)}
                  >
                    TP
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    icon={<UserMinus className="h-3 w-3" />}
                    onClick={() => void runPlayerAction('kick', p.username)}
                  >
                    Kick
                  </Button>
                  <Button
                    variant="danger"
                    size="xs"
                    icon={<Ban className="h-3 w-3" />}
                    onClick={() => void runPlayerAction('ban', p.username)}
                  >
                    Ban
                  </Button>
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Role & Permission System (Owner, Admin, Moderator, Survival & Custom) */}
      <RolesPermissionsPanel server={server} onlinePlayers={players} />
    </div>
  );
}
