import { useEffect, useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import {
  Archive,
  ChevronLeft,
  ChevronRight,
  Compass,
  FastForward,
  Globe,
  Layers,
  Plus,
  Rocket,
  ShieldCheck,
  SkipForward,
  Sparkles,
  Wifi,
  X,
} from 'lucide-react';
import { useStudioStore } from '../stores/useStudioStore';
import { Button } from './Button';

interface TourStep {
  id: string;
  badge: string;
  title: string;
  subtitle: string;
  description: string;
  highlights: string[];
  targetSelector?: string;
  icon: typeof Sparkles;
}

const TOUR_STEPS: TourStep[] = [
  {
    id: 'welcome',
    badge: 'Pengenalan',
    title: 'Selamat Datang di AetherCore Studio',
    subtitle: 'Studio server Minecraft 24/7 lintas platform & lintas perangkat.',
    description:
      'AetherCore dirancang agar pemain HP (Bedrock), PC/Laptop (Java & Bedrock), dan klien Rust/pihak ketiga (seperti Horizon) dapat bermain bersama di 1 dunia yang sama tanpa repot setting jaringan.',
    highlights: [
      'Mendukung Paper, Purpur, Folia, Spigot, Fabric, Forge, NeoForge & Vanilla',
      'Deteksi Java lokal & auto-download Eclipse Temurin JDK 21/22',
      'Antarmuka ringan native Rust + Tauri agar RAM laptop fokus ke server',
    ],
    icon: Sparkles,
  },
  {
    id: 'create-server',
    badge: 'Sidebar & Wizard',
    title: 'Buat & Kelola Banyak Server (+ New)',
    subtitle: 'Mulai dari tombol + New di kiri atas dalam 3 langkah singkat.',
    description:
      'Klik tombol + New untuk membuka Wizard 3 Langkah: pilih Engine & Versi Minecraft, aktifkan preset Universal Cross-Play (GeyserMC + Floodgate + ViaVersion + SkinsRestorer + Chunky), lalu sesuaikan alokasi RAM aman untuk laptop kamu.',
    highlights: [
      'Indikator dot hidup (Online / Starting / Offline) untuk setiap server',
      'Duplikasi & hapus server langsung dari sidebar saat server offline',
      'GeyserMC & Floodgate disinkronkan otomatis tanpa edit YAML manual',
    ],
    targetSelector: '[data-tour="sidebar-new"]',
    icon: Plus,
  },
  {
    id: 'network-tunnel',
    badge: 'Koneksi Publik Tanpa VPN',
    title: 'Bagikan Server ke Teman Tanpa Hamachi / ZeroTier',
    subtitle: 'Tunnel Playit.gg (TCP + UDP), Auto-UPnP, atau Custom Relay.',
    description:
      'Di tab Overview & Network, AetherCore menyediakan Connection Share Card yang memisahkan alamat Java/Rust dan Bedrock (UDP Port). Saat pertama kali menyalakan Playit.gg, cukup klik tombol amber Open Claim Link di dashboard untuk menautkan akun gratis kamu.',
    highlights: [
      'Menembus CGNAT ISP rumahan tanpa setting router (Playit.gg)',
      'Teman di HP maupun PC tidak perlu instal VPN apa pun',
      'Live Player Manager otomatis menandai pemain Bedrock vs Java/Custom',
    ],
    icon: Wifi,
  },
  {
    id: 'console-chunks',
    badge: 'Performa & Render Jarak Jauh',
    title: 'Render Map Mulus di Koordinat Berjauhan (A & B)',
    subtitle: 'Generational ZGC, split View/Simulation Distance & Chunky Pre-Gen.',
    description:
      'Agar pemain di Koordinat A dan pemain jauh di Koordinat B tetap 20 TPS tanpa lag chunk, gunakan bar Chunky World Pre-Generator di tab Overview & Console untuk me-render radius world lebih dulu serta pantau log konsol secara real-time.',
    highlights: [
      'Console virtualized anti-freeze + filter INFO/WARN/ERROR + riwayat panah atas/bawah',
      'Kontrol terpisah View Distance (visual) & Simulation Distance (tick)',
      'Preset Generational ZGC (Java 21+) untuk jeda GC sub-milidetik',
    ],
    icon: Compass,
  },
  {
    id: 'mods-staging',
    badge: 'Live Operations',
    title: 'Pasang Mod & Plugin Saat Server Sedang Berjalan',
    subtitle: 'Browser Modrinth & Hangar + Smart Hot-Staging anti-korup.',
    description:
      'Di tab Mods & Plugins, kamu tetap bisa mencari & memasang plugin/mod (atau upload file .jar lokal & 1-klik BlueMap / Squaremap / Distant Horizons) walaupun server sedang online. File baru masuk ke Staging Queue aman lalu otomatis diterapkan saat klik Apply on Safe Restart.',
    highlights: [
      'Filter otomatis sesuai Engine & versi Minecraft server kamu',
      'Deteksi dependensi wajib Modrinth secara otomatis',
      'Toggle Enable/Disable (.jar ↔ .jar.disabled) tanpa menghapus file',
    ],
    icon: Layers,
  },
  {
    id: 'worlds-backups',
    badge: 'Dunia & Auto-Backup',
    title: 'World Manager & Atomic Hot-Backup + Google Drive',
    subtitle: 'Anti chunk-corrupt dengan protokol save-off → save-all flush → save-on.',
    description:
      'Kelola banyak world, impor/ekspor .zip, atau reset Nether/End secara terpisah di tab Worlds. Di tab Backups & Drive, jalankan backup lokal Zstd super cepat (default tanpa login) atau sambungkan Google Drive (OAuth 2.0 PKCE + resumable upload) untuk cadangan cloud otomatis.',
    highlights: [
      'Drop guard menjamin save-on selalu aktif kembali walau backup gagal',
      '1-Click Restore otomatis membuat safety snapshot terlebih dahulu',
      'Retention policy otomatis menjaga kapasitas disk laptop tetap lega',
    ],
    icon: Archive,
  },
  {
    id: 'reliability-247',
    badge: 'Keandalan 24/7',
    title: 'Proteksi Laptop 24/7 & Siap Digunakan!',
    subtitle: 'Watchdog crash recovery, OS Anti-Sleep, Thermal Guard & System Tray.',
    description:
      'Footer kiri bawah memantau CPU, RAM, suhu prosesor (Thermal Guard >85°C), dan status Java 21 secara real-time. Saat jendela ditutup, AetherCore tetap berjalan senyap di System Tray agar server 24/7 tidak terputus.',
    highlights: [
      'Watchdog otomatis me-restart server jika JVM crash + menyimpan crash report',
      'Opsi Scheduled Maintenance Restart lengkap dengan hitung mundur di dalam game',
      'Kamu bisa memutar ulang panduan ini kapan saja lewat tombol "? Tour" di kiri bawah',
    ],
    targetSelector: '[data-tour="sidebar-telemetry"]',
    icon: ShieldCheck,
  },
];

export function OnboardingTour() {
  const open = useStudioStore((s) => s.tourOpen);
  const completeTour = useStudioStore((s) => s.completeTour);
  const setWizardOpen = useStudioStore((s) => s.setWizardOpen);
  const serversCount = useStudioStore((s) => s.servers.length);

  const [stepIdx, setStepIdx] = useState(0);
  const [highlightRect, setHighlightRect] = useState<DOMRect | null>(null);

  const currentStep = TOUR_STEPS[stepIdx] ?? TOUR_STEPS[0]!;
  const isFirst = stepIdx === 0;
  const isLast = stepIdx === TOUR_STEPS.length - 1;
  const Icon = currentStep.icon;

  // Reset to step 0 each time tour opens
  useEffect(() => {
    if (open) {
      setStepIdx(0);
    }
  }, [open]);

  // Measure optional spotlight target element cleanly
  useEffect(() => {
    if (!open || !currentStep.targetSelector) {
      setHighlightRect(null);
      return;
    }
    const updateRect = () => {
      const el = document.querySelector(currentStep.targetSelector!);
      if (el) {
        setHighlightRect(el.getBoundingClientRect());
      } else {
        setHighlightRect(null);
      }
    };
    updateRect();
    window.addEventListener('resize', updateRect);
    return () => window.removeEventListener('resize', updateRect);
  }, [open, currentStep.targetSelector]);

  // Keyboard shortcuts: Escape skips full tour, arrows navigate
  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        completeTour();
      } else if (e.key === 'ArrowRight') {
        if (stepIdx < TOUR_STEPS.length - 1) setStepIdx((i) => i + 1);
      } else if (e.key === 'ArrowLeft') {
        if (stepIdx > 0) setStepIdx((i) => i - 1);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [open, stepIdx, completeTour]);

  const handleSkipStep = () => {
    if (isLast) {
      completeTour();
    } else {
      setStepIdx((i) => Math.min(i + 1, TOUR_STEPS.length - 1));
    }
  };

  const handleSkipFullTour = () => {
    completeTour();
  };

  const handleFinish = () => {
    completeTour();
    if (serversCount === 0) {
      setWizardOpen(true);
    }
  };

  const progressPct = ((stepIdx + 1) / TOUR_STEPS.length) * 100;

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.16 }}
          className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/72 backdrop-blur-xs"
          role="dialog"
          aria-modal="true"
          aria-label="AetherCore Interactive Tour"
        >
          {/* Optional Subtle Spotlight Frame */}
          {highlightRect && (
            <div
              className="pointer-events-none fixed rounded-xl border-2 border-emerald-400/80 shadow-[0_0_0_9999px_rgba(0,0,0,0.45)] transition-all duration-200"
              style={{
                top: Math.max(4, highlightRect.top - 6),
                left: Math.max(4, highlightRect.left - 6),
                width: highlightRect.width + 12,
                height: highlightRect.height + 12,
              }}
            />
          )}

          {/* Tour Modal Card */}
          <motion.div
            key={currentStep.id}
            initial={{ opacity: 0, y: 10, scale: 0.985 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: -6, scale: 0.985 }}
            transition={{ duration: 0.16 }}
            className="relative z-10 w-full max-w-xl bg-[#14161B] border border-white/12 rounded-xl shadow-2xl overflow-hidden flex flex-col"
          >
            {/* Top Progress Strip */}
            <div className="h-1 w-full bg-white/[0.06]">
              <div
                className="h-full bg-emerald-500 transition-all duration-200"
                style={{ width: `${progressPct}%` }}
              />
            </div>

            {/* Header */}
            <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between gap-3">
              <div className="flex items-center gap-2.5 min-w-0">
                <div className="h-8 w-8 rounded-lg bg-[#1B1E25] border border-white/10 flex items-center justify-center shrink-0">
                  <Icon className="h-4 w-4 text-emerald-400" />
                </div>
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-[10.5px] font-mono uppercase tracking-wider text-emerald-400">
                      Tutorial {stepIdx + 1} / {TOUR_STEPS.length}
                    </span>
                    <span className="text-white/20">•</span>
                    <span className="text-[11px] text-[#9CA3AF] truncate">
                      {currentStep.badge}
                    </span>
                  </div>
                  <h2 className="text-[15px] font-semibold text-[#F3F4F6] truncate mt-0.5">
                    {currentStep.title}
                  </h2>
                </div>
              </div>

              <div className="flex items-center gap-1.5 shrink-0">
                <Button
                  variant="ghost"
                  size="xs"
                  icon={<FastForward className="h-3.5 w-3.5" />}
                  onClick={handleSkipFullTour}
                  title="Lewati seluruh tutorial"
                >
                  Skip Semua
                </Button>
                <button
                  type="button"
                  onClick={handleSkipFullTour}
                  className="p-1.5 rounded-lg text-zinc-500 hover:text-zinc-200 hover:bg-white/[0.06] cursor-pointer"
                  aria-label="Tutup tutorial"
                >
                  <X className="h-4 w-4" />
                </button>
              </div>
            </div>

            {/* Body */}
            <div className="p-5 space-y-4">
              <div className="space-y-1.5">
                <div className="text-xs font-medium text-[#E5E7EB]">
                  {currentStep.subtitle}
                </div>
                <p className="text-[13px] text-[#9CA3AF] leading-relaxed">
                  {currentStep.description}
                </p>
              </div>

              <div className="panel-elevated p-3.5 space-y-2">
                {currentStep.highlights.map((item) => (
                  <div
                    key={item}
                    className="flex items-start gap-2.5 text-xs text-[#D1D5DB] leading-relaxed"
                  >
                    <Globe className="h-3.5 w-3.5 text-emerald-400 shrink-0 mt-0.5" />
                    <span>{item}</span>
                  </div>
                ))}
              </div>

              {/* Interactive Step Indicator Dots */}
              <div className="flex items-center justify-center gap-1.5 pt-1">
                {TOUR_STEPS.map((s, idx) => (
                  <button
                    key={s.id}
                    type="button"
                    onClick={() => setStepIdx(idx)}
                    aria-label={`Langkah ${idx + 1}: ${s.title}`}
                    className={`h-1.5 rounded-full transition-all cursor-pointer ${
                      idx === stepIdx
                        ? 'w-6 bg-emerald-400'
                        : idx < stepIdx
                          ? 'w-2 bg-emerald-500/45 hover:bg-emerald-400/70'
                          : 'w-2 bg-white/15 hover:bg-white/30'
                    }`}
                  />
                ))}
              </div>
            </div>

            {/* Footer Actions */}
            <div className="px-5 py-3.5 bg-[#0F1116] border-t border-white/[0.07] flex flex-wrap items-center justify-between gap-2">
              <Button
                variant="ghost"
                size="sm"
                onClick={handleSkipFullTour}
                icon={<FastForward className="h-3.5 w-3.5" />}
              >
                Skip Semua Tutorial
              </Button>

              <div className="flex items-center gap-2">
                {!isFirst && (
                  <Button
                    variant="secondary"
                    size="sm"
                    icon={<ChevronLeft className="h-3.5 w-3.5" />}
                    onClick={() => setStepIdx((i) => Math.max(0, i - 1))}
                  >
                    Kembali
                  </Button>
                )}

                {!isLast && (
                  <Button
                    variant="ghost"
                    size="sm"
                    icon={<SkipForward className="h-3.5 w-3.5" />}
                    onClick={handleSkipStep}
                  >
                    Skip Langkah Ini
                  </Button>
                )}

                {!isLast ? (
                  <Button
                    variant="primary"
                    size="sm"
                    onClick={() => setStepIdx((i) => i + 1)}
                  >
                    Lanjut
                    <ChevronRight className="h-3.5 w-3.5" />
                  </Button>
                ) : (
                  <Button
                    variant="emerald"
                    size="sm"
                    icon={<Rocket className="h-3.5 w-3.5" />}
                    onClick={handleFinish}
                  >
                    {serversCount === 0 ? 'Selesai & Buat Server' : 'Selesai Tour'}
                  </Button>
                )}
              </div>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
