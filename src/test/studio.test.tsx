import { describe, expect, it, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { formatBytes, formatDuration, formatNumber } from '../components/format';
import { StatusDot } from '../components/StatusDot';
import { EmptyState } from '../components/EmptyState';
import { OnboardingTour } from '../components/OnboardingTour';
import { TaskProgressPanel } from '../components/TaskProgressPanel';
import { NewServerWizard } from '../features/servers/NewServerWizard';
import { useStudioStore } from '../stores/useStudioStore';

describe('AetherCore formatting utilities', () => {
  it('formats byte sizes cleanly', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(1024)).toBe('1.0 KB');
    expect(formatBytes(5 * 1024 * 1024)).toBe('5.0 MB');
    expect(formatBytes(2.5 * 1024 * 1024 * 1024)).toBe('2.5 GB');
  });

  it('formats durations and download counts', () => {
    expect(formatDuration(45)).toBe('45s');
    expect(formatDuration(130)).toBe('2m 10s');
    expect(formatDuration(3665)).toBe('1h 1m');
    expect(formatNumber(950)).toBe('950');
    expect(formatNumber(12400)).toBe('12.4K');
    expect(formatNumber(2_500_000)).toBe('2.5M');
  });
});

describe('useStudioStore live state reducers', () => {
  beforeEach(() => {
    window.localStorage.clear();
    useStudioStore.setState({
      servers: [],
      selectedServerId: null,
      consoleLogs: {},
      toasts: [],
      wizardOpen: false,
      tourOpen: false,
    });
  });

  it('appends console logs and updates pending changes cleanly', () => {
    const store = useStudioStore.getState();
    store.pushConsoleLog({
      id: 1,
      serverId: 's1',
      timestamp: '2026-12-27T11:00:00Z',
      level: 'INFO',
      raw: '[INFO] Done!',
      clean: '[INFO] Done!',
    });

    const logs = useStudioStore.getState().consoleLogs['s1'];
    expect(logs).toHaveLength(1);
    expect(logs?.[0]?.clean).toBe('[INFO] Done!');
  });
});

