import { useCallback, useEffect, useMemo, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import {
  Archive,
  ChevronRight,
  CornerLeftUp,
  Edit3,
  FileCode2,
  FilePlus2,
  FileText,
  Folder,
  FolderOpen,
  FolderPlus,
  HardDrive,
  Loader2,
  Package,
  Pencil,
  RefreshCw,
  Save,
  Search,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { api, formatIpcError, isTauriRuntime } from '../../services/api';
import type { ServerFileEntry, ServerSummary } from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { formatBytes } from '../../components/format';

interface FilesTabProps {
  server: ServerSummary;
}

function FileIcon({ entry }: { entry: ServerFileEntry }) {
  if (entry.isDir) {
    return <Folder className="h-4 w-4 text-amber-400 shrink-0" />;
  }
  if (entry.extension === 'jar') {
    return <Package className="h-4 w-4 text-emerald-400 shrink-0" />;
  }
  if (['zip', 'zst', 'gz', 'tar'].includes(entry.extension)) {
    return <Archive className="h-4 w-4 text-sky-400 shrink-0" />;
  }
  if (['yml', 'yaml', 'json', 'properties', 'toml', 'cfg', 'conf'].includes(entry.extension)) {
    return <FileCode2 className="h-4 w-4 text-violet-400 shrink-0" />;
  }
  return <FileText className="h-4 w-4 text-[#9CA3AF] shrink-0" />;
}

export function FilesTab({ server }: FilesTabProps) {
  const sid = server.instance.id;
  const pushToast = useStudioStore((s) => s.pushToast);
  const refreshServers = useStudioStore((s) => s.refreshServers);

  const [currentDir, setCurrentDir] = useState('');
  const [entries, setEntries] = useState<ServerFileEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [filter, setFilter] = useState('');
  const [busy, setBusy] = useState(false);

  // Inline create modal state
  const [createMode, setCreateMode] = useState<'folder' | 'file' | null>(null);
  const [createName, setCreateName] = useState('');

  // Inline rename state
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameValue, setRenameValue] = useState('');

  // Inline text file editor modal state
  const [editingPath, setEditingPath] = useState<string | null>(null);
  const [editorContent, setEditorContent] = useState('');
  const [editorOriginal, setEditorOriginal] = useState('');
  const [savingEditor, setSavingEditor] = useState(false);

  const loadDirectory = useCallback(
    async (relDir: string) => {
      if (!isTauriRuntime()) return;
      setLoading(true);
      try {
        const list = await api.listServerFiles(sid, relDir);
        setEntries(list);
        setCurrentDir(relDir);
      } catch (err) {
        pushToast('error', 'Gagal membuka folder', formatIpcError(err));
      } finally {
        setLoading(false);
      }
    },
    [sid, pushToast],
  );

  useEffect(() => {
    void loadDirectory('');
  }, [loadDirectory]);

  const breadcrumbs = useMemo(() => {
    if (!currentDir) return [];
    const parts = currentDir.split('/').filter(Boolean);
    return parts.map((label, idx) => ({
      label,
      path: parts.slice(0, idx + 1).join('/'),
    }));
  }, [currentDir]);

  const parentDir = useMemo(() => {
    if (!currentDir) return null;
    const parts = currentDir.split('/').filter(Boolean);
    parts.pop();
    return parts.join('/');
  }, [currentDir]);

  const filteredEntries = useMemo(() => {
    const q = filter.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((e) => e.name.toLowerCase().includes(q));
  }, [entries, filter]);

  const quickShortcuts = useMemo(() => {
    const addonDir =
      server.instance.engine === 'fabric' ||
      server.instance.engine === 'forge' ||
      server.instance.engine === 'neoforge'
        ? 'mods'
        : 'plugins';
    return [
      { label: 'Root /', path: '' },
      { label: `${addonDir}/`, path: addonDir },
      { label: 'config/', path: 'config' },
      { label: 'logs/', path: 'logs' },
      { label: `${server.instance.activeWorld}/`, path: server.instance.activeWorld },
    ];
  }, [server.instance.engine, server.instance.activeWorld]);

  const handleUploadFiles = async () => {
    try {
      const picked = await api.pickAnyFiles();
      if (picked.length === 0) return;
      setBusy(true);
      const res = await api.uploadFilesToServerDir(sid, currentDir, picked);
      pushToast(res.stagedCount > 0 ? 'warning' : 'success', 'Unggah File', res.message);
      await loadDirectory(currentDir);
      if (res.stagedCount > 0) {
        await refreshServers();
      }
    } catch (err) {
      pushToast('error', 'Gagal mengunggah file', formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleCreateSubmit = async () => {
    const trimmed = createName.trim().replace(/^\/+|\/+$/g, '');
    if (!trimmed || !createMode) return;
    const relPath = currentDir ? `${currentDir}/${trimmed}` : trimmed;
    setBusy(true);
    try {
      if (createMode === 'folder') {
        await api.createServerDirectory(sid, relPath);
        pushToast('success', 'Folder dibuat', `/${relPath}`);
      } else {
        await api.writeServerTextFile(sid, relPath, '');
        pushToast('success', 'File baru dibuat', `/${relPath}`);
        setEditingPath(relPath);
        setEditorContent('');
        setEditorOriginal('');
      }
      setCreateMode(null);
      setCreateName('');
      await loadDirectory(currentDir);
    } catch (err) {
      pushToast('error', 'Gagal membuat item baru', formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenFile = async (entry: ServerFileEntry) => {
    if (entry.isDir) {
      await loadDirectory(entry.relPath);
      return;
    }
    if (!entry.editable) {
      pushToast(
        'info',
        entry.name,
        'Berkas biner tidak dapat diedit langsung di editor teks. Gunakan tombol Explorer OS untuk mengelola.',
      );
      return;
    }
    setBusy(true);
    try {
      const content = await api.readServerTextFile(sid, entry.relPath);
      setEditingPath(entry.relPath);
      setEditorContent(content);
      setEditorOriginal(content);
    } catch (err) {
      pushToast('error', 'Gagal membaca file', formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveEditor = useCallback(async () => {
    if (!editingPath) return;
    setSavingEditor(true);
    try {
      await api.writeServerTextFile(sid, editingPath, editorContent);
      setEditorOriginal(editorContent);
      pushToast('success', 'File disimpan', `/${editingPath}`);
      await loadDirectory(currentDir);
    } catch (err) {
      pushToast('error', 'Gagal menyimpan file', formatIpcError(err));
    } finally {
      setSavingEditor(false);
    }
  }, [editingPath, editorContent, sid, pushToast, loadDirectory, currentDir]);

  // Ctrl+S / Cmd+S shortcut inside inline file editor
  useEffect(() => {
    if (!editingPath) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
        e.preventDefault();
        void handleSaveEditor();
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [editingPath, handleSaveEditor]);

  const handleConfirmRename = async () => {
    if (!renamingPath || !renameValue.trim()) return;
    setBusy(true);
    try {
      const newRel = await api.renameServerEntry(sid, renamingPath, renameValue.trim());
      pushToast('success', 'Nama diubah', `Dipindah ke /${newRel}`);
      setRenamingPath(null);
      setRenameValue('');
      await loadDirectory(currentDir);
    } catch (err) {
      pushToast('error', 'Gagal mengubah nama', formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleDelete = async (entry: ServerFileEntry) => {
    const label = entry.isDir ? `folder "${entry.name}" beserta seluruh isinya` : `file "${entry.name}"`;
    if (!window.confirm(`Hapus permanen ${label}?`)) return;
    setBusy(true);
    try {
      await api.deleteServerEntry(sid, entry.relPath);
      pushToast('info', 'Item dihapus', `/${entry.relPath}`);
      await loadDirectory(currentDir);
    } catch (err) {
      pushToast('error', 'Gagal menghapus', formatIpcError(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenInOs = async () => {
    try {
      await api.openServerFolderInOs(sid, currentDir);
    } catch (err) {
      pushToast('error', 'Gagal membuka File Explorer OS', formatIpcError(err));
    }
  };

  const editorDirty = editorContent !== editorOriginal;

  return (
    <div className="h-full min-h-0 flex flex-col gap-3.5 overflow-hidden">
      {/* Header & Quick Shortcuts */}
      <section className="panel p-4 space-y-3 shrink-0">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
              <FolderOpen className="h-4 w-4 text-amber-400" />
              Server File Manager
            </h2>
            <p className="text-xs text-[#9CA3AF] mt-0.5">
              Kelola seluruh file server ala Aternos — unggah mod/plugin <code>.jar</code> eksternal, edit <code>.yml</code>/<code>.properties</code>, atau kelola folder world dengan aman.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <Button
              variant="emerald"
              size="xs"
              disabled={busy}
              icon={<Upload className="h-3.5 w-3.5" />}
              onClick={() => void handleUploadFiles()}
            >
              Upload File / Mod
            </Button>
            <Button
              variant="secondary"
              size="xs"
              disabled={busy}
              icon={<FolderPlus className="h-3.5 w-3.5" />}
              onClick={() => {
                setCreateMode('folder');
                setCreateName('');
              }}
            >
              + Folder
            </Button>
            <Button
              variant="secondary"
              size="xs"
              disabled={busy}
              icon={<FilePlus2 className="h-3.5 w-3.5" />}
              onClick={() => {
                setCreateMode('file');
                setCreateName('');
              }}
            >
              + File
            </Button>
            <Button
              variant="ghost"
              size="xs"
              icon={<HardDrive className="h-3.5 w-3.5" />}
              onClick={() => void handleOpenInOs()}
              title="Buka folder ini langsung di File Manager OS Anda"
            >
              Explorer OS
            </Button>
            <Button
              variant="ghost"
              size="xs"
              disabled={loading}
              icon={<RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />}
              onClick={() => void loadDirectory(currentDir)}
              title="Muat ulang daftar file"
            />
          </div>
        </div>

        {/* Quick Folder Shortcuts + Search */}
        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <div className="flex flex-wrap items-center gap-1.5">
            {quickShortcuts.map((sc) => {
              const active = currentDir === sc.path;
              return (
                <button
                  key={sc.label}
                  type="button"
                  onClick={() => void loadDirectory(sc.path)}
                  className={`px-2.5 py-1 rounded-md text-[11px] font-mono transition-colors cursor-pointer border ${
                    active
                      ? 'bg-[#1B1E25] text-[#F3F4F6] border-white/20'
                      : 'bg-[#0E1014] text-[#9CA3AF] border-white/[0.06] hover:text-[#E5E7EB] hover:border-white/15'
                  }`}
                >
                  {sc.label}
                </button>
              );
            })}
          </div>
          <div className="relative">
            <Search className="h-3 w-3 text-[#6B7280] absolute left-2.5 top-2" />
            <input
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
              placeholder="Cari file di folder ini..."
              className="input-field pl-7 py-1 text-xs w-52"
            />
          </div>
        </div>

        {/* Inline Create Folder / File Bar */}
        <AnimatePresence>
          {createMode && (
            <motion.div
              initial={{ opacity: 0, height: 0 }}
              animate={{ opacity: 1, height: 'auto' }}
              exit={{ opacity: 0, height: 0 }}
              className="overflow-hidden"
            >
              <div className="panel-elevated p-2.5 flex flex-wrap items-center gap-2 mt-1">
                <span className="text-xs font-medium text-[#E5E7EB]">
                  {createMode === 'folder' ? 'Folder baru di' : 'File teks baru di'}{' '}
                  <code className="font-mono text-amber-300">/{currentDir}</code>:
                </span>
                <input
                  autoFocus
                  value={createName}
                  onChange={(e) => setCreateName(e.target.value)}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') void handleCreateSubmit();
                    if (e.key === 'Escape') setCreateMode(null);
                  }}
                  placeholder={createMode === 'folder' ? 'nama-folder' : 'config-baru.yml'}
                  className="input-field flex-1 min-w-[180px] py-1 text-xs font-mono"
                />
                <Button
                  variant="primary"
                  size="xs"
                  disabled={!createName.trim() || busy}
                  onClick={() => void handleCreateSubmit()}
                >
                  Buat
                </Button>
                <Button variant="ghost" size="xs" onClick={() => setCreateMode(null)}>
                  Batal
                </Button>
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </section>

      {/* Main Aternos-Style Directory Listing */}
      <section className="panel flex-1 min-h-0 flex flex-col overflow-hidden">
        {/* Breadcrumb Path Bar */}
        <div className="px-4 py-2.5 bg-[#0F1116] border-b border-white/[0.07] flex items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-1 font-mono overflow-x-auto">
            <button
              type="button"
              onClick={() => void loadDirectory('')}
              className="text-[#E5E7EB] hover:text-emerald-400 transition-colors cursor-pointer shrink-0"
            >
              {server.instance.slug}
            </button>
            {breadcrumbs.map((bc) => (
              <span key={bc.path} className="inline-flex items-center gap-1 shrink-0">
                <ChevronRight className="h-3 w-3 text-[#4B5563]" />
                <button
                  type="button"
                  onClick={() => void loadDirectory(bc.path)}
                  className="text-[#D1D5DB] hover:text-emerald-400 transition-colors cursor-pointer"
                >
                  {bc.label}
                </button>
              </span>
            ))}
          </div>
          <span className="text-[11px] font-mono text-[#6B7280] tabular-nums shrink-0">
            {filteredEntries.length} item
          </span>
        </div>

        {/* File Rows */}
        <div className="flex-1 overflow-y-auto divide-y divide-white/[0.05]">
          {parentDir !== null && (
            <button
              type="button"
              onClick={() => void loadDirectory(parentDir)}
              className="w-full px-4 py-2.5 flex items-center gap-3 text-left hover:bg-white/[0.03] transition-colors cursor-pointer"
            >
              <CornerLeftUp className="h-4 w-4 text-[#9CA3AF]" />
              <span className="text-xs font-mono text-[#9CA3AF]">.. (Kembali ke folder sebelumnya)</span>
            </button>
          )}

          {loading ? (
            <div className="py-12 flex items-center justify-center gap-2 text-xs text-[#9CA3AF]">
              <Loader2 className="h-4 w-4 animate-spin" />
              Membaca direktori...
            </div>
          ) : filteredEntries.length === 0 ? (
            <div className="py-14 text-center space-y-2">
              <div className="text-xs text-[#6B7280]">
                {filter.trim()
                  ? `Tidak ada file yang cocok dengan "${filter}".`
                  : 'Folder ini masih kosong.'}
              </div>
              {!filter.trim() && (
                <Button
                  variant="secondary"
                  size="xs"
                  icon={<Upload className="h-3.5 w-3.5" />}
                  onClick={() => void handleUploadFiles()}
                >
                  Upload File ke Folder Ini
                </Button>
              )}
            </div>
          ) : (
            filteredEntries.map((entry) => {
              const isRenaming = renamingPath === entry.relPath;
              return (
                <div
                  key={entry.relPath}
                  className="group px-4 py-2.5 hover:bg-white/[0.025] transition-colors flex items-center justify-between gap-3"
                >
                  <div className="min-w-0 flex-1 flex items-center gap-3">
                    <FileIcon entry={entry} />
                    {isRenaming ? (
                      <div className="flex items-center gap-2 flex-1 max-w-md">
                        <input
                          autoFocus
                          value={renameValue}
                          onChange={(e) => setRenameValue(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') void handleConfirmRename();
                            if (e.key === 'Escape') setRenamingPath(null);
                          }}
                          className="input-field py-0.5 text-xs font-mono flex-1"
                        />
                        <Button
                          variant="primary"
                          size="xs"
                          onClick={() => void handleConfirmRename()}
                        >
                          OK
                        </Button>
                        <Button
                          variant="ghost"
                          size="xs"
                          onClick={() => setRenamingPath(null)}
                        >
                          Batal
                        </Button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        onClick={() => void handleOpenFile(entry)}
                        className="min-w-0 text-left cursor-pointer group/name"
                      >
                        <div className="text-xs font-mono text-[#F3F4F6] group-hover/name:text-emerald-400 transition-colors truncate">
                          {entry.name}
                        </div>
                      </button>
                    )}
                  </div>

                  <div className="flex items-center gap-4 shrink-0">
                    <span className="text-[11px] font-mono tabular-nums text-[#6B7280] w-20 text-right hidden sm:inline">
                      {entry.isDir ? 'Folder' : formatBytes(entry.sizeBytes)}
                    </span>
                    <span className="text-[11px] font-mono tabular-nums text-[#4B5563] w-32 text-right hidden md:inline">
                      {entry.modifiedAt
                        ? entry.modifiedAt.slice(0, 16).replace('T', ' ')
                        : '—'}
                    </span>

                    <div className="flex items-center gap-1">
                      {entry.editable && (
                        <Button
                          variant="secondary"
                          size="xs"
                          icon={<Edit3 className="h-3 w-3" />}
                          onClick={() => void handleOpenFile(entry)}
                        >
                          Edit
                        </Button>
                      )}
                      <Button
                        variant="ghost"
                        size="xs"
                        icon={<Pencil className="h-3 w-3" />}
                        onClick={() => {
                          setRenamingPath(entry.relPath);
                          setRenameValue(entry.name);
                        }}
                        title="Ubah nama"
                      />
                      <Button
                        variant="ghost"
                        size="xs"
                        icon={<Trash2 className="h-3.5 w-3.5 text-rose-400" />}
                        onClick={() => void handleDelete(entry)}
                        title="Hapus"
                      />
                    </div>
                  </div>
                </div>
              );
            })
          )}
        </div>
      </section>

      {/* Inline File Editor Modal */}
      <AnimatePresence>
        {editingPath && (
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
              className="w-full max-w-4xl h-[82vh] panel flex flex-col overflow-hidden shadow-2xl border-white/15"
            >
              <div className="px-4 py-3 bg-[#0F1116] border-b border-white/[0.08] flex items-center justify-between gap-3">
                <div className="min-w-0 flex items-center gap-2">
                  <FileCode2 className="h-4 w-4 text-emerald-400 shrink-0" />
                  <span className="text-xs font-mono text-[#F3F4F6] truncate">
                    /{editingPath}
                  </span>
                  {editorDirty && (
                    <span className="px-1.5 py-0.5 rounded text-[10px] bg-amber-500/15 text-amber-300 border border-amber-500/25">
                      Belum disimpan
                    </span>
                  )}
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  <Button
                    variant="emerald"
                    size="xs"
                    disabled={savingEditor || !editorDirty}
                    icon={
                      savingEditor ? (
                        <Loader2 className="h-3.5 w-3.5 animate-spin" />
                      ) : (
                        <Save className="h-3.5 w-3.5" />
                      )
                    }
                    onClick={() => void handleSaveEditor()}
                  >
                    Simpan (Ctrl+S)
                  </Button>
                  <Button
                    variant="ghost"
                    size="xs"
                    icon={<X className="h-4 w-4" />}
                    onClick={() => {
                      if (
                        editorDirty &&
                        !window.confirm('Tutup editor tanpa menyimpan perubahan?')
                      ) {
                        return;
                      }
                      setEditingPath(null);
                    }}
                  />
                </div>
              </div>
              <textarea
                value={editorContent}
                onChange={(e) => setEditorContent(e.target.value)}
                spellCheck={false}
                className="flex-1 w-full bg-[#0A0B0E] text-[#E5E7EB] font-mono text-[12.5px] leading-relaxed p-4 outline-none resize-none"
              />
              <div className="px-4 py-2 bg-[#0F1116] border-t border-white/[0.07] flex items-center justify-between text-[11px] font-mono text-[#6B7280] tabular-nums">
                <span>{editorContent.split('\n').length} baris</span>
                <span>Tekan Ctrl+S untuk menyimpan cepat</span>
              </div>
            </motion.div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
