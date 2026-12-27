import { useCallback, useEffect, useState } from 'react';
import {
  AlertCircle,
  Compass,
  Download,
  Loader2,
  Map,
  Package,
  Power,
  RotateCw,
  Search,
  Sparkles,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import type {
  AddonSource,
  InstalledAddon,
  RemoteAddon,
  ServerSummary,
  StagedOperation,
} from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { formatBytes, formatNumber } from '../../components/format';

interface ModsPluginsTabProps {
  server: ServerSummary;
}

export function ModsPluginsTab({ server }: ModsPluginsTabProps) {
  const sid = server.instance.id;
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [installed, setInstalled] = useState<InstalledAddon[]>([]);
  const [staged, setStaged] = useState<StagedOperation[]>([]);
  const [source, setSource] = useState<AddonSource>('modrinth');
  const [query, setQuery] = useState('');
  const [remoteResults, setRemoteResults] = useState<RemoteAddon[]>([]);
  const [searching, setSearching] = useState(false);
  const [busyKey, setBusyKey] = useState<string | null>(null);

  const loadLocalState = useCallback(async () => {
    try {
      const [inst, stg] = await Promise.all([
        api.listInstalledAddons(sid),
        api.listStagedOperations(sid),
      ]);
      setInstalled(inst);
      setStaged(stg);
    } catch (err) {
      pushToast('error', 'Failed loading addons', formatIpcError(err));
    }
  }, [sid, pushToast]);

  useEffect(() => {
    void loadLocalState();
  }, [loadLocalState]);

  const handleSearch = async () => {
    setSearching(true);
    try {
      const hits = await api.searchRemoteAddons(sid, query.trim(), source);
      setRemoteResults(hits);
    } catch (err) {
      pushToast('error', 'Addon search failed', formatIpcError(err));
    } finally {
      setSearching(false);
    }
  };

  const handleInstallRemote = async (addon: RemoteAddon) => {
    setBusyKey(addon.projectId);
    try {
      const res = await api.installRemoteAddon(
        sid,
        addon.source,
        addon.projectId,
        addon.title,
      );
      pushToast(res.staged ? 'warning' : 'success', addon.title, res.message);
      await loadLocalState();
      await refreshServers();
    } catch (err) {
      pushToast('error', `Failed installing ${addon.title}`, formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleUploadLocal = async () => {
    try {
      const paths = await api.pickJarFiles();
      for (const p of paths) {
        const res = await api.uploadLocalAddon(sid, p);
        pushToast(res.staged ? 'warning' : 'success', 'Local JAR Uploaded', res.message);
      }
      if (paths.length > 0) {
        await loadLocalState();
        await refreshServers();
      }
    } catch (err) {
      pushToast('error', 'JAR upload failed', formatIpcError(err));
    }
  };

  const handleToggle = async (filename: string) => {
    setBusyKey(filename);
    try {
      const res = await api.toggleAddon(sid, filename);
      pushToast(res.staged ? 'warning' : 'info', 'Addon updated', res.message);
      await loadLocalState();
      await refreshServers();
    } catch (err) {
      pushToast('error', 'Toggle failed', formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleRemove = async (filename: string) => {
    setBusyKey(filename);
    try {
      const res = await api.removeAddon(sid, filename);
      pushToast(res.staged ? 'warning' : 'info', 'Addon removed', res.message);
      await loadLocalState();
      await refreshServers();
    } catch (err) {
      pushToast('error', 'Remove failed', formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleInstallCurated = async (tool: string, label: string) => {
    setBusyKey(tool);
    try {
      const res = await api.installCuratedTool(sid, tool);
      pushToast(res.staged ? 'warning' : 'success', label, res.message);
      await loadLocalState();
      await refreshServers();
    } catch (err) {
      pushToast('error', `Failed installing ${label}`, formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleDiscardStaged = async (opId: string) => {
    try {
      await api.discardStagedOperation(sid, opId);
      await loadLocalState();
      await refreshServers();
    } catch (err) {
      pushToast('error', 'Discard failed', formatIpcError(err));
    }
  };

  const handleSafeRestart = async () => {
    setBusyKey('restart');
    try {
      await api.restartServer(sid);
      await loadLocalState();
      await refreshServers();
      pushToast('success', 'Safe Restart Complete', 'All staged changes applied atomically.');
    } catch (err) {
      pushToast('error', 'Restart failed', formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  return (
    <div className="space-y-5 overflow-y-auto pr-1 pb-6">
      {/* Pending Hot-Staging Banner */}
      {staged.length > 0 && (
        <section className="rounded-xl bg-amber-500/[0.08] border border-amber-500/25 p-4 space-y-3">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 text-amber-300">
              <AlertCircle className="h-4 w-4 shrink-0" />
              <span className="text-xs font-semibold">
                Pending Changes ({staged.length}) — Safely Staged While Server Runs
              </span>
            </div>
            <Button
              variant="amber"
              size="xs"
              disabled={busyKey === 'restart'}
              icon={<RotateCw className="h-3.5 w-3.5" />}
              onClick={() => void handleSafeRestart()}
            >
              Apply on Safe Restart
            </Button>
          </div>
          <div className="space-y-1.5">
            {staged.map((op) => (
              <div
                key={op.id}
                className="flex items-center justify-between text-xs bg-black/25 px-3 py-1.5 rounded-md"
              >
                <span className="text-[#E5E7EB]">
                  <span className="uppercase font-mono text-[10px] text-amber-400 mr-2">
                    {op.action}
                  </span>
                  {op.summary}
                </span>
                <button
                  type="button"
                  onClick={() => void handleDiscardStaged(op.id)}
                  className="text-zinc-400 hover:text-white p-0.5 cursor-pointer"
                  title="Discard staged operation"
                >
                  <X className="h-3.5 w-3.5" />
                </button>
              </div>
            ))}
          </div>
        </section>
      )}

      {/* Curated Performance & Live Map Suite */}
      <section className="panel p-4 space-y-3">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
              <Sparkles className="h-3.5 w-3.5 text-emerald-400" />
              1-Click World Performance &amp; Live Map Addons
            </h2>
            <p className="text-[11px] text-[#9CA3AF] mt-0.5">
              Works safely even while the server is online via Smart Hot-Staging.
            </p>
          </div>
          <Button
            variant="secondary"
            size="xs"
            icon={<Upload className="h-3.5 w-3.5" />}
            onClick={() => void handleUploadLocal()}
          >
            Upload Local .jar
          </Button>
        </div>
        <div className="grid grid-cols-2 lg:grid-cols-4 gap-2.5">
          {[
            { id: 'chunky', name: 'Chunky', desc: 'Fast chunk pre-generator', icon: Compass },
            {
              id: 'distant-horizons',
              name: 'Distant Horizons',
              desc: 'Server-side ultra-far LOD support',
              icon: Sparkles,
            },
            { id: 'bluemap', name: 'BlueMap', desc: 'Interactive 3D web map', icon: Map },
            { id: 'squaremap', name: 'Squaremap', desc: 'Lightweight 2D web map', icon: Map },
          ].map((tool) => {
            const Icon = tool.icon;
            return (
              <div
                key={tool.id}
                className="panel-elevated p-3 flex flex-col justify-between gap-2.5"
              >
                <div className="space-y-1">
                  <div className="flex items-center gap-1.5 text-xs font-semibold text-[#F3F4F6]">
                    <Icon className="h-3.5 w-3.5 text-emerald-400" />
                    {tool.name}
                  </div>
                  <p className="text-[11px] text-[#9CA3AF]">{tool.desc}</p>
                </div>
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={busyKey === tool.id}
                  onClick={() => void handleInstallCurated(tool.id, tool.name)}
                >
                  {busyKey === tool.id ? 'Installing...' : '1-Click Install'}
                </Button>
              </div>
            );
          })}
        </div>
      </section>

      {/* Live Modrinth & Hangar Search Browser */}
      <section className="panel p-4 space-y-3.5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-sm font-semibold text-[#F3F4F6]">
              Browse Mods &amp; Plugins ({server.instance.engine} {server.instance.minecraftVersion})
            </h2>
            <p className="text-xs text-[#9CA3AF]">
              Automatically filtered by engine loader and version with dependency resolution.
            </p>
          </div>
          <div className="flex items-center gap-1 bg-[#0E1014] p-0.5 rounded-lg border border-white/[0.07]">
            {(['modrinth', 'hangar'] as AddonSource[]).map((src) => (
              <button
                key={src}
                type="button"
                onClick={() => setSource(src)}
                className={`px-2.5 py-1 rounded-md text-xs font-medium capitalize cursor-pointer ${
                  source === src
                    ? 'bg-[#1B1E25] text-[#F3F4F6]'
                    : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
                }`}
              >
                {src === 'hangar' ? 'Hangar (PaperMC)' : 'Modrinth'}
              </button>
            ))}
          </div>
        </div>

        <div className="flex items-center gap-2">
          <div className="relative flex-1">
            <Search className="h-3.5 w-3.5 text-[#6B7280] absolute left-3 top-2.5" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void handleSearch();
              }}
              placeholder="Search plugins or mods (e.g., EssentialsX, LuckPerms, Lithium, Spark, WorldEdit)..."
              className="input-field w-full pl-8"
            />
          </div>
          <Button
            variant="primary"
            size="md"
            disabled={searching}
            icon={searching ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : undefined}
            onClick={() => void handleSearch()}
          >
            Search
          </Button>
        </div>

        {remoteResults.length > 0 && (
          <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5 max-h-80 overflow-y-auto pr-1">
            {remoteResults.map((hit) => (
              <div
                key={`${hit.source}-${hit.projectId}`}
                className="panel-elevated p-3 flex items-start justify-between gap-3"
              >
                <div className="min-w-0 space-y-1">
                  <div className="flex items-center gap-2">
                    <span className="text-xs font-semibold text-[#F3F4F6] truncate">
                      {hit.title}
                    </span>
                    <span className="text-[10px] font-mono text-[#9CA3AF] tabular-nums">
                      {formatNumber(hit.downloads)} dl
                    </span>
                  </div>
                  <p className="text-[11px] text-[#9CA3AF] line-clamp-2">
                    {hit.description}
                  </p>
                  <div className="text-[10.5px] text-[#6B7280]">by {hit.author}</div>
                </div>
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={busyKey === hit.projectId}
                  icon={
                    busyKey === hit.projectId ? (
                      <Loader2 className="h-3 w-3 animate-spin" />
                    ) : (
                      <Download className="h-3 w-3" />
                    )
                  }
                  onClick={() => void handleInstallRemote(hit)}
                >
                  Install
                </Button>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Installed Addons List */}
      <section className="panel p-4 space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
            <Package className="h-4 w-4 text-zinc-400" />
            Installed ({installed.length})
          </h2>
        </div>

        {installed.length === 0 ? (
          <div className="py-8 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
            No plugins or mods installed in this server folder yet.
          </div>
        ) : (
          <div className="divide-y divide-white/[0.06] border border-white/[0.07] rounded-lg overflow-hidden">
            {installed.map((addon) => (
              <div
                key={addon.filename}
                className="px-3.5 py-2.5 bg-[#0F1116] flex items-center justify-between gap-3"
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span
                      className={`text-xs font-medium truncate ${
                        addon.enabled ? 'text-[#F3F4F6]' : 'text-[#6B7280] line-through'
                      }`}
                    >
                      {addon.displayName}
                    </span>
                    {addon.isCoreCrossplay && (
                      <span className="px-1.5 py-0.5 rounded text-[10px] bg-emerald-500/12 text-emerald-400 border border-emerald-500/20">
                        Cross-Play Core
                      </span>
                    )}
                    {addon.pendingAction && (
                      <span className="px-1.5 py-0.5 rounded text-[10px] font-mono uppercase bg-amber-500/12 text-amber-300 border border-amber-500/25">
                        Staged: {addon.pendingAction}
                      </span>
                    )}
                  </div>
                  <div className="text-[11px] font-mono text-[#6B7280] tabular-nums">
                    {addon.filename} • {formatBytes(addon.sizeBytes)}
                  </div>
                </div>

                <div className="flex items-center gap-1.5 shrink-0">
                  <Button
                    variant={addon.enabled ? 'secondary' : 'emerald'}
                    size="xs"
                    disabled={busyKey === addon.filename}
                    icon={<Power className="h-3 w-3" />}
                    onClick={() => void handleToggle(addon.filename)}
                  >
                    {addon.enabled ? 'Disable' : 'Enable'}
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    disabled={busyKey === addon.filename}
                    icon={<Trash2 className="h-3.5 w-3.5 text-rose-400" />}
                    onClick={() => void handleRemove(addon.filename)}
                    title="Delete addon"
                  />
                </div>
              </div>
            ))}
          </div>
        )}
      </section>
    </div>
  );
}