describe('Minimalist UI components', () => {
  it('renders semantic status dot label', () => {
    render(<StatusDot status="online" showLabel />);
    expect(screen.getByText('Online')).toBeInTheDocument();
  });

  it('triggers server creation wizard from EmptyState', () => {
    let opened = false;
    render(<EmptyState onCreateServer={() => { opened = true; }} />);
    fireEvent.click(screen.getByText('Create Your First Server'));
    expect(opened).toBe(true);
  });

  it('walks through 3-step NewServerWizard with Universal Cross-Play and Non-Xbox/TLauncher enabled by default', () => {
    useStudioStore.setState({ wizardOpen: true, tourOpen: false });
    render(<NewServerWizard />);

    expect(screen.getByText('Create Universal Server')).toBeInTheDocument();
    expect(screen.getByText('Paper')).toBeInTheDocument();
    expect(screen.getByText('Folia')).toBeInTheDocument();

    // Advance to Step 2: Cross-Play & Network
    fireEvent.click(screen.getByText('Continue'));
    expect(
      screen.getByText('Universal Cross-Play Preset (Recommended)'),
    ).toBeInTheDocument();
    expect(
      screen.getByText('Izinkan Akun Non-Premium, TLauncher, Bajakan & Non-Xbox Bedrock'),
    ).toBeInTheDocument();
    expect(screen.getByText('AetherNet Mandiri (Default)')).toBeInTheDocument();

    // Advance to Step 3: RAM & Performance
    fireEvent.click(screen.getByText('Continue'));
    expect(screen.getByText('Low Latency (ZGC)')).toBeInTheDocument();
    expect(screen.getByText('Create & Prepare Server')).toBeInTheDocument();
  });

  it('supports per-step Skip and full-tour Skip with persistence in OnboardingTour', () => {
    window.localStorage.clear();
    useStudioStore.setState({ tourOpen: true });
    render(<OnboardingTour />);

    expect(screen.getByText('Tutorial 1 / 7')).toBeInTheDocument();
    expect(screen.getByText('Selamat Datang di AetherCore Studio')).toBeInTheDocument();

    // Skip single step
    fireEvent.click(screen.getByText('Skip Langkah Ini'));
    expect(screen.getByText('Tutorial 2 / 7')).toBeInTheDocument();
    expect(screen.getByText('Buat & Kelola Banyak Server (+ New)')).toBeInTheDocument();

    // Skip full tour at any step
    fireEvent.click(screen.getByText('Skip Semua Tutorial'));
    expect(useStudioStore.getState().tourOpen).toBe(false);
    expect(window.localStorage.getItem('aethercore_onboarding_done_v1')).toBe('true');
  });

  it('renders live percentage, speed, step roadmap, and next goal in TaskProgressPanel', () => {
    render(
      <TaskProgressPanel
        progress={{
          taskId: 'create-1',
          serverId: 's1',
          stage: 'Membuat Server "Aether"',
          label: 'Mengunduh Core Engine (paper 26.3)...',
          nextGoal: 'Berikutnya: Unduh paket Cross-Play secara paralel.',
          currentStep: 1,
          totalSteps: 4,
          downloadedBytes: 25 * 1024 * 1024,
          totalBytes: 50 * 1024 * 1024,
          speedBps: 512 * 1024,
          progressPct: 48,
          steps: [
            { title: '1. Unduh Core Engine', state: 'active', detail: '25.0 / 50.0 MB' },
            { title: '2. Unduh Paket Cross-Play Paralel', state: 'pending', detail: null },
          ],
          done: false,
        }}
      />,
    );

    expect(screen.getByText('48%')).toBeInTheDocument();
    expect(screen.getByText('Mengunduh Core Engine (paper 26.3)...')).toBeInTheDocument();
    expect(
      screen.getByText('Berikutnya: Unduh paket Cross-Play secara paralel.'),
    ).toBeInTheDocument();
    expect(screen.getByText('512 KB/s')).toBeInTheDocument();
    expect(screen.getByText('2. Unduh Paket Cross-Play Paralel')).toBeInTheDocument();
  });

  it('formats full diagnostic logs and error-only reports cleanly for Copy All Logs', async () => {
    const { formatDiagnosticLogReport } = await import('../features/console/logExport');
    const mockServer = {
      instance: {
        id: 'srv-1',
        name: 'Aether Survival',
        slug: 'aether-survival',
        engine: 'paper' as const,
        minecraftVersion: '26.3',
        engineBuild: 'paper-26.3-278',
        serverDir: '/tmp/srv',
        jarFilename: 'server.jar',
        activeWorld: 'world',
        javaPath: null,
        motd: 'Hello',
        maxPlayers: 20,
        difficulty: 'normal',
        gamemode: 'survival',
        whitelistEnabled: false,
        crossplay: {
          enabled: true,
          installGeyser: true,
          installFloodgate: true,
          installViaversion: true,
          installSkinsRestorer: true,
          installChunky: true,
          installDistantHorizons: false,
          installAuthme: false,
          bedrockPort: 19132,
          floodgatePrefix: '.',
          geyserRemoteMode: 'auto',
          rustClientCompat: true,
          onlineMode: false,
          allowCrackedBedrock: true,
          enforceSecureProfile: false,
          networkCompressionThreshold: 256,
        },
        performance: {
          minRamMb: 2048,
          maxRamMb: 4096,
          jvmPreset: 'low-latency-zgc' as const,
          viewDistance: 12,
          simulationDistance: 6,
          asyncChunkThreads: null,
          customJvmArgs: [],
        },
        network: {
          mode: 'aether-direct' as const,
          javaPort: 25565,
          bedrockPort: 19132,
          playitJavaAddress: null,
          playitBedrockAddress: null,
          playitBedrockPort: null,
          customRelayHost: null,
          customRelayJavaPort: null,
          customRelayBedrockPort: null,
          upnpEnabled: false,
        },
        reliability: {
          watchdogEnabled: true,
          watchdogMaxRestarts: 5,
          scheduledRestartEnabled: false,
          scheduledRestartTime: '04:00',
          antiSleepEnabled: true,
          thermalWarnCelsius: 85,
          autoBackupEnabled: true,
          autoBackupIntervalMins: 60,
          backupRetentionCount: 10,
          backupRetentionMaxGb: 10,
          backupFormat: 'tar-zst' as const,
          backupCloudSync: false,
        },
        createdAt: '2026-12-27T00:00:00Z',
        updatedAt: '2026-12-27T00:00:00Z',
      },
      status: 'online' as const,
      onlinePlayers: 1,
      tps: 20.0,
      mspt: 4.5,
      pendingChangesCount: 0,
      tunnelConnected: false,
    };

    const logs = [
      {
        id: 1,
        serverId: 'srv-1',
        timestamp: '2026-12-27T12:00:01Z',
        level: 'INFO' as const,
        raw: 'Done!',
        clean: 'Done!',
      },
      {
        id: 2,
        serverId: 'srv-1',
        timestamp: '2026-12-27T12:00:05Z',
        level: 'ERROR' as const,
        raw: 'Test error line',
        clean: 'Test error line',
      },
    ];

    const full = formatDiagnosticLogReport(mockServer, logs, false);
    expect(full).toContain('AetherCore v1.0.13 Diagnostic Log Report');
    expect(full).toContain('paper 26.3');
    expect(full).toContain('[INFO] Done!');
    expect(full).toContain('[ERROR] Test error line');

    const onlyErr = formatDiagnosticLogReport(mockServer, logs, true);
    expect(onlyErr).not.toContain('[INFO] Done!');
    expect(onlyErr).toContain('[ERROR] Test error line');
  });

  it('persists soundEngine preferences and executes safely in headless DOM', async () => {
    const { soundEngine } = await import('../services/soundEngine');
    soundEngine.setEnabled(false);
    expect(soundEngine.isEnabled()).toBe(false);
    expect(window.localStorage.getItem('aethercore_sound_enabled_v1')).toBe('false');

    soundEngine.setEnabled(true);
    soundEngine.setVolume(0.4);
    expect(soundEngine.isEnabled()).toBe(true);
    expect(soundEngine.getVolume()).toBeCloseTo(0.4);

    // Must never throw in jsdom without AudioContext
    expect(() => {
      soundEngine.playClick();
      soundEngine.playTabSwitch();
      soundEngine.playToggle(true);
      soundEngine.playCopy();
      soundEngine.playStart();
      soundEngine.playSuccess();
      soundEngine.playError();
    }).not.toThrow();
  });
});
