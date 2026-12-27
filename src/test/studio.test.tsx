import { describe, expect, it, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/react';
import { formatBytes, formatDuration, formatNumber } from '../components/format';
import { StatusDot } from '../components/StatusDot';
import { EmptyState } from '../components/EmptyState';
import { OnboardingTour } from '../components/OnboardingTour';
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

  it('walks through 3-step NewServerWizard with Universal Cross-Play enabled by default', () => {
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
    expect(screen.getByText('Playit.gg Tunnel')).toBeInTheDocument();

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
});
