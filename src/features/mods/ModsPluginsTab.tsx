import { useCallback, useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import {
  AlertCircle,
  Compass,
  Crown,
  Download,
  FileArchive,
  Filter,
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
import { api, formatIpcError, isTauriRuntime } from '../../services/api';
import type {
  AddonSource,
  InstalledAddon,
  RemoteAddon,
  RemoteAddonVersion,
  ServerSummary,
  StagedOperation,
} from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { formatBytes, formatNumber } from '../../components/format';

interface ModsPluginsTabProps {
  server: ServerSummary;
}

const MODRINTH_CATEGORIES = [
  { id: 'all', label: 'Semua' },
  { id: 'optimization', label: 'Optimasi' },
  { id: 'gameplay', label: 'Gameplay' },
  { id: 'management', label: 'Manajemen' },
  { id: 'utility', label: 'Utilitas' },
  { id: 'worldgen', label: 'Worldgen' },
  { id: 'economy', label: 'Ekonomi' },
  { id: 'adventure', label: 'Adventure' },
];

const HANGAR_CATEGORIES = [
  { id: 'all', label: 'Semua' },
  { id: 'admin_tools', label: 'Admin' },
  { id: 'gameplay', label: 'Gameplay' },
  { id: 'world_management', label: 'World' },
  { id: 'economy', label: 'Ekonomi' },
  { id: 'misc', label: 'Lainnya' },
];

function AddonArtwork({ iconUrl, title }: { iconUrl: string | null; title: string }) {
  const [failed, setFailed] = useState(false);

  if (!iconUrl || failed) {
    return (
      <div className="h-12 w-12 rounded-lg bg-[#14161B] border border-white/[0.08] flex items-center justify-center shrink-0">
        <Package className="h-5 w-5 text-emerald-400/75" />
      </div>
    );
  }

  return (
    <img
      src={iconUrl}
      alt={title}
      loading="lazy"
      onError={() => setFailed(true)}
      className="h-12 w-12 rounded-lg object-cover bg-[#14161B] border border-white/[0.08] shrink-0"
    />
  );
}

export function ModsPluginsTab({ server }: ModsPluginsTabProps) {
  const sid = server.instance.id;
  const mcVersion = server.instance.minecraftVersion;
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [installed, setInstalled] = useState<InstalledAddon[]>([]);
  const [staged, setStaged] = useState<StagedOperation[]>([]);

  // Storefront discovery state
  const [source, setSource] = useState<AddonSource>('modrinth');
  const [query, setQuery] = useState('');
  const [exactVersionOnly, setExactVersionOnly] = useState(false);
  const [category, setCategory] = useState('all');
  const [remoteResults, setRemoteResults] = useState<RemoteAddon[]>([]);
  const [offset, setOffset] = useState(0);
  const [hasMore, setHasMore] = useState(true);
  const [searching, setSearching] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [busyKey, setBusyKey] = useState<string | null>(null);

  // Version / Files picker modal state
  const [selectedAddon, setSelectedAddon] = useState<RemoteAddon | null>(null);
  const [addonVersions, setAddonVersions] = useState<RemoteAddonVersion[]>([]);
  const [loadingVersions, setLoadingVersions] = useState(false);
  const [versionExactOnly, setVersionExactOnly] = useState(false);

  const loadLocalState = useCallback(async () => {
    if (!isTauriRuntime()) return;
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

  const fetchCatalog = useCallback(
    async (
      nextOffset: number,
      append: boolean,
      overrideQuery?: string,
      overrideSource?: AddonSource,
      overrideExact?: boolean,
      overrideCategory?: string,
    ) => {
      if (!isTauriRuntime()) return;
      const activeSource = overrideSource ?? source;
      const activeQuery = overrideQuery ?? query;
      const activeExact = overrideExact ?? exactVersionOnly;
      const activeCategory = overrideCategory ?? category;

      if (append) {
        setLoadingMore(true);
      } else {
        setSearching(true);
      }
      try {
        const limit = 20;
        const hits = await api.searchRemoteAddons(sid, activeQuery.trim(), activeSource, {
          exactVersionOnly: activeExact,
          category: activeCategory === 'all' ? null : activeCategory,
          offset: nextOffset,
          limit,
        });
        setRemoteResults((prev) => {
          if (!append) return hits;
          const seen = new Set(prev.map((p) => `${p.source}-${p.projectId}`));
          const unique = hits.filter((h) => !seen.has(`${h.source}-${h.projectId}`));
          return [...prev, ...unique];
        });
        setOffset(nextOffset + hits.length);
        setHasMore(hits.length >= limit);
      } catch (err) {
        pushToast('error', 'Gagal memuat katalog mod/plugin', formatIpcError(err));
      } finally {
        setSearching(false);
        setLoadingMore(false);
      }
    },
    [sid, source, query, exactVersionOnly, category, pushToast],
  );

  // Auto-load popular/trending mods & plugins whenever source, version filter, or category changes!
  useEffect(() => {
    void fetchCatalog(0, false, query, source, exactVersionOnly, category);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [sid, source, exactVersionOnly, category]);

  const handleOpenVersions = async (addon: RemoteAddon, exactFlag = exactVersionOnly) => {
    setSelectedAddon(addon);
    setVersionExactOnly(exactFlag);
    setLoadingVersions(true);
    setAddonVersions([]);
    try {
      const list = await api.listRemoteAddonVersions(
        sid,
        addon.source,
        addon.projectId,
        addon.title,
        exactFlag,
      );
      setAddonVersions(list);
    } catch (err) {
      pushToast('error', `Gagal memuat daftar file ${addon.title}`, formatIpcError(err));
    } finally {
      setLoadingVersions(false);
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
      pushToast('error', `Gagal memasang ${addon.title}`, formatIpcError(err));
    } finally {
      setBusyKey(null);
    }
  };

  const handleInstallSpecificVersion = async (
    addon: RemoteAddon,
    ver: RemoteAddonVersion,
  ) => {
    setBusyKey(`ver-${ver.versionId}`);
    try {
      const res = await api.installRemoteAddonVersion({
        serverId: sid,
        source: addon.source,
        projectId: addon.projectId,
        versionId: ver.versionId,
        title: addon.title,
        downloadUrl: ver.downloadUrl,
        filename: ver.filename,
        sha256: ver.sha256,
      });
      pushToast(res.staged ? 'warning' : 'success', `${addon.title} ${ver.versionNumber}`, res.message);
      await loadLocalState();
      await refreshServers();
    } catch (err) {
      pushToast('error', `Gagal memasang ${ver.filename}`, formatIpcError(err));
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

  const activeCategories =
    source === 'modrinth'
      ? MODRINTH_CATEGORIES
      : source === 'hangar'
        ? HANGAR_CATEGORIES
        : [];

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

      {/* Curated 1-Click Essentials */}
      <section className="panel p-4 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 className="text-xs font-semibold uppercase tracking-wider text-[#D1D5DB] flex items-center gap-1.5">
              <Sparkles className="h-3.5 w-3.5 text-emerald-400" />
              Paket 1-Klik Populer (Performa, Role &amp; Live Map)
            </h2>
            <p className="text-[11px] text-[#9CA3AF] mt-0.5">
              Aman dipasang walaupun server sedang menyala (otomatis masuk Smart Hot-Staging).
            </p>
          </div>
          <Button
            variant="secondary"
            size="xs"
            icon={<Upload className="h-3.5 w-3.5" />}
            onClick={() => void handleUploadLocal()}
          >
            Upload .jar Lokal
          </Button>
        </div>
        <div className="grid grid-cols-2 lg:grid-cols-5 gap-2.5">
          {[
            { id: 'luckperms', name: 'LuckPerms', desc: 'Sistem Role Owner/Admin', icon: Crown },
            { id: 'chunky', name: 'Chunky', desc: 'Pre-generator map anti-lag', icon: Compass },
            {
              id: 'distant-horizons',
              name: 'Distant Horizons',
              desc: 'Render LOD jarak ultra jauh',
              icon: Sparkles,
            },
            { id: 'bluemap', name: 'BlueMap', desc: 'Peta web 3D interaktif', icon: Map },
            { id: 'squaremap', name: 'Squaremap', desc: 'Peta web 2D ringan', icon: Map },
          ].map((tool) => {
            const Icon = tool.icon;
            return (
              <div
                key={tool.id}
                className="panel-elevated p-3 flex flex-col justify-between gap-2.5 hover:border-white/15 transition-colors"
              >
                <div className="space-y-1">
                  <div className="flex items-center gap-1.5 text-xs font-semibold text-[#F3F4F6]">
                    <Icon className="h-3.5 w-3.5 text-emerald-400 shrink-0" />
                    <span className="truncate">{tool.name}</span>
                  </div>
                  <p className="text-[11px] text-[#9CA3AF]">{tool.desc}</p>
                </div>
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={busyKey === tool.id}
                  onClick={() => void handleInstallCurated(tool.id, tool.name)}
                >
                  {busyKey === tool.id ? 'Memasang...' : '1-Klik Pasang'}
                </Button>
              </div>
            );
          })}
        </div>
      </section>

      {/* Rich Visual Mod & Plugin Storefront (Modrinth, Hangar, SpigotMC) */}
      <section className="panel p-4 space-y-3.5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[#F3F4F6]">
              Katalog Mod &amp; Plugin ({server.instance.engine} {mcVersion})
            </h2>
            <p className="text-xs text-[#9CA3AF] mt-0.5">
              Jelajahi ribuan mod &amp; plugin lengkap dengan gambar, pilihan versi file, dan instalasi dependensi otomatis.
            </p>
          </div>

          {/* Source Ecosystem Tabs */}
          <div className="flex items-center gap-1 bg-[#0E1014] p-0.5 rounded-lg border border-white/[0.07]">
            {(
              [
                { id: 'modrinth' as AddonSource, label: 'Modrinth' },
                { id: 'hangar' as AddonSource, label: 'Hangar (PaperMC)' },
                { id: 'spiget' as AddonSource, label: 'SpigotMC' },
              ] as const
            ).map((src) => (
              <button
                key={src.id}
                type="button"
                onClick={() => {
                  setSource(src.id);
                  setCategory('all');
                }}
                className={`px-2.5 py-1 rounded-md text-xs font-medium cursor-pointer transition-colors ${
                  source === src.id
                    ? 'bg-[#1B1E25] text-[#F3F4F6]'
                    : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
                }`}
              >
                {src.label}
              </button>
            ))}
          </div>
        </div>

        {/* Search Input + Version Scope Toggle */}
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative flex-1 min-w-[220px]">
            <Search className="h-3.5 w-3.5 text-[#6B7280] absolute left-3 top-2.5" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void fetchCatalog(0, false);
              }}
              placeholder="Cari mod/plugin (kosongkan untuk melihat yang paling populer)..."
              className="input-field w-full pl-8"
            />
          </div>

          {/* Version Scope Filter: Exact MC Version vs All Versions */}
          <div
            className="flex items-center gap-1 bg-[#0E1014] p-0.5 rounded-lg border border-white/[0.07]"
            title="Pilih apakah hanya menampilkan mod yang menandai versi server ini atau semua versi kompatibel"
          >
            <button
              type="button"
              onClick={() => setExactVersionOnly(true)}
              className={`px-2.5 py-1.5 rounded-md text-[11.5px] font-medium cursor-pointer transition-colors inline-flex items-center gap-1 ${
                exactVersionOnly
                  ? 'bg-emerald-500/15 text-emerald-300 border border-emerald-500/25'
                  : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
              }`}
            >
              <Filter className="h-3 w-3" />
              Khusus {mcVersion}
            </button>
            <button
              type="button"
              onClick={() => setExactVersionOnly(false)}
              className={`px-2.5 py-1.5 rounded-md text-[11.5px] font-medium cursor-pointer transition-colors ${
                !exactVersionOnly
                  ? 'bg-[#1B1E25] text-[#F3F4F6]'
                  : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
              }`}
            >
              Semua Versi
            </button>
          </div>

          <Button
            variant="primary"
            size="md"
            disabled={searching}
            icon={searching ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : undefined}
            onClick={() => void fetchCatalog(0, false)}
          >
            Cari
          </Button>
        </div>

        {/* Category Filter Pills */}
        {activeCategories.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5">
            {activeCategories.map((cat) => (
              <button
                key={cat.id}
                type="button"
                onClick={() => setCategory(cat.id)}
                className={`px-2.5 py-1 rounded-full text-[11px] font-medium cursor-pointer transition-colors border ${
                  category === cat.id
                    ? 'bg-[#1B1E25] text-[#F3F4F6] border-white/20'
                    : 'bg-[#0E1014] text-[#9CA3AF] border-white/[0.06] hover:text-[#E5E7EB]'
                }`}
              >
                {cat.label}
              </button>
            ))}
          </div>
        )}

        {/* Storefront Cards Grid */}
        {searching && remoteResults.length === 0 ? (
          <div className="py-12 flex items-center justify-center gap-2 text-xs text-[#9CA3AF]">
            <Loader2 className="h-4 w-4 animate-spin text-emerald-400" />
            Memuat daftar mod &amp; plugin populer...
          </div>
        ) : remoteResults.length === 0 ? (
          <div className="py-10 text-center space-y-2 border border-dashed border-white/[0.08] rounded-lg">
            <div className="text-xs text-[#9CA3AF]">
              {exactVersionOnly
                ? `Belum ada mod di ${source} yang secara khusus menandai versi ${mcVersion}.`
                : 'Tidak ada hasil yang cocok dengan pencarian Anda.'}
            </div>
            {exactVersionOnly && (
              <Button
                variant="secondary"
                size="xs"
                onClick={() => setExactVersionOnly(false)}
              >
                Tampilkan Semua Versi Kompatibel
              </Button>
            )}
          </div>
        ) : (
          <div className="space-y-3">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5 max-h-[460px] overflow-y-auto pr-1">
              {remoteResults.map((hit) => (
                <motion.div
                  key={`${hit.source}-${hit.projectId}`}
                  initial={{ opacity: 0, y: 4 }}
                  animate={{ opacity: 1, y: 0 }}
                  transition={{ duration: 0.14 }}
                  className="panel-elevated p-3 flex items-start gap-3 hover:border-white/15 transition-colors"
                >
                  <AddonArtwork iconUrl={hit.iconUrl} title={hit.title} />

                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-[13px] font-semibold text-[#F3F4F6] truncate">
                        {hit.title}
                      </span>
                      <span className="text-[10.5px] font-mono text-[#9CA3AF] tabular-nums shrink-0">
                        {formatNumber(hit.downloads)} dl
                      </span>
                    </div>
                    <p className="text-[11px] text-[#9CA3AF] line-clamp-2 leading-relaxed">
                      {hit.description || 'Tidak ada deskripsi.'}
                    </p>
                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                      <span className="text-[10.5px] text-[#6B7280] truncate">
                        oleh <span className="text-[#9CA3AF]">{hit.author}</span>
                      </span>
                      <div className="flex items-center gap-1.5">
                        <Button
                          variant="ghost"
                          size="xs"
                          icon={<FileArchive className="h-3 w-3" />}
                          onClick={() => void handleOpenVersions(hit)}
                          title="Lihat semua file & pilih versi spesifik"
                        >
                          Files
                        </Button>
                        <Button
                          variant="emerald"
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
                          Pasang
                        </Button>
                      </div>
                    </div>
                  </div>
                </motion.div>
              ))}
            </div>

            {hasMore && (
              <div className="flex justify-center pt-1">
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={loadingMore}
                  icon={
                    loadingMore ? (
                      <Loader2 className="h-3.5 w-3.5 animate-spin" />
                    ) : undefined
                  }
                  onClick={() => void fetchCatalog(offset, true)}
                >
                  {loadingMore ? 'Memuat lebih banyak...' : 'Muat Lebih Banyak Mod & Plugin'}
                </Button>
              </div>
            )}
          </div>
        )}
      </section>

      {/* Installed Addons List */}
      <section className="panel p-4 space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
            <Package className="h-4 w-4 text-zinc-400" />
            Terpasang di Server ({installed.length})
          </h2>
        </div>

        {installed.length === 0 ? (
          <div className="py-8 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
            Belum ada plugin atau mod terpasang di folder server ini.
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
                        Core System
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
                    title="Hapus addon"
                  />
                </div>
              </div>
            ))}
          </div>
        )}
      </section>

      {/* Mod / Plugin Files & Versions Picker Modal */}
      <AnimatePresence>
        {selectedAddon && (
          <motion.div
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-6"
          >
            <motion.div
              initial={{ opacity: 0, scale: 0.97, y: 10 }}
              animate={{ opacity: 1, scale: 1, y: 0 }}
              exit={{ opacity: 0, scale: 0.97, y: 10 }}
              transition={{ duration: 0.16 }}
              className="w-full max-w-2xl max-h-[80vh] panel flex flex-col overflow-hidden shadow-2xl border-white/15"
            >
              <div className="p-4 bg-[#0F1116] border-b border-white/[0.08] flex items-center justify-between gap-3">
                <div className="flex items-center gap-3 min-w-0">
                  <AddonArtwork
                    iconUrl={selectedAddon.iconUrl}
                    title={selectedAddon.title}
                  />
                  <div className="min-w-0">
                    <h3 className="text-sm font-semibold text-[#F3F4F6] truncate">
                      {selectedAddon.title} — Daftar File &amp; Versi
                    </h3>
                    <p className="text-xs text-[#9CA3AF] truncate">
                      oleh {selectedAddon.author} • Sumber: {selectedAddon.source}
                    </p>
                  </div>
                </div>
                <Button
                  variant="ghost"
                  size="xs"
                  icon={<X className="h-4 w-4" />}
                  onClick={() => setSelectedAddon(null)}
                />
              </div>

              <div className="px-4 py-2.5 bg-[#111319] border-b border-white/[0.06] flex items-center justify-between gap-2">
                <span className="text-xs text-[#9CA3AF]">
                  Filter versi file untuk server{' '}
                  <strong className="text-[#E5E7EB] font-mono">{mcVersion}</strong>:
                </span>
                <div className="flex items-center gap-1 bg-[#0E1014] p-0.5 rounded-md border border-white/[0.07]">
                  <button
                    type="button"
                    onClick={() => void handleOpenVersions(selectedAddon, true)}
                    className={`px-2 py-1 rounded text-[11px] cursor-pointer ${
                      versionExactOnly
                        ? 'bg-emerald-500/15 text-emerald-300'
                        : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
                    }`}
                  >
                    Khusus {mcVersion}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleOpenVersions(selectedAddon, false)}
                    className={`px-2 py-1 rounded text-[11px] cursor-pointer ${
                      !versionExactOnly
                        ? 'bg-[#1B1E25] text-[#F3F4F6]'
                        : 'text-[#9CA3AF] hover:text-[#E5E7EB]'
                    }`}
                  >
                    Semua Versi
                  </button>
                </div>
              </div>

              <div className="flex-1 overflow-y-auto divide-y divide-white/[0.06]">
                {loadingVersions ? (
                  <div className="py-12 flex items-center justify-center gap-2 text-xs text-[#9CA3AF]">
                    <Loader2 className="h-4 w-4 animate-spin text-emerald-400" />
                    Mengambil daftar rilis file...
                  </div>
                ) : addonVersions.length === 0 ? (
                  <div className="py-12 text-center space-y-2">
                    <div className="text-xs text-[#9CA3AF]">
                      Tidak ada file khusus untuk {mcVersion}.
                    </div>
                    {versionExactOnly && (
                      <Button
                        variant="secondary"
                        size="xs"
                        onClick={() => void handleOpenVersions(selectedAddon, false)}
                      >
                        Lihat Semua Versi Tersedia
                      </Button>
                    )}
                  </div>
                ) : (
                  addonVersions.map((ver) => (
                    <div
                      key={ver.versionId}
                      className="px-4 py-3 hover:bg-white/[0.025] flex items-center justify-between gap-3"
                    >
                      <div className="min-w-0 space-y-1">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-xs font-semibold text-[#F3F4F6] truncate">
                            {ver.name}
                          </span>
                          <span
                            className={`px-1.5 py-0.5 rounded text-[10px] font-mono uppercase ${
                              ver.releaseType === 'release'
                                ? 'bg-emerald-500/12 text-emerald-400 border border-emerald-500/20'
                                : 'bg-amber-500/12 text-amber-300 border border-amber-500/25'
                            }`}
                          >
                            {ver.releaseType}
                          </span>
                        </div>
                        <div className="text-[11px] font-mono text-[#6B7280] flex flex-wrap items-center gap-2">
                          <span className="truncate max-w-xs">{ver.filename}</span>
                          {ver.sizeBytes > 0 && (
                            <span className="tabular-nums">• {formatBytes(ver.sizeBytes)}</span>
                          )}
                          {ver.gameVersions.length > 0 && (
                            <span className="text-[#9CA3AF]">
                              • MC {ver.gameVersions.slice(0, 4).join(', ')}
                              {ver.gameVersions.length > 4 ? '…' : ''}
                            </span>
                          )}
                        </div>
                      </div>

                      <Button
                        variant="emerald"
                        size="xs"
                        disabled={busyKey === `ver-${ver.versionId}`}
                        icon={
                          busyKey === `ver-${ver.versionId}` ? (
                            <Loader2 className="h-3 w-3 animate-spin" />
                          ) : (
                            <Download className="h-3 w-3" />
                          )
                        }
                        onClick={() => void handleInstallSpecificVersion(selectedAddon, ver)}
                      >
                        Pasang
                      </Button>
                    </div>
                  ))
                )}
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
