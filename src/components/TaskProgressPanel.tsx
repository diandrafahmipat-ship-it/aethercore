import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Circle,
  Gauge,
  Loader2,
} from 'lucide-react';
import { AnimatePresence, motion } from 'framer-motion';
import type { DownloadProgressEvent } from '../services/types';
import { useStudioStore } from '../stores/useStudioStore';
import { formatBytes, formatDuration } from './format';

interface TaskProgressPanelProps {
  progress: DownloadProgressEvent | null;
  fallbackTitle?: string;
  fallbackNextGoal?: string;
}

export function TaskProgressPanel({
  progress,
  fallbackTitle = 'Menyiapkan proses...',
  fallbackNextGoal = 'Menghubungi server resmi & memulai unduhan...',
}: TaskProgressPanelProps) {
  const pct = Math.max(0, Math.min(100, progress?.progressPct ?? 2));
  const speedBps = progress?.speedBps ?? 0;
  const dl = progress?.downloadedBytes ?? 0;
  const total = progress?.totalBytes ?? null;

  const etaSeconds =
    total && total > dl && speedBps > 0
      ? Math.max(1, Math.round((total - dl) / speedBps))
      : null;

  return (
    <div className="space-y-4">
      {/* Header + Percentage */}
      <div className="panel-elevated p-4 space-y-3">
        <div className="flex items-start justify-between gap-3">
          <div className="min-w-0">
            <div className="flex items-center gap-2 text-[11px] font-mono uppercase tracking-wider text-emerald-400">
              <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0" />
              <span>
                {progress
                  ? `Tahap ${progress.currentStep} / ${progress.totalSteps} — ${progress.stage}`
                  : 'Memulai Provisioning'}
              </span>
            </div>
            <div className="text-[14px] font-semibold text-[#F3F4F6] mt-1">
              {progress?.label ?? fallbackTitle}
            </div>
          </div>
          <div className="text-right shrink-0">
            <div className="text-2xl font-bold font-mono tabular-nums text-emerald-400 leading-none">
              {pct.toFixed(0)}%
            </div>
            {etaSeconds !== null && (
              <div className="text-[11px] font-mono tabular-nums text-[#9CA3AF] mt-1">
                ~{formatDuration(etaSeconds)} lagi
              </div>
            )}
          </div>
        </div>

        {/* Progress Bar */}
        <div className="h-2 w-full rounded-full bg-white/[0.07] overflow-hidden">
          <div
            className="h-full rounded-full bg-emerald-500 transition-all duration-200"
            style={{ width: `${pct}%` }}
          />
        </div>

        {/* Speed & Bytes Telemetry */}
        <div className="flex flex-wrap items-center justify-between gap-2 text-[11.5px] font-mono tabular-nums text-[#9CA3AF]">
          <span>
            {total && total > 0
              ? `${formatBytes(dl)} / ${formatBytes(total)}`
              : dl > 0
                ? `${formatBytes(dl)} terunduh`
                : 'Menyelaraskan komponen...'}
          </span>
          <span className="inline-flex items-center gap-1.5 text-[#D1D5DB]">
            <Gauge className="h-3.5 w-3.5 text-emerald-400" />
            {speedBps > 0 ? `${formatBytes(speedBps)}/s` : 'Menghubungkan...'}
          </span>
        </div>
      </div>

      {/* Explicit Next Goal Callout */}
      <div className="rounded-lg bg-emerald-500/[0.07] border border-emerald-500/20 px-3.5 py-2.5 flex items-start gap-2.5">
        <ArrowRight className="h-4 w-4 text-emerald-400 shrink-0 mt-0.5" />
        <div className="text-xs text-[#D1D5DB] leading-relaxed">
          <span className="font-semibold text-emerald-300 mr-1.5">Tujuan Berikutnya:</span>
          {progress?.nextGoal ?? fallbackNextGoal}
        </div>
      </div>

      {/* Step-by-Step Roadmap Checklist */}
      {progress && progress.steps.length > 0 && (
        <div className="panel p-3.5 space-y-2">
          <div className="text-[10.5px] font-mono uppercase tracking-wider text-[#6B7280]">
            Rincian Progres Sistem
          </div>
          <div className="space-y-1.5">
            {progress.steps.map((step) => (
              <div
                key={step.title}
                className={`flex items-center justify-between gap-3 px-2.5 py-2 rounded-md text-xs ${
                  step.state === 'active'
                    ? 'bg-[#1B1E25] border border-white/10 text-[#F3F4F6]'
                    : step.state === 'done'
                      ? 'text-[#D1D5DB]'
                      : 'text-[#6B7280]'
                }`}
              >
                <div className="flex items-center gap-2 min-w-0">
                  {step.state === 'done' && (
                    <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400 shrink-0" />
                  )}
                  {step.state === 'active' && (
                    <Loader2 className="h-3.5 w-3.5 text-emerald-400 animate-spin shrink-0" />
                  )}
                  {step.state === 'pending' && (
                    <Circle className="h-3.5 w-3.5 text-[#4B5563] shrink-0" />
                  )}
                  {step.state === 'warning' && (
                    <AlertTriangle className="h-3.5 w-3.5 text-amber-400 shrink-0" />
                  )}
                  <span className="truncate">{step.title}</span>
                </div>
                {step.detail && (
                  <span className="font-mono tabular-nums text-[11px] text-[#9CA3AF] shrink-0">
                    {step.detail}
                  </span>
                )}
              </div>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}

/// Floating activity tracker shown for all non-wizard background downloads (Java JRE, Playit.gg, Mods/Plugins).
export function GlobalProgressOverlay() {
  const activeDownload = useStudioStore((s) => s.activeDownload);
  const wizardOpen = useStudioStore((s) => s.wizardOpen);

  const visible = Boolean(activeDownload && !activeDownload.done && !wizardOpen);
  const dl = activeDownload?.downloadedBytes ?? 0;
  const total = activeDownload?.totalBytes ?? null;
  const speed = activeDownload?.speedBps ?? 0;
  const etaSeconds =
    total && total > dl && speed > 0 ? Math.max(1, Math.round((total - dl) / speed)) : null;

  return (
    <AnimatePresence>
      {visible && activeDownload && (
        <motion.div
          initial={{ opacity: 0, y: 12, scale: 0.98 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 8, scale: 0.98 }}
          transition={{ duration: 0.16 }}
          className="fixed bottom-4 left-[268px] z-40 w-[410px] bg-[#14161B] border border-white/12 rounded-xl p-3.5 shadow-2xl space-y-2.5"
        >
          <div className="flex items-center justify-between gap-2">
            <div className="flex items-center gap-2 min-w-0">
              <Loader2 className="h-3.5 w-3.5 text-emerald-400 animate-spin shrink-0" />
              <span className="text-xs font-semibold text-[#F3F4F6] truncate">
                {activeDownload.stage} ({activeDownload.currentStep}/{activeDownload.totalSteps})
              </span>
            </div>
            <span className="text-xs font-mono font-semibold tabular-nums text-emerald-400 shrink-0">
              {activeDownload.progressPct.toFixed(0)}%
            </span>
          </div>

          <div className="h-1.5 rounded-full bg-white/[0.07] overflow-hidden">
            <div
              className="h-full rounded-full bg-emerald-500 transition-all duration-200"
              style={{ width: `${Math.min(100, activeDownload.progressPct)}%` }}
            />
          </div>

          <div className="flex items-center justify-between gap-2 text-[11px] text-[#D1D5DB]">
            <span className="truncate">{activeDownload.label}</span>
            {speed > 0 && (
              <span className="font-mono tabular-nums text-emerald-300 shrink-0">
                {formatBytes(speed)}/s
              </span>
            )}
          </div>

          {(dl > 0 || etaSeconds !== null) && (
            <div className="flex items-center justify-between gap-2 text-[10.5px] font-mono tabular-nums text-[#9CA3AF]">
              <span>
                {total && total > 0
                  ? `${formatBytes(dl)} / ${formatBytes(total)}`
                  : `${formatBytes(dl)} terunduh`}
              </span>
              {etaSeconds !== null && <span>~{formatDuration(etaSeconds)} lagi</span>}
            </div>
          )}

          <div className="text-[11px] text-[#9CA3AF] bg-[#0E1014] border border-white/[0.06] rounded-md px-2.5 py-1.5 flex items-start gap-1.5">
            <ArrowRight className="h-3 w-3 text-emerald-400 shrink-0 mt-0.5" />
            <span className="line-clamp-2">{activeDownload.nextGoal}</span>
          </div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
