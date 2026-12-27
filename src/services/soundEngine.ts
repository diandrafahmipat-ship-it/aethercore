/**
 * Procedural soothing interface audio engine for AetherCore.
 * Uses pure Web Audio API synthesis (soft kalimba/marimba sine + lowpass filters)
 * with zero external audio assets and safe no-op fallback in headless/test environments.
 */

const SOUND_ENABLED_KEY = 'aethercore_sound_enabled_v1';
const SOUND_VOLUME_KEY = 'aethercore_sound_volume_v1';

type AudioListener = () => void;

interface AmbientNodes {
  master: GainNode;
  oscillators: OscillatorNode[];
  lfo: OscillatorNode;
}

class SoothingSoundEngine {
  private ctx: AudioContext | null = null;
  private enabled = true;
  private volume = 0.32;
  private ambientActive = false;
  private ambientNodes: AmbientNodes | null = null;
  private listeners = new Set<AudioListener>();

  constructor() {
    this.loadPreferences();
  }

  private loadPreferences(): void {
    try {
      if (typeof window === 'undefined' || !window.localStorage) return;
      const savedEnabled = window.localStorage.getItem(SOUND_ENABLED_KEY);
      if (savedEnabled === 'false') this.enabled = false;
      const savedVol = window.localStorage.getItem(SOUND_VOLUME_KEY);
      if (savedVol !== null) {
        const parsed = Number(savedVol);
        if (Number.isFinite(parsed) && parsed >= 0 && parsed <= 1) {
          this.volume = parsed;
        }
      }
    } catch {
      // Ignore storage access errors
    }
  }

  private notify(): void {
    this.listeners.forEach((fn) => fn());
  }

