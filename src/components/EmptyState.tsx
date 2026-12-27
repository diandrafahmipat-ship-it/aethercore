import { Cpu, Globe, HelpCircle, Plus, ShieldCheck } from 'lucide-react';
import { useStudioStore } from '../stores/useStudioStore';
import { Button } from './Button';

interface EmptyStateProps {
  onCreateServer: () => void;
}

export function EmptyState({ onCreateServer }: EmptyStateProps) {
  const setTourOpen = useStudioStore((s) => s.setTourOpen);

  return (
    <div className="flex-1 flex items-center justify-center p-8">
      <div className="max-w-lg w-full text-center space-y-6">
        <div className="mx-auto h-12 w-12 rounded-xl bg-[#14161B] border border-white/10 flex items-center justify-center">
          <div className="h-5 w-5 rounded-sm bg-emerald-500/90 rotate-45" />
        </div>
        <div className="space-y-2">
          <h1 className="text-xl font-semibold tracking-tight text-[#F3F4F6]">
            AetherCore Server Studio
          </h1>
          <p className="text-[13px] text-[#9CA3AF] leading-relaxed">
            Spin up a 24/7 ultra-low-latency Minecraft server in under a minute. Java,
            Bedrock (Mobile/PC), and Rust/custom clients join the exact same world with
            zero client-side VPN setup.
          </p>
        </div>

        <div className="grid grid-cols-3 gap-2.5 text-left">
          <div className="panel p-3 space-y-1.5">
            <Globe className="h-4 w-4 text-emerald-400" />
            <div className="text-xs font-medium text-[#F3F4F6]">Universal Cross-Play</div>
            <p className="text-[11px] text-[#9CA3AF]">
              Auto-configured GeyserMC, Floodgate, ViaVersion &amp; Playit.gg tunnel.
            </p>
          </div>
          <div className="panel p-3 space-y-1.5">
            <Cpu className="h-4 w-4 text-zinc-300" />
            <div className="text-xs font-medium text-[#F3F4F6]">Distant Chunk Ready</div>
            <p className="text-[11px] text-[#9CA3AF]">
              Generational ZGC, async chunk threads &amp; 1-click Chunky pre-gen.
            </p>
          </div>
          <div className="panel p-3 space-y-1.5">
            <ShieldCheck className="h-4 w-4 text-amber-400" />
            <div className="text-xs font-medium text-[#F3F4F6]">Atomic 24/7 Safety</div>
            <p className="text-[11px] text-[#9CA3AF]">
              Hot Zstd backups, Google Drive sync, crash watchdog &amp; anti-sleep.
            </p>
          </div>
        </div>

        <div className="flex items-center justify-center gap-2.5">
          <Button
            variant="primary"
            size="md"
            icon={<Plus className="h-4 w-4" />}
            onClick={onCreateServer}
          >
            Create Your First Server
          </Button>
          <Button
            variant="secondary"
            size="md"
            icon={<HelpCircle className="h-4 w-4" />}
            onClick={() => setTourOpen(true)}
          >
            Mulai Tour Panduan
          </Button>
        </div>
      </div>
    </div>
  );
}
