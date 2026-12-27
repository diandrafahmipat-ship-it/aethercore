import { useState } from 'react';
import { motion } from 'framer-motion';
import {
  AlertCircle,
  CloudUpload,
  FolderOpen,
  Globe,
  HardDrive,
  Layers,
  Loader2,
  Play,
  RotateCw,
  Settings,
  Skull,
  Square,
  Terminal,
  Wifi,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import { soundEngine } from '../../services/soundEngine';
import type { ServerSummary } from '../../services/types';
import { useStudioStore, type WorkspaceTab } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { StatusDot } from '../../components/StatusDot';

interface ServerHeaderProps {
  server: ServerSummary;
}

const TABS: Array<{ id: WorkspaceTab; label: string; icon: typeof Terminal }> = [
  { id: 'overview', label: 'Overview & Console', icon: Terminal },
  { id: 'network', label: 'Network, Players & Roles', icon: Wifi },
  { id: 'mods', label: 'Mods & Plugins', icon: Layers },
  { id: 'files', label: 'Files', icon: FolderOpen },
  { id: 'worlds', label: 'Worlds', icon: Globe },
  { id: 'backups', label: 'Backups & Drive', icon: CloudUpload },
  { id: 'config', label: 'Config & Engine', icon: Settings },
];

export function ServerHeader({ server }: ServerHeaderProps) {
  const activeTab = useStudioStore((s) => s.activeTab);
  const setActiveTab = useStudioStore((s) => s.setActiveTab);
  const tunnel = useStudioStore((s) => s.tunnelStatus[server.instance.id]);
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const clearDownloadProgress = useStudioStore((s) => s.clearDownloadProgress);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [busyAction, setBusyAction] = useState<string | null>(null);

  const isRunning =
    server.status === 'online' ||
    server.status === 'starting' ||
    server.status === 'restarting';
  const isTransitioning =
    server.status === 'starting' ||
    server.status === 'stopping' ||
    server.status === 'restarting';

  const runAction = async (kind: 'start' | 'stop' | 'restart' | 'kill') => {
    setBusyAction(kind);
    if (kind === 'start' || kind === 'restart') {
      soundEngine.playStart();
    }
    try {
      const id = server.instance.id;
      if (kind === 'start') await api.startServer(id);
      if (kind === 'stop') await api.stopServer(id);
      if (kind === 'restart') await api.restartServer(id);
      if (kind === 'kill') await api.killServer(id);
      await refreshServers();
    } catch (err) {
      clearDownloadProgress();
      pushToast('error', `Failed to ${kind} server`, formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <header className="shrink-0 bg-[#0F1116]/90 backdrop-blur-xs border-b border-white/[0.07]">
      {/* Primary Action Bar */}
      <div className="px-6 py-3.5 flex items-center justify-between gap-4">
        <div className="min-w-0 flex items-center gap-3">
          <div className="min-w-0">
            <div className="flex items-center gap-2.5">
              <h1 className="text-base font-semibold tracking-tight text-[#F3F4F6] truncate">
                {server.instance.name}
              </h1>
              <span className="px-2 py-0.5 rounded-md bg-[#1B1E25] border border-white/[0.08] text-[11px] font-mono text-[#D1D5DB] uppercase">
                {server.instance.engine} {server.instance.minecraftVersion}
              </span>
              {server.instance.crossplay.enabled && (
                <span className="px-2 py-0.5 rounded-md bg-emerald-500/10 border border-emerald-500/20 text-[11px] font-medium text-emerald-400">
                  Cross-Play
                </span>
              )}
            </div>
            <div className="mt-1 flex items-center gap-3 text-xs text-[#9CA3AF]">
              <StatusDot status={server.status} showLabel />
              <span className="text-white/15">•</span>
              <span className="font-mono tabular-nums">
                :{server.instance.network.javaPort}
                {server.instance.crossplay.enabled &&
                  ` / UDP :${server.instance.crossplay.bedrockPort}`}
              </span>
              <span className="text-white/15">•</span>
              <span className="inline-flex items-center gap-1">
                <HardDrive className="h-3 w-3 text-[#6B7280]" />
                {server.instance.activeWorld}
              </span>
              {tunnel?.active && (
                <>
                  <span className="text-white/15">•</span>
                  <span className="inline-flex items-center gap-1 text-emerald-400">
                    <Wifi className="h-3 w-3" />
                    Tunnel Live
                  </span>
                </>
              )}
            </div>
          </div>
        </div>

        <div className="flex items-center gap-2 shrink-0">
          {server.pendingChangesCount > 0 && (
            <Button
              variant="amber"
              size="sm"
              disabled={busyAction !== null}
              icon={<AlertCircle className="h-3.5 w-3.5" />}
              onClick={() => void runAction('restart')}
              title="Apply staged mods/plugins atomically via Safe Restart"
            >
              {server.pendingChangesCount} Pending — Apply on Safe Restart
            </Button>
          )}

          {!isRunning ? (
            <Button
              variant="emerald"
              size="sm"
              silent
              disabled={busyAction !== null || isTransitioning}
              icon={
                busyAction === 'start' ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Play className="h-3.5 w-3.5 fill-current" />
                )
              }
              onClick={() => void runAction('start')}
            >
              {busyAction === 'start' ? 'Preparing...' : 'Start'}
            </Button>
          ) : (
            <>
              <Button
                variant="secondary"
                size="sm"
                silent
                disabled={busyAction !== null}
                icon={<RotateCw className="h-3.5 w-3.5" />}
                onClick={() => void runAction('restart')}
              >
                Restart
              </Button>
              <Button
                variant="danger"
                size="sm"
                disabled={busyAction !== null}
                icon={<Square className="h-3.5 w-3.5 fill-current" />}
                onClick={() => void runAction('stop')}
              >
                Stop
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={busyAction !== null}
                icon={<Skull className="h-3.5 w-3.5" />}
                onClick={() => void runAction('kill')}
                title="Force Kill JVM Process"
              />
            </>
          )}
        </div>
      </div>

      {/* Workspace Tabs with Smooth Sliding Indicator */}
      <nav className="px-6 flex items-center gap-1 overflow-x-auto">
        {TABS.map((tab) => {
          const Icon = tab.icon;
          const active = activeTab === tab.id;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => setActiveTab(tab.id)}
              className={`relative px-3 py-2 text-xs font-medium inline-flex items-center gap-1.5 transition-colors cursor-pointer shrink-0 ${
                active ? 'text-[#F3F4F6]' : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
              }`}
            >
              <Icon className="h-3.5 w-3.5" />
              {tab.label}
              {tab.id === 'mods' && server.pendingChangesCount > 0 && (
                <span className="ml-0.5 px-1.5 py-0.2 rounded-full text-[10px] font-mono tabular-nums bg-amber-500/15 text-amber-400">
                  {server.pendingChangesCount}
                </span>
              )}
              {active && (
                <motion.span
                  layoutId="active-workspace-tab"
                  transition={{ type: 'spring', stiffness: 460, damping: 34 }}
                  className="absolute left-2 right-2 bottom-0 h-[2px] rounded-full bg-emerald-400"
                />
              )}
            </button>
          );
        })}
      </nav>
    </header>
  );
}
