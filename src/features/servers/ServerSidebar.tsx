import { useState } from 'react';
import {
  Coffee,
  Copy,
  Flame,
  HelpCircle,
  Moon,
  Plus,
  Trash2,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { StatusDot } from '../../components/StatusDot';

export function ServerSidebar() {
  const servers = useStudioStore((s) => s.servers);
  const selectedId = useStudioStore((s) => s.selectedServerId);
  const setSelected = useStudioStore((s) => s.setSelectedServerId);
  const setWizardOpen = useStudioStore((s) => s.setWizardOpen);
  const setTourOpen = useStudioStore((s) => s.setTourOpen);
  const host = useStudioStore((s) => s.hostTelemetry);
  const javaRuntimes = useStudioStore((s) => s.javaRuntimes);
  const activeDownload = useStudioStore((s) => s.activeDownload);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [busyId, setBusyId] = useState<string | null>(null);

  const bestJava = javaRuntimes[0];

  const handleDuplicate = async (serverId: string, name: string) => {
    setBusyId(serverId);
    try {
      const cloned = await api.duplicateServer(serverId, `${name} Copy`);
      await refreshServers();
      setSelected(cloned.id);
      pushToast('success', 'Server duplicated', `Created "${cloned.name}" on port ${cloned.network.javaPort}.`);
    } catch (err) {
      pushToast('error', 'Duplicate failed', formatIpcError(err));
    } finally {
      setBusyId(null);
    }
  };

  const handleDelete = async (serverId: string, name: string) => {
    if (!window.confirm(`Delete server "${name}" and remove its directory from disk?`)) {
      return;
    }
    setBusyId(serverId);
    try {
      await api.deleteServer(serverId, true);
      await refreshServers();
      pushToast('info', 'Server removed', `"${name}" deleted cleanly.`);
    } catch (err) {
      pushToast('error', 'Delete failed', formatIpcError(err));
    } finally {
      setBusyId(null);
    }
  };

  return (
    <aside className="w-[252px] shrink-0 h-full bg-[#0F1116] border-r border-white/[0.07] flex flex-col">
      {/* Brand header */}
      <div className="h-14 px-4 flex items-center justify-between border-b border-white/[0.07]">
        <div className="flex items-center gap-2.5">
          <div className="h-6 w-6 rounded-md bg-[#1B1E25] border border-white/10 flex items-center justify-center">
            <div className="h-2.5 w-2.5 rounded-[2px] bg-emerald-500 rotate-45" />
          </div>
          <div>
            <div className="text-[13.5px] font-semibold tracking-tight text-[#F3F4F6] leading-none">
              AetherCore
            </div>
            <div className="text-[10px] text-[#6B7280] font-mono mt-0.5">
              STUDIO v1.0.2
            </div>
          </div>
        </div>
        <div data-tour="sidebar-new">
          <Button
            variant="primary"
            size="xs"
            icon={<Plus className="h-3.5 w-3.5" />}
            onClick={() => setWizardOpen(true)}
            title="Create New Server"
          >
            New
          </Button>
        </div>
      </div>

      {/* Server list */}
      <div className="flex-1 overflow-y-auto px-2.5 py-3 space-y-1">
        <div className="px-2 pb-1.5 text-[10.5px] font-medium uppercase tracking-wider text-[#6B7280]">
          Servers ({servers.length})
        </div>

        {servers.length === 0 ? (
          <div className="px-2.5 py-6 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
            No servers yet. Click <span className="text-[#E5E7EB]">+ New</span> to launch one.
          </div>
        ) : (
          servers.map((item) => {
            const active = item.instance.id === selectedId;
            return (
              <div
                key={item.instance.id}
                onClick={() => setSelected(item.instance.id)}
                role="button"
                tabIndex={0}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') setSelected(item.instance.id);
                }}
                className={`group relative rounded-lg px-2.5 py-2 transition-colors cursor-pointer ${
                  active
                    ? 'bg-[#1B1E25] border border-white/[0.09]'
                    : 'hover:bg-white/[0.03] border border-transparent'
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <div className="flex items-center gap-2 min-w-0">
                    <StatusDot status={item.status} />
                    <span className="text-[13px] font-medium text-[#F3F4F6] truncate">
                      {item.instance.name}
                    </span>
                  </div>
                  {item.pendingChangesCount > 0 && (
                    <span
                      className="h-4 min-w-4 px-1 rounded text-[10px] font-mono tabular-nums bg-amber-500/15 text-amber-400 border border-amber-500/25 flex items-center justify-center"
                      title={`${item.pendingChangesCount} staged change(s)`}
                    >
                      {item.pendingChangesCount}
                    </span>
                  )}
                </div>

                <div className="mt-1 flex items-center justify-between text-[11px] text-[#9CA3AF] pl-4">
                  <span className="font-mono truncate">
                    {item.instance.engine} {item.instance.minecraftVersion}
                  </span>
                  <span className="font-mono tabular-nums text-[#6B7280]">
                    {item.onlinePlayers}/{item.instance.maxPlayers}
                  </span>
                </div>

                {item.status === 'offline' && (
                  <div className="hidden group-hover:flex items-center gap-1 absolute right-2 bottom-1.5 bg-[#1B1E25] pl-1">
                    <button
                      type="button"
                      disabled={busyId === item.instance.id}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleDuplicate(item.instance.id, item.instance.name);
                      }}
                      className="p-1 rounded text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.07]"
                      title="Duplicate server"
                    >
                      <Copy className="h-3 w-3" />
                    </button>
                    <button
                      type="button"
                      disabled={busyId === item.instance.id}
                      onClick={(e) => {
                        e.stopPropagation();
                        void handleDelete(item.instance.id, item.instance.name);
                      }}
                      className="p-1 rounded text-zinc-400 hover:text-rose-400 hover:bg-rose-500/10"
                      title="Delete server"
                    >
                      <Trash2 className="h-3 w-3" />
                    </button>
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Active download progress */}
      {activeDownload && !activeDownload.done && (
        <div className="mx-2.5 mb-2 p-2.5 rounded-lg bg-[#14161B] border border-white/[0.08] space-y-1.5">
          <div className="flex items-center justify-between text-[11px]">
            <span className="text-[#E5E7EB] truncate pr-2">{activeDownload.label}</span>
            <span className="font-mono tabular-nums text-[#9CA3AF]">
              {activeDownload.progressPct.toFixed(0)}%
            </span>
          </div>
          <div className="h-1 rounded-full bg-white/[0.07] overflow-hidden">
            <div
              className="h-full bg-emerald-500 transition-all duration-200"
              style={{ width: `${Math.min(100, activeDownload.progressPct)}%` }}
            />
          </div>
        </div>
      )}

      {/* Host Telemetry & Runtime Footer */}
      <div
        data-tour="sidebar-telemetry"
        className="p-3 border-t border-white/[0.07] bg-[#0C0D10]/70 space-y-2"
      >
        <div className="flex items-center justify-between text-[11px]">
          <span className="text-[#9CA3AF] flex items-center gap-1.5">
            <Coffee className="h-3.5 w-3.5 text-[#6B7280]" />
            {bestJava ? `Java ${bestJava.majorVersion}` : 'Java Auto'}
          </span>
          <div className="flex items-center gap-2">
            {host?.antiSleepActive && (
              <span className="inline-flex items-center gap-1 text-[10.5px] text-emerald-400">
                <Moon className="h-3 w-3" />
                Awake
              </span>
            )}
            <button
              type="button"
              onClick={() => setTourOpen(true)}
              className="inline-flex items-center gap-1 text-[10.5px] text-[#9CA3AF] hover:text-[#F3F4F6] transition-colors cursor-pointer"
              title="Buka ulang panduan lengkap AetherCore"
            >
              <HelpCircle className="h-3 w-3" />
              Tour
            </button>
          </div>
        </div>

        {host && (
          <div className="grid grid-cols-3 gap-1.5 text-[11px] font-mono tabular-nums">
            <div className="bg-[#14161B] border border-white/[0.06] rounded px-2 py-1">
              <div className="text-[9.5px] text-[#6B7280] font-sans">CPU</div>
              <div className="text-[#E5E7EB]">{host.cpuUsagePct.toFixed(0)}%</div>
            </div>
            <div className="bg-[#14161B] border border-white/[0.06] rounded px-2 py-1">
              <div className="text-[9.5px] text-[#6B7280] font-sans">RAM</div>
              <div className="text-[#E5E7EB]">
                {(host.ramUsedMb / 1024).toFixed(1)}G
              </div>
            </div>
            <div
              className={`border rounded px-2 py-1 ${
                host.thermalWarning
                  ? 'bg-amber-500/10 border-amber-500/30 text-amber-300'
                  : 'bg-[#14161B] border-white/[0.06] text-[#E5E7EB]'
              }`}
            >
              <div className="text-[9.5px] text-[#6B7280] font-sans flex items-center gap-0.5">
                {host.thermalWarning && <Flame className="h-2.5 w-2.5 text-amber-400" />}
                TEMP
              </div>
              <div>
                {host.cpuTempCelsius !== null ? `${host.cpuTempCelsius.toFixed(0)}°C` : '—'}
              </div>
            </div>
          </div>
        )}
      </div>
    </aside>
  );
}
