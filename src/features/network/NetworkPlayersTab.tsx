import { useState } from 'react';
import {
  Activity,
  Ban,
  ExternalLink,
  Laptop,
  MapPin,
  Network,
  Play,
  Shield,
  Smartphone,
  Square,
  UserCheck,
  UserMinus,
  Users,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import type { NetworkMode, PortCheckReport, ServerSummary } from '../../services/types';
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
  const [portReport, setPortReport] = useState<PortCheckReport | null>(null);
  const [checkingPorts, setCheckingPorts] = useState(false);
  const [tpCoords, setTpCoords] = useState('0 100 0');
  const [manualPlayer, setManualPlayer] = useState('');

  const players = metrics?.onlinePlayers ?? [];

  const handleSaveNetwork = async () => {
    try {
      const updated = {
        ...server.instance,
        network: {
          ...server.instance.network,
          mode,
          playitJavaAddress: playitJava.trim() || null,
          playitBedrockAddress: playitBedrockHost.trim() || null,
          playitBedrockPort: Number(playitBedrockPort) || null,
          customRelayHost: relayHost.trim() || null,
          customRelayJavaPort: Number(relayJavaPort) || null,
          customRelayBedrockPort: Number(relayBedrockPort) || null,
          upnpEnabled: mode === 'aether-direct' || mode === 'direct-upnp',
        },
      };
      await api.updateServerConfig(updated);
      await refreshServers();
      pushToast('success', 'Network mode saved', `Active mode: ${mode}`);
    } catch (err) {
      pushToast('error', 'Save failed', formatIpcError(err));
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
          <div className="flex items-center gap-2">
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
              desc: '100% otomatis: UPnP/NAT-PMP Direct + node QUIC tercepat (Singapore ~20ms) untuk Java/Rust & Direct WebRTC P2P untuk Bedrock.',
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
          <div className="panel-elevated p-4 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-xs font-medium text-[#E5E7EB]">
                Status Jaringan:{' '}
                <span className="text-emerald-400">{tunnel?.message ?? 'Siap aktif otomatis saat Start Server'}</span>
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
                <div className="text-[10px] uppercase text-[#6B7280]">Bedrock Transport</div>
                <div className="text-emerald-400 mt-0.5 truncate">
                  {tunnel?.bedrockTransport ?? 'Direct WebRTC P2P + RakNet'}
                </div>
              </div>
            </div>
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
              Save network changes to synchronize Connection Share Card.
            </span>
          )}
          <Button variant="primary" size="xs" onClick={() => void handleSaveNetwork()}>
            Save Network Settings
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