  public subscribe(listener: AudioListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  public isEnabled(): boolean {
    return this.enabled;
  }

  public setEnabled(next: boolean): void {
    this.enabled = next;
    try {
      window.localStorage?.setItem(SOUND_ENABLED_KEY, String(next));
    } catch {
      // Ignore
    }
    if (!next && this.ambientActive) {
      this.setAmbientEnabled(false);
    }
    this.notify();
  }

  public getVolume(): number {
    return this.volume;
  }

  public setVolume(vol: number): void {
    const clamped = Math.max(0, Math.min(1, vol));
    this.volume = clamped;
    try {
      window.localStorage?.setItem(SOUND_VOLUME_KEY, String(clamped));
    } catch {
      // Ignore
    }
    if (this.ambientNodes && this.ctx) {
      this.ambientNodes.master.gain.setTargetAtTime(
        clamped * 0.09,
        this.ctx.currentTime,
        0.25,
      );
    }
    this.notify();
  }

  public isAmbientEnabled(): boolean {
    return this.ambientActive;
  }

  private ensureContext(): AudioContext | null {
    if (typeof window === 'undefined') return null;
    const AudioCtx =
      window.AudioContext ??
      (window as unknown as { webkitAudioContext?: typeof AudioContext })
        .webkitAudioContext;
    if (!AudioCtx) return null;

    if (!this.ctx) {
      try {
        this.ctx = new AudioCtx();
      } catch {
        return null;
      }
    }
    if (this.ctx.state === 'suspended') {
      void this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  private playTone(
    freq: number,
    durationSec: number,
    delaySec = 0,
    gainScale = 0.25,
    type: OscillatorType = 'sine',
    freqEnd?: number,
  ): void {
    if (!this.enabled || this.volume <= 0.001) return;
    const ctx = this.ensureContext();
    if (!ctx) return;

    try {
      const now = ctx.currentTime + delaySec;
      const osc = ctx.createOscillator();
      const filter = ctx.createBiquadFilter();
      const gain = ctx.createGain();

      osc.type = type;
      osc.frequency.setValueAtTime(freq, now);
      if (freqEnd !== undefined) {
        osc.frequency.exponentialRampToValueAtTime(
          Math.max(20, freqEnd),
          now + durationSec,
        );
      }

      filter.type = 'lowpass';
      filter.frequency.setValueAtTime(2100, now);
      filter.Q.setValueAtTime(0.7, now);

      const peak = Math.max(0.0002, this.volume * gainScale);
      gain.gain.setValueAtTime(0.0001, now);
      gain.gain.linearRampToValueAtTime(peak, now + 0.012);
      gain.gain.exponentialRampToValueAtTime(0.0001, now + durationSec);

      osc.connect(filter);
      filter.connect(gain);
      gain.connect(ctx.destination);

      osc.start(now);
      osc.stop(now + durationSec + 0.02);
    } catch {
      // Never block UI if audio subsystem is unavailable
    }
  }

  /** Soft warm kalimba tap for buttons and selections. */
  public playClick(): void {
    this.playTone(466.16, 0.065, 0, 0.16, 'sine', 415.3);
  }

  /** Gentle airy chime for workspace tab navigation. */
  public playTabSwitch(): void {
    this.playTone(587.33, 0.12, 0, 0.14, 'sine', 659.25);
  }

  /** Ascending / descending soft kalimba two-note for switches & toggles. */
  public playToggle(on: boolean): void {
    if (on) {
      this.playTone(523.25, 0.09, 0, 0.16, 'sine');
      this.playTone(659.25, 0.14, 0.045, 0.18, 'sine');
    } else {
      this.playTone(587.33, 0.09, 0, 0.14, 'sine');
      this.playTone(440.0, 0.13, 0.045, 0.14, 'sine');
    }
  }

  /** Crisp water-drop chime for clipboard copy confirmation. */
  public playCopy(): void {
    this.playTone(783.99, 0.09, 0, 0.16, 'sine');
    this.playTone(1046.5, 0.18, 0.04, 0.18, 'sine');
  }

  /** Serene major-9th rising chord when starting a server. */
  public playStart(): void {
    const notes = [261.63, 329.63, 392.0, 493.88, 587.33];
    notes.forEach((f, idx) => {
      this.playTone(f, 0.42, idx * 0.055, 0.14, 'sine');
    });
  }

  /** Calming harp arpeggio for completed actions & server online readiness. */
  public playSuccess(): void {
    const notes = [392.0, 493.88, 587.33, 783.99];
    notes.forEach((f, idx) => {
      this.playTone(f, 0.34, idx * 0.05, 0.15, 'sine');
    });
  }

  /** Soft muted low marimba double-thud for warnings/errors (never harsh). */
  public playError(): void {
    this.playTone(220.0, 0.16, 0, 0.18, 'triangle', 196.0);
    this.playTone(174.61, 0.24, 0.11, 0.16, 'triangle', 164.81);
  }

  /** Optional calming Cmaj9 ambient pad for long studio sessions. */
  public setAmbientEnabled(next: boolean): void {
    if (next === this.ambientActive) return;
    if (next) {
      if (!this.enabled) {
        this.enabled = true;
        try {
          window.localStorage?.setItem(SOUND_ENABLED_KEY, 'true');
        } catch {
          // ignore
        }
      }
      const ctx = this.ensureContext();
      if (!ctx) return;

      try {
        const now = ctx.currentTime;
        const master = ctx.createGain();
        const filter = ctx.createBiquadFilter();
        filter.type = 'lowpass';
        filter.frequency.setValueAtTime(520, now);
        filter.Q.setValueAtTime(0.6, now);

        // Slow breathing LFO modulating filter warmth
        const lfo = ctx.createOscillator();
        const lfoGain = ctx.createGain();
        lfo.type = 'sine';
        lfo.frequency.setValueAtTime(0.09, now);
        lfoGain.gain.setValueAtTime(160, now);
        lfo.connect(lfoGain);
        lfoGain.connect(filter.frequency);
        lfo.start(now);

        master.gain.setValueAtTime(0.0001, now);
        master.gain.linearRampToValueAtTime(Math.max(0.005, this.volume * 0.09), now + 1.4);

        // Warm Cmaj9 pad voices (C3, G3, B3, D4)
        const freqs = [130.81, 196.0, 246.94, 293.66];
        const oscillators: OscillatorNode[] = [];
        for (const f of freqs) {
          const osc = ctx.createOscillator();
          const voiceGain = ctx.createGain();
          osc.type = 'sine';
          osc.frequency.setValueAtTime(f, now);
          voiceGain.gain.setValueAtTime(0.24, now);
          osc.connect(voiceGain);
          voiceGain.connect(filter);
          osc.start(now);
          oscillators.push(osc);
        }

        filter.connect(master);
        master.connect(ctx.destination);

        this.ambientNodes = { master, oscillators, lfo };
        this.ambientActive = true;
      } catch {
        this.ambientActive = false;
      }
    } else {
      const nodes = this.ambientNodes;
      const ctx = this.ctx;
      this.ambientNodes = null;
      this.ambientActive = false;
      if (nodes && ctx) {
        try {
          const now = ctx.currentTime;
          nodes.master.gain.cancelScheduledValues(now);
          nodes.master.gain.setValueAtTime(nodes.master.gain.value, now);
          nodes.master.gain.linearRampToValueAtTime(0.0001, now + 0.6);
          window.setTimeout(() => {
            nodes.oscillators.forEach((o) => {
              try {
                o.stop();
              } catch {
                // ignore
              }
            });
            try {
              nodes.lfo.stop();
            } catch {
              // ignore
            }
          }, 700);
        } catch {
          // ignore
        }
      }
    }
    this.notify();
  }
}

export const soundEngine = new SoothingSoundEngine();
