import type { ServerStatus } from '../services/types';

interface StatusDotProps {
  status: ServerStatus;
  showLabel?: boolean;
}

const STATUS_META: Record<ServerStatus, { dot: string; text: string; label: string }> = {
  online: {
    dot: 'bg-emerald-500',
    text: 'text-emerald-400',
    label: 'Online',
  },
  starting: {
    dot: 'bg-amber-500 animate-pulse',
    text: 'text-amber-400',
    label: 'Starting',
  },
  restarting: {
    dot: 'bg-amber-500 animate-pulse',
    text: 'text-amber-400',
    label: 'Restarting',
  },
  stopping: {
    dot: 'bg-amber-500',
    text: 'text-amber-400',
    label: 'Stopping',
  },
  crashed: {
    dot: 'bg-rose-500',
    text: 'text-rose-400',
    label: 'Crashed',
  },
  offline: {
    dot: 'bg-zinc-600',
    text: 'text-zinc-400',
    label: 'Offline',
  },
};

export function StatusDot({ status, showLabel = false }: StatusDotProps) {
  const meta = STATUS_META[status];
  return (
    <span className="inline-flex items-center gap-1.5">
      <span className={`h-2 w-2 rounded-full shrink-0 ${meta.dot}`} />
      {showLabel && (
        <span className={`text-xs font-medium ${meta.text}`}>{meta.label}</span>
      )}
    </span>
  );
}
