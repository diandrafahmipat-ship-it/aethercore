import type { ReactNode } from 'react';

interface MetricCardProps {
  label: string;
  value: string;
  sublabel?: string;
  progressPct?: number;
  tone?: 'default' | 'emerald' | 'amber' | 'rose';
  icon?: ReactNode;
}

const TONE_VALUE: Record<NonNullable<MetricCardProps['tone']>, string> = {
  default: 'text-[#F3F4F6]',
  emerald: 'text-emerald-400',
  amber: 'text-amber-400',
  rose: 'text-rose-400',
};

const TONE_BAR: Record<NonNullable<MetricCardProps['tone']>, string> = {
  default: 'bg-zinc-400',
  emerald: 'bg-emerald-500',
  amber: 'bg-amber-500',
  rose: 'bg-rose-500',
};

export function MetricCard({
  label,
  value,
  sublabel,
  progressPct,
  tone = 'default',
  icon,
}: MetricCardProps) {
  const clamped =
    progressPct !== undefined ? Math.max(0, Math.min(100, progressPct)) : undefined;

  return (
    <div className="panel px-3.5 py-3 flex flex-col justify-between gap-2">
      <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-[#9CA3AF]">
        <span>{label}</span>
        {icon && <span className="text-[#6B7280]">{icon}</span>}
      </div>
      <div className="flex items-baseline justify-between gap-2">
        <span className={`text-lg font-semibold font-mono tabular-nums ${TONE_VALUE[tone]}`}>
          {value}
        </span>
        {sublabel && (
          <span className="text-[11px] text-[#9CA3AF] font-mono tabular-nums truncate">
            {sublabel}
          </span>
        )}
      </div>
      {clamped !== undefined && (
        <div className="h-1 w-full rounded-full bg-white/[0.06] overflow-hidden">
          <div
            className={`h-full rounded-full transition-all duration-300 ${TONE_BAR[tone]}`}
            style={{ width: `${clamped}%` }}
          />
        </div>
      )}
    </div>
  );
}
