import { useCallback, useEffect, useMemo, useState } from 'react';
import { motion } from 'framer-motion';
import {
  CheckCircle2,
  Crown,
  Download,
  Loader2,
  Plus,
  RefreshCw,
  Save,
  Shield,
  ShieldCheck,
  Trash2,
  UserPlus,
  Users,
} from 'lucide-react';
import { api, formatIpcError, isTauriRuntime } from '../../services/api';
import type {
  PermissionDescriptor,
  PlayerInfo,
  ServerRole,
  ServerRolesState,
  ServerSummary,
} from '../../services/types';
import { useStudioStore } from '../../stores/useStudioStore';
import { Button } from '../../components/Button';
import { Toggle } from '../../components/Toggle';

interface RolesPermissionsPanelProps {
  server: ServerSummary;
  onlinePlayers: PlayerInfo[];
}

const ROLE_COLORS = [
  { hex: '#F59E0B', name: 'Amber' },
  { hex: '#38BDF8', name: 'Sky' },
  { hex: '#A855F7', name: 'Violet' },
  { hex: '#22C55E', name: 'Emerald' },
  { hex: '#FB7185', name: 'Rose' },
  { hex: '#94A3B8', name: 'Slate' },
];

export function RolesPermissionsPanel({
  server,
  onlinePlayers,
}: RolesPermissionsPanelProps) {
  const sid = server.instance.id;
  const pushToast = useStudioStore((s) => s.pushToast);
  const refreshServers = useStudioStore((s) => s.refreshServers);

  const [state, setState] = useState<ServerRolesState | null>(null);
  const [loading, setLoading] = useState(false);
  const [selectedRoleId, setSelectedRoleId] = useState<string | null>(null);

  // Editable draft for selected role
  const [draftName, setDraftName] = useState('');
  const [draftPrefix, setDraftPrefix] = useState('');
  const [draftColor, setDraftColor] = useState('#38BDF8');
  const [draftPerms, setDraftPerms] = useState<string[]>([]);

  // New custom role form
  const [creatingRole, setCreatingRole] = useState(false);
  const [newRoleName, setNewRoleName] = useState('');
  const [newRolePrefix, setNewRolePrefix] = useState('');
  const [newRoleColor, setNewRoleColor] = useState('#A855F7');

  // Assign player form
  const [playerName, setPlayerName] = useState('');
  const [assignRoleId, setAssignRoleId] = useState('');

  const [busyAction, setBusyAction] = useState<string | null>(null);

  const loadRoles = useCallback(async () => {
    if (!isTauriRuntime()) return;
    setLoading(true);
    try {
      const data = await api.getServerRolesState(sid);
      setState(data);
      setSelectedRoleId((prev) => {
        if (prev && data.roles.some((r) => r.id === prev)) return prev;
        // Default focus on Admin so user can immediately customize Admin permissions
        const admin = data.roles.find((r) => r.slug === 'admin');
        return admin?.id ?? data.roles[0]?.id ?? null;
      });
      setAssignRoleId((prev) => {
        if (prev && data.roles.some((r) => r.id === prev)) return prev;
        const owner = data.roles.find((r) => r.isOwner);
        return owner?.id ?? data.roles[0]?.id ?? '';
      });
    } catch (err) {
      pushToast('error', 'Gagal memuat sistem role', formatIpcError(err));
    } finally {
      setLoading(false);
    }
  }, [sid, pushToast]);

  useEffect(() => {
    void loadRoles();
  }, [loadRoles]);

  const selectedRole: ServerRole | null = useMemo(() => {
    if (!state || !selectedRoleId) return null;
    return state.roles.find((r) => r.id === selectedRoleId) ?? null;
  }, [state, selectedRoleId]);

  useEffect(() => {
    if (!selectedRole) return;
    setDraftName(selectedRole.name);
    setDraftPrefix(selectedRole.prefix);
    setDraftColor(selectedRole.color);
    setDraftPerms(selectedRole.permissions);
  }, [selectedRole]);

  const groupedCatalog = useMemo(() => {
    const map = new Map<string, PermissionDescriptor[]>();
    for (const item of state?.catalog ?? []) {
      const list = map.get(item.category) ?? [];
      list.push(item);
      map.set(item.category, list);
    }
    return Array.from(map.entries());
  }, [state?.catalog]);

  const toggleDraftPerm = (key: string, enabled: boolean) => {
    setDraftPerms((prev) =>
      enabled ? (prev.includes(key) ? prev : [...prev, key]) : prev.filter((k) => k !== key),
    );
  };

  const handleSaveRole = async () => {
    if (!selectedRole) return;
    setBusyAction('save-role');
    try {
      await api.upsertServerRole(sid, {
        id: selectedRole.id,
        name: draftName.trim() || selectedRole.name,
        color: draftColor,
        prefix: draftPrefix,
        permissions: draftPerms,
      });
      await loadRoles();
      pushToast(
        'success',
        `Role "${draftName.trim() || selectedRole.name}" disimpan`,
        server.status === 'online'
          ? 'Izin langsung disinkronkan ke server.'
          : 'Akan otomatis aktif saat server dinyalakan.',
      );
    } catch (err) {
      pushToast('error', 'Gagal menyimpan role', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleCreateCustomRole = async () => {
    const trimmed = newRoleName.trim();
    if (!trimmed) return;
    setBusyAction('create-role');
    try {
      const created = await api.upsertServerRole(sid, {
        id: null,
        name: trimmed,
        color: newRoleColor,
        prefix: newRolePrefix || `[${trimmed}] `,
        permissions: ['world_time_weather'],
      });
      setCreatingRole(false);
      setNewRoleName('');
      setNewRolePrefix('');
      await loadRoles();
      setSelectedRoleId(created.id);
      pushToast('success', `Role "${created.name}" dibuat`, 'Silakan atur izinnya di sebelah kanan.');
    } catch (err) {
      pushToast('error', 'Gagal membuat role baru', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleDeleteRole = async (role: ServerRole) => {
    if (!window.confirm(`Hapus role "${role.name}"? Pemain dengan role ini akan kembali ke Survival.`)) {
      return;
    }
    setBusyAction(`del-${role.id}`);
    try {
      await api.deleteServerRole(sid, role.id);
      await loadRoles();
      pushToast('info', `Role "${role.name}" dihapus`, 'Pemain terkait dikembalikan ke Survival.');
    } catch (err) {
      pushToast('error', 'Gagal menghapus role', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleAssignPlayer = async (overrideName?: string, overrideRoleId?: string) => {
    const targetName = (overrideName ?? playerName).trim();
    const targetRole = overrideRoleId ?? assignRoleId;
    if (!targetName || !targetRole) return;
    setBusyAction(`assign-${targetName}`);
    try {
      const report = await api.assignPlayerRole(sid, targetName, targetRole);
      if (!overrideName) setPlayerName('');
      await loadRoles();
      pushToast(
        report.luckpermsInstalled || !report.appliedLive ? 'success' : 'warning',
        `Role ditetapkan untuk ${targetName}`,
        report.message,
      );
    } catch (err) {
      pushToast('error', 'Gagal menetapkan role', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleRemoveAssignment = async (username: string) => {
    setBusyAction(`rm-${username}`);
    try {
      const report = await api.removePlayerRole(sid, username);
      await loadRoles();
      pushToast('info', `${username} kembali ke Survival`, report.message);
    } catch (err) {
      pushToast('error', 'Gagal menghapus role pemain', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleSyncNow = async () => {
    setBusyAction('sync');
    try {
      const report = await api.syncServerRoles(sid);
      pushToast(report.appliedLive ? 'success' : 'info', 'Sinkronisasi Role', report.message);
    } catch (err) {
      pushToast('error', 'Sinkronisasi gagal', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  const handleInstallLuckPerms = async () => {
    setBusyAction('install-lp');
    try {
      const res = await api.installLuckperms(sid);
      await loadRoles();
      await refreshServers();
      pushToast(res.staged ? 'warning' : 'success', 'LuckPerms', res.message);
    } catch (err) {
      pushToast('error', 'Gagal memasang LuckPerms', formatIpcError(err));
    } finally {
      setBusyAction(null);
    }
  };

  return (
    <section className="panel p-5 space-y-5">
      {/* Header */}
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-sm font-semibold text-[#F3F4F6] flex items-center gap-2">
            <Crown className="h-4 w-4 text-amber-400" />
            Sistem Role &amp; Izin Pemain (Owner, Admin, Moderator &amp; Survival)
          </h2>
          <p className="text-xs text-[#9CA3AF] mt-0.5 leading-relaxed">
            <strong>Owner</strong> memiliki akses penuh ke semua perintah &amp; cheat.{' '}
            <strong>Admin / Role Custom</strong> dapat diatur izinnya secara spesifik. Pemain umum otomatis bermain dalam mode{' '}
            <strong>Survival biasa</strong> tanpa cheat.
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {state?.luckpermsInstalled ? (
            <span className="inline-flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[11px] font-medium bg-emerald-500/10 text-emerald-400 border border-emerald-500/20">
              <CheckCircle2 className="h-3.5 w-3.5" />
              LuckPerms Aktif
            </span>
          ) : (
            <Button
              variant="amber"
              size="xs"
              disabled={busyAction === 'install-lp'}
              icon={
                busyAction === 'install-lp' ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )
              }
              onClick={() => void handleInstallLuckPerms()}
              title="Pasang plugin LuckPerms agar izin spesifik Admin/Moderator aktif penuh di Minecraft"
            >
              Pasang LuckPerms (1-Klik)
            </Button>
          )}
          <Button
            variant="secondary"
            size="xs"
            disabled={busyAction === 'sync'}
            icon={
              <RefreshCw className={`h-3.5 w-3.5 ${busyAction === 'sync' ? 'animate-spin' : ''}`} />
            }
            onClick={() => void handleSyncNow()}
          >
            Sinkronkan Live
          </Button>
        </div>
      </div>

      {loading && !state ? (
        <div className="py-10 flex items-center justify-center gap-2 text-xs text-[#9CA3AF]">
          <Loader2 className="h-4 w-4 animate-spin" />
          Memuat konfigurasi role...
        </div>
      ) : (
        <>
          {/* Roles Grid + Permission Matrix */}
          <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
            {/* Left: Role List */}
            <div className="lg:col-span-4 space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-[11px] font-semibold uppercase tracking-wider text-[#9CA3AF]">
                  Daftar Role ({state?.roles.length ?? 0})
                </span>
                <Button
                  variant="ghost"
                  size="xs"
                  icon={<Plus className="h-3 w-3" />}
                  onClick={() => setCreatingRole((v) => !v)}
                >
                  Role Baru
                </Button>
              </div>

              {creatingRole && (
                <motion.div
                  initial={{ opacity: 0, y: -4 }}
                  animate={{ opacity: 1, y: 0 }}
                  className="panel-elevated p-3 space-y-2.5 border-white/15"
                >
                  <div className="text-[11px] font-medium text-[#E5E7EB]">Buat Role Kustom</div>
                  <input
                    className="input-field w-full text-xs"
                    placeholder="Nama role (misal: Builder, VIP, Co-Admin)"
                    value={newRoleName}
                    onChange={(e) => setNewRoleName(e.target.value)}
                  />
                  <input
                    className="input-field w-full text-xs font-mono"
                    placeholder="Prefix chat (misal: [VIP] )"
                    value={newRolePrefix}
                    onChange={(e) => setNewRolePrefix(e.target.value)}
                  />
                  <div className="flex items-center justify-between pt-1">
                    <div className="flex items-center gap-1.5">
                      {ROLE_COLORS.map((c) => (
                        <button
                          key={c.hex}
                          type="button"
                          onClick={() => setNewRoleColor(c.hex)}
                          style={{ backgroundColor: c.hex }}
                          className={`h-4 w-4 rounded-full cursor-pointer transition-transform ${
                            newRoleColor === c.hex ? 'ring-2 ring-white scale-110' : 'opacity-70 hover:opacity-100'
                          }`}
                          title={c.name}
                        />
                      ))}
                    </div>
                    <Button
                      variant="primary"
                      size="xs"
                      disabled={!newRoleName.trim() || busyAction === 'create-role'}
                      onClick={() => void handleCreateCustomRole()}
                    >
                      Buat
                    </Button>
                  </div>
                </motion.div>
              )}

              <div className="space-y-1.5">
                {(state?.roles ?? []).map((role) => {
                  const active = role.id === selectedRoleId;
                  return (
                    <button
                      key={role.id}
                      type="button"
                      onClick={() => setSelectedRoleId(role.id)}
                      className={`w-full text-left px-3 py-2.5 rounded-lg border transition-all cursor-pointer flex items-center justify-between gap-2 ${
                        active
                          ? 'bg-[#1B1E25] border-white/25'
                          : 'bg-[#0E1014] border-white/[0.06] hover:border-white/[0.14]'
                      }`}
                    >
                      <div className="min-w-0 flex items-center gap-2.5">
                        <span
                          className="h-2.5 w-2.5 rounded-full shrink-0"
                          style={{ backgroundColor: role.color }}
                        />
                        <div className="min-w-0">
                          <div className="text-xs font-semibold text-[#F3F4F6] flex items-center gap-1.5 truncate">
                            {role.name}
                            {role.isOwner && <Crown className="h-3 w-3 text-amber-400 shrink-0" />}
                            {role.isDefault && (
                              <span className="text-[10px] font-normal text-emerald-400 bg-emerald-500/10 px-1.5 rounded">
                                Default
                              </span>
                            )}
                          </div>
                          <div className="text-[10.5px] font-mono text-[#6B7280] truncate">
                            {role.isOwner
                              ? 'Akses penuh (* + OP)'
                              : role.permissions.length === 0
                                ? 'Survival biasa (tanpa cheat)'
                                : `${role.permissions.length} grup izin aktif`}
                          </div>
                        </div>
                      </div>
                      {role.prefix.trim() && (
                        <span
                          className="text-[10px] font-mono px-1.5 py-0.5 rounded bg-black/30 border border-white/[0.06] shrink-0"
                          style={{ color: role.color }}
                        >
                          {role.prefix.trim()}
                        </span>
                      )}
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Right: Selected Role Permission Matrix */}
            <div className="lg:col-span-8 panel-elevated p-4 space-y-4">
              {selectedRole ? (
                <>
                  <div className="flex flex-wrap items-center justify-between gap-3 pb-3 border-b border-white/[0.07]">
                    <div className="flex items-center gap-2.5">
                      <span
                        className="h-3 w-3 rounded-full"
                        style={{ backgroundColor: draftColor }}
                      />
                      <div>
                        <h3 className="text-sm font-semibold text-[#F3F4F6]">
                          Pengaturan Izin: {selectedRole.name}
                        </h3>
                        <p className="text-[11px] text-[#9CA3AF]">
                          Slug LuckPerms: <code className="font-mono text-[#E5E7EB]">{selectedRole.slug}</code>
                        </p>
                      </div>
                    </div>

                    <div className="flex items-center gap-2">
                      {!selectedRole.isOwner && !selectedRole.isDefault && (
                        <Button
                          variant="danger"
                          size="xs"
                          disabled={busyAction === `del-${selectedRole.id}`}
                          icon={<Trash2 className="h-3 w-3" />}
                          onClick={() => void handleDeleteRole(selectedRole)}
                        >
                          Hapus
                        </Button>
                      )}
                      <Button
                        variant="primary"
                        size="xs"
                        disabled={busyAction === 'save-role'}
                        icon={
                          busyAction === 'save-role' ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Save className="h-3.5 w-3.5" />
                          )
                        }
                        onClick={() => void handleSaveRole()}
                      >
                        Simpan &amp; Terapkan
                      </Button>
                    </div>
                  </div>

                  {/* Name, Prefix, Color row */}
                  <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
                    <label className="space-y-1">
                      <span className="text-[11px] text-[#9CA3AF]">Nama Tampilan</span>
                      <input
                        className="input-field w-full text-xs"
                        value={draftName}
                        disabled={selectedRole.isOwner || selectedRole.isDefault}
                        onChange={(e) => setDraftName(e.target.value)}
                      />
                    </label>
                    <label className="space-y-1">
                      <span className="text-[11px] text-[#9CA3AF]">Prefix Chat</span>
                      <input
                        className="input-field w-full text-xs font-mono"
                        placeholder="[Admin] "
                        value={draftPrefix}
                        onChange={(e) => setDraftPrefix(e.target.value)}
                      />
                    </label>
                    <div className="space-y-1">
                      <span className="text-[11px] text-[#9CA3AF]">Warna Lencana</span>
                      <div className="h-[31px] flex items-center gap-2 px-2 rounded-md bg-[#0E1014] border border-white/[0.08]">
                        {ROLE_COLORS.map((c) => (
                          <button
                            key={c.hex}
                            type="button"
                            onClick={() => setDraftColor(c.hex)}
                            style={{ backgroundColor: c.hex }}
                            className={`h-4 w-4 rounded-full cursor-pointer transition-transform ${
                              draftColor === c.hex ? 'ring-2 ring-white scale-110' : 'opacity-65 hover:opacity-100'
                            }`}
                            title={c.name}
                          />
                        ))}
                      </div>
                    </div>
                  </div>

                  {selectedRole.isOwner ? (
                    <div className="rounded-lg bg-amber-500/[0.08] border border-amber-500/25 p-3.5 flex items-start gap-3">
                      <ShieldCheck className="h-4 w-4 text-amber-400 shrink-0 mt-0.5" />
                      <div className="text-xs text-amber-100/90 leading-relaxed">
                        <strong className="text-amber-300">Owner — Akses Penuh Tanpa Batas.</strong>{' '}
                        Pemain dengan role Owner otomatis mendapat status <code>OP</code> penuh dan wildcard{' '}
                        <code>*</code> di LuckPerms sehingga dapat mengakses seluruh perintah server, cheat, world, dan plugin.
                      </div>
                    </div>
                  ) : (
                    <div className="space-y-3.5 max-h-[340px] overflow-y-auto pr-1">
                      {groupedCatalog.map(([category, perms]) => (
                        <div key={category} className="space-y-2">
                          <div className="text-[10.5px] font-semibold uppercase tracking-wider text-[#6B7280]">
                            {category}
                          </div>
                          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                            {perms.map((perm) => {
                              const checked = draftPerms.includes(perm.key);
                              return (
                                <div
                                  key={perm.key}
                                  className={`p-2.5 rounded-lg border transition-colors ${
                                    checked
                                      ? 'bg-emerald-500/[0.06] border-emerald-500/25'
                                      : 'bg-[#0E1014] border-white/[0.06]'
                                  }`}
                                >
                                  <Toggle
                                    checked={checked}
                                    onChange={(next) => toggleDraftPerm(perm.key, next)}
                                    label={perm.label}
                                    description={perm.description}
                                  />
                                </div>
                              );
                            })}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </>
              ) : (
                <div className="py-12 text-center text-xs text-[#6B7280]">
                  Pilih salah satu role di sebelah kiri untuk mengatur izinnya.
                </div>
              )}
            </div>
          </div>

          {/* Player Role Assignments */}
          <div className="panel-elevated p-4 space-y-3.5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h3 className="text-xs font-semibold text-[#F3F4F6] flex items-center gap-1.5">
                  <Users className="h-3.5 w-3.5 text-emerald-400" />
                  Daftar Pemain &amp; Role Khusus ({state?.assignments.length ?? 0})
                </h3>
                <p className="text-[11px] text-[#9CA3AF] mt-0.5">
                  Pemain yang tidak ada di daftar ini otomatis menggunakan role <strong>Survival</strong> biasa. Untuk pemain HP Bedrock tambahkan prefix{' '}
                  <code className="font-mono text-[#E5E7EB]">
                    {server.instance.crossplay.floodgatePrefix}
                  </code>
                  .
                </p>
              </div>
            </div>

            {/* Assign Form */}
            <div className="flex flex-wrap items-center gap-2">
              <input
                value={playerName}
                onChange={(e) => setPlayerName(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') void handleAssignPlayer();
                }}
                placeholder="Username Minecraft (Java / TLauncher / .Bedrock)..."
                className="input-field flex-1 min-w-[200px] text-xs font-mono"
              />
              <select
                value={assignRoleId}
                onChange={(e) => setAssignRoleId(e.target.value)}
                className="input-field text-xs min-w-[140px]"
              >
                {(state?.roles ?? []).map((r) => (
                  <option key={r.id} value={r.id}>
                    {r.name}
                  </option>
                ))}
              </select>
              <Button
                variant="emerald"
                size="sm"
                disabled={!playerName.trim() || !assignRoleId || busyAction !== null}
                icon={<UserPlus className="h-3.5 w-3.5" />}
                onClick={() => void handleAssignPlayer()}
              >
                Tetapkan Role
              </Button>
            </div>

            {/* Quick pick from currently online players */}
            {onlinePlayers.length > 0 && (
              <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                <span className="text-[#6B7280]">Sedang online:</span>
                {onlinePlayers.map((p) => (
                  <button
                    key={p.username}
                    type="button"
                    onClick={() => setPlayerName(p.username)}
                    className="px-2 py-0.5 rounded bg-[#0E1014] hover:bg-white/[0.08] border border-white/[0.08] font-mono text-[#E5E7EB] cursor-pointer transition-colors"
                  >
                    + {p.username}
                  </button>
                ))}
              </div>
            )}

            {/* Assigned players list */}
            {(state?.assignments.length ?? 0) === 0 ? (
              <div className="py-6 text-center text-xs text-[#6B7280] border border-dashed border-white/[0.08] rounded-lg">
                Belum ada Owner atau Admin yang ditetapkan. Tambahkan username Anda di atas sebagai{' '}
                <span className="text-amber-400 font-medium">Owner</span>.
              </div>
            ) : (
              <div className="divide-y divide-white/[0.06] border border-white/[0.07] rounded-lg overflow-hidden">
                {(state?.assignments ?? []).map((item) => (
                  <div
                    key={item.username}
                    className="px-3.5 py-2.5 bg-[#0F1116] flex flex-wrap items-center justify-between gap-3"
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <Shield
                        className="h-3.5 w-3.5 shrink-0"
                        style={{ color: item.roleColor }}
                      />
                      <span className="text-xs font-mono font-medium text-[#F3F4F6] truncate">
                        {item.username}
                      </span>
                      <span
                        className="px-2 py-0.5 rounded text-[10.5px] font-medium border"
                        style={{
                          color: item.roleColor,
                          borderColor: `${item.roleColor}40`,
                          backgroundColor: `${item.roleColor}15`,
                        }}
                      >
                        {item.roleName}
                      </span>
                    </div>

                    <div className="flex items-center gap-2">
                      <select
                        value={item.roleId}
                        onChange={(e) => void handleAssignPlayer(item.username, e.target.value)}
                        className="input-field py-1 text-xs"
                        aria-label={`Ubah role untuk ${item.username}`}
                      >
                        {(state?.roles ?? []).map((r) => (
                          <option key={r.id} value={r.id}>
                            {r.name}
                          </option>
                        ))}
                      </select>
                      <Button
                        variant="ghost"
                        size="xs"
                        disabled={busyAction === `rm-${item.username}`}
                        icon={<Trash2 className="h-3.5 w-3.5 text-rose-400" />}
                        onClick={() => void handleRemoveAssignment(item.username)}
                        title="Kembalikan ke Survival biasa"
                      />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </>
      )}
    </section>
  );
}
