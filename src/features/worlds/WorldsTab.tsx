import { useCallback, useEffect, useState } from 'react';
import {
  CheckCircle2,
  Download,
  Flame,
  FolderInput,
  Globe,
  HardDrive,
  Plus,
  RefreshCw,
  Sparkles,
  Upload,
} from 'lucide-react';
import { api, formatIpcError } from '../../services/api';
import type { CreateWorldRequest, DimensionKind, ServerSummary, WorldInfo } from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { Toggle } from '../../components/Toggle';
import { formatBytes } from '../../components/format';

interface WorldsTabProps {
  server: ServerSummary;
}

export function WorldsTab({ server }: WorldsTabProps) {
  const sid = server.instance.id;
  const refreshServers = useStudioStore((s) => s.refreshServers);
  const pushToast = useStudioStore((s) => s.pushToast);

  const [worlds, setWorlds] = useState<WorldInfo[]>([]);
  const [backupBeforeSwitch, setBackupBeforeSwitch] = useState(true);
  const [showCreate, setShowCreate] = useState(false);
  const [newName, setNewName] = useState('');
  const [newSeed, setNewSeed] = useState('');
  const [levelType, setLevelType] = useState('minecraft:normal');
  const [difficulty, setDifficulty] = useState('normal');
  const [hardcore, setHardcore] = useState(false);
  const [activateNow, setActivateNow] = useState(false);
  const [busy, setBusy] = useState<string | null>(null);

  const loadWorlds = useCallback(async () => {
    try {
      const list = await api.listWorlds(sid);
      setWorlds(list);
    } catch (err) {
      pushToast('error', 'Failed listing worlds', formatIpcError(err));
    }
  }, [sid, pushToast]);

  useEffect(() => {
    void loadWorlds();
  }, [loadWorlds]);

  const handleCreateWorld = async () => {
    if (!newName.trim()) return;
    setBusy('create');
    try {
      const req: CreateWorldRequest = {
        name: newName.trim(),
        seed: newSeed.trim() || null,
        levelType,
        difficulty,
        hardcore,
        activateImmediately: activateNow,
      };
      const w = await api.createWorld(sid, req);
      pushToast('success', 'World created', `"${w.name}" prepared.`);
      setNewName('');
      setNewSeed('');
      setShowCreate(false);
      await loadWorlds();
      await refreshServers();
    } catch (err) {
      pushToast('error', 'Create world failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleSwitch = async (worldName: string) => {
    setBusy(`switch-${worldName}`);
    try {
      await api.switchWorld(sid, worldName, backupBeforeSwitch);
      await loadWorlds();
      await refreshServers();
      pushToast('success', 'Active world switched', `Now using "${worldName}".`);
    } catch (err) {
      pushToast('error', 'Switch world failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleImport = async (directory: boolean) => {
    try {
      const src = await api.pickWorldSource(directory);
      if (!src) return;
      const targetName = window.prompt(
        'Enter target world name:',
        `imported-${Date.now().toString().slice(-4)}`,
      );
      if (!targetName?.trim()) return;
      setBusy('import');
      const created = await api.importWorld(sid, src, targetName.trim());
      await loadWorlds();
      pushToast('success', 'World imported', `Imported cleanly as "${created}".`);
    } catch (err) {
      pushToast('error', 'World import failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleExport = async (worldName: string) => {
    try {
      const dest = await api.pickSavePath(`${server.instance.slug}-${worldName}.zip`, 'zip');
      if (!dest) return;
      setBusy(`export-${worldName}`);
      const size = await api.exportWorld(sid, worldName, dest);
      pushToast(
        'success',
        'World exported',
        `Saved "${worldName}" (${formatBytes(size)}) including dimensions.`,
      );
    } catch (err) {
      pushToast('error', 'World export failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  const handleResetDimension = async (worldName: string, dim: DimensionKind) => {
    const label = dim === 'nether' ? 'The Nether' : 'The End';
    if (
      !window.confirm(
        `Reset ${label} for world "${worldName}"? All builds in ${label} will regenerate fresh.`,
      )
    ) {
      return;
    }
    setBusy(`reset-${worldName}-${dim}`);
    try {
      await api.resetWorldDimension(sid, worldName, dim);
      await loadWorlds();
      pushToast('info', `${label} reset`, `Dimension regenerated cleanly for "${worldName}".`);
    } catch (err) {
      pushToast('error', 'Dimension reset failed', formatIpcError(err));
    } finally {
      setBusy(null);
    }
  };

  return (
    <div className="space-y-5 overflow-y-auto pr-1 pb-6">
      {/* Toolbar */}
      <section className="panel p-4 flex flex-wrap items-center justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
            <Globe className="h-4 w-4 text-emerald-400" />
            World Manager
          </h2>
          <p className="text-xs text-[#9CA3AF] mt-0.5">
            Switch worlds, import/export portable archives, or reset Nether &amp; End dimensions independently.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="xs"
            disabled={busy !== null}
            icon={<Upload className="h-3.5 w-3.5" />}
            onClick={() => void handleImport(false)}
          >
            Import .zip
          </Button>
          <Button
            variant="secondary"
            size="xs"
            disabled={busy !== null}
            icon={<FolderInput className="h-3.5 w-3.5" />}
            onClick={() => void handleImport(true)}
          >
            Import Folder
          </Button>
          <Button
            variant="primary"
            size="xs"
            icon={<Plus className="h-3.5 w-3.5" />}
            onClick={() => setShowCreate((v) => !v)}
          >
            New World
          </Button>
        </div>
      </section>

      {/* Auto-backup safety switch */}
      <div className="panel px-4 py-3">
        <Toggle
          checked={backupBeforeSwitch}
          onChange={setBackupBeforeSwitch}
          label="Automatic Safety Backup Before Switching Worlds"
          description="Snapshots the currently active world before switching to another world directory."
        />
      </div>

      {/* Create New World Drawer */}
      {showCreate && (
        <section className="panel p-4 space-y-4 border-white/15">
          <div className="text-xs font-semibold text-[#F3F4F6]">Create New World</div>
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">World Name</span>
              <input
                className="input-field w-full"
                placeholder="e.g., season-2"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">Seed (Optional)</span>
              <input
                className="input-field w-full font-mono"
                placeholder="Leave blank for random seed"
                value={newSeed}
                onChange={(e) => setNewSeed(e.target.value)}
              />
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">World Type</span>
              <select
                className="input-field w-full"
                value={levelType}
                onChange={(e) => setLevelType(e.target.value)}
              >
                <option value="minecraft:normal">Default (Normal)</option>
                <option value="minecraft:large_biomes">Large Biomes</option>
                <option value="minecraft:amplified">Amplified</option>
                <option value="minecraft:flat">Superflat</option>
              </select>
            </label>
            <label className="space-y-1">
              <span className="text-[11px] text-[#9CA3AF]">Difficulty</span>
              <select
                className="input-field w-full"
                value={difficulty}
                onChange={(e) => setDifficulty(e.target.value)}
              >
                <option value="peaceful">Peaceful</option>
                <option value="easy">Easy</option>
                <option value="normal">Normal</option>
                <option value="hard">Hard</option>
              </select>
            </label>
          </div>
          <div className="flex flex-wrap items-center gap-6">
            <Toggle checked={hardcore} onChange={setHardcore} label="Hardcore Mode" />
            <Toggle
              checked={activateNow}
              onChange={setActivateNow}
              label="Activate Immediately (requires server stopped)"
            />
          </div>
          <div className="flex justify-end gap-2">
            <Button variant="ghost" size="xs" onClick={() => setShowCreate(false)}>
              Cancel
            </Button>
            <Button
              variant="primary"
              size="xs"
              disabled={!newName.trim() || busy === 'create'}
              onClick={() => void handleCreateWorld()}
            >
              Create World
            </Button>
          </div>
        </section>
      )}

      {/* Worlds Grid */}
      <section className="space-y-3">
        {worlds.map((w) => (
          <div key={w.name} className="panel p-4 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2.5">
                <HardDrive
                  className={`h-4 w-4 ${w.isActive ? 'text-emerald-400' : 'text-zinc-500'}`}
                />
                <span className="text-sm font-semibold font-mono text-[#F3F4F6]">
                  {w.name}
                </span>
                {w.isActive && (
                  <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded text-[10.5px] bg-emerald-500/12 text-emerald-400 border border-emerald-500/20">
                    <CheckCircle2 className="h-3 w-3" />
                    Active World
                  </span>
                )}
              </div>

              <div className="flex flex-wrap items-center gap-1.5">
                {!w.isActive && (
                  <Button
                    variant="emerald"
                    size="xs"
                    disabled={server.status !== 'offline' || busy !== null}
                    icon={<RefreshCw className="h-3 w-3" />}
                    onClick={() => void handleSwitch(w.name)}
                  >
                    Set Active
                  </Button>
                )}
                <Button
                  variant="secondary"
                  size="xs"
                  disabled={busy !== null}
                  icon={<Download className="h-3 w-3" />}
                  onClick={() => void handleExport(w.name)}
                >
                  Export .zip
                </Button>
                <Button
                  variant="danger"
                  size="xs"
                  disabled={server.status !== 'offline' || busy !== null}
                  icon={<Flame className="h-3 w-3" />}
                  onClick={() => void handleResetDimension(w.name, 'nether')}
                >
                  Reset Nether
                </Button>
                <Button
                  variant="danger"
                  size="xs"
                  disabled={server.status !== 'offline' || busy !== null}
                  icon={<Sparkles className="h-3 w-3" />}
                  onClick={() => void handleResetDimension(w.name, 'end')}
                >
                  Reset End
                </Button>
              </div>
            </div>

            {/* Dimension Disk Usage Breakdown */}
            <div className="grid grid-cols-4 gap-2 text-xs font-mono tabular-nums">
              <div className="panel-elevated px-3 py-2">
                <div className="text-[10px] font-sans text-[#9CA3AF]">Overworld</div>
                <div className="text-[#F3F4F6] mt-0.5">{formatBytes(w.overworldBytes)}</div>
              </div>
              <div className="panel-elevated px-3 py-2">
                <div className="text-[10px] font-sans text-[#9CA3AF]">Nether</div>
                <div className="text-[#F3F4F6] mt-0.5">{formatBytes(w.netherBytes)}</div>
              </div>
              <div className="panel-elevated px-3 py-2">
                <div className="text-[10px] font-sans text-[#9CA3AF]">The End</div>
                <div className="text-[#F3F4F6] mt-0.5">{formatBytes(w.endBytes)}</div>
              </div>
              <div className="panel-elevated px-3 py-2">
                <div className="text-[10px] font-sans text-[#9CA3AF]">Total Disk</div>
                <div className="text-emerald-400 mt-0.5">{formatBytes(w.totalBytes)}</div>
              </div>
            </div>
          </div>
        ))}
      </section>
    </div>
  );
}
