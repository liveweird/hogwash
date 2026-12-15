// The retro SFX synthesizer: every cue is generated with the Web Audio API —
// no samples, no assets, just oscillators and a noise buffer.
//
// Browsers only allow an AudioContext after a user gesture, so the context is
// created lazily on the first [`Sfx.play`] that follows a click/keypress.

/// The sounds the game cues.
export type SfxName = 'dig' | 'gem' | 'explode' | 'thud' | 'unlock' | 'win' | 'lose';

/// The localStorage key the mute preference survives sessions under.
const MUTE_STORAGE_KEY = 'hogwash:muted';

/// Reads the stored mute preference. Storage is optional (private windows,
/// sandboxed frames): absence simply means "not muted".
function storedMute(): boolean {
  try {
    return typeof localStorage !== 'undefined' && localStorage.getItem(MUTE_STORAGE_KEY) === '1';
  } catch {
    return false;
  }
}

/// Writes the mute preference, if storage is available at all.
function storeMute(muted: boolean): void {
  try {
    if (typeof localStorage !== 'undefined') {
      localStorage.setItem(MUTE_STORAGE_KEY, muted ? '1' : '0');
    }
  } catch {
    // Storage unavailable: the preference just won't survive this session.
  }
}

/// A tiny synthesizer for the game's sound effects.
export class Sfx {
  private context: AudioContext | null = null;
  private master: GainNode | null = null;
  private noise: AudioBuffer | null = null;
  private muted: boolean;

  /// The synth, starting muted when the stored preference says so.
  constructor() {
    this.muted = storedMute();
  }

  /// Whether the synth is muted.
  isMuted(): boolean {
    return this.muted;
  }

  /// Mutes (or unmutes) the synth, persisting the preference.
  setMuted(muted: boolean): void {
    this.muted = muted;
    storeMute(muted);
    if (this.master !== null) {
      this.master.gain.value = muted ? 0 : 1;
    }
  }

  /// Plays a cue. Creates the audio context on first use (must follow a user
  /// gesture); silently does nothing when muted or unavailable.
  play(name: SfxName): void {
    if (this.muted) {
      return;
    }
    const context = this.ensure();
    if (context === null) {
      return;
    }
    switch (name) {
      case 'dig':
        this.playDig(context);
        break;
      case 'gem':
        this.playGem(context);
        break;
      case 'explode':
        this.playExplode(context);
        break;
      case 'thud':
        this.playThud(context);
        break;
      case 'unlock':
        this.playArpeggio(context, [523.25, 659.25, 783.99], 0.09, 'triangle', 0.16);
        break;
      case 'win':
        this.playArpeggio(context, [523.25, 659.25, 783.99, 1046.5], 0.12, 'triangle', 0.18);
        break;
      case 'lose':
        this.playArpeggio(context, [392.0, 311.13, 233.08, 174.61], 0.16, 'sawtooth', 0.1);
        break;
    }
  }

  /// Creates the audio context (and the shared noise buffer) on first use.
  private ensure(): AudioContext | null {
    if (this.context !== null) {
      return this.context;
    }
    if (typeof window === 'undefined' || typeof AudioContext === 'undefined') {
      return null;
    }
    try {
      this.context = new AudioContext();
    } catch {
      return null;
    }
    this.master = this.context.createGain();
    this.master.gain.value = this.muted ? 0 : 1;
    this.master.connect(this.context.destination);
    // One second of white noise, reused by every noise-based cue.
    const buffer = this.context.createBuffer(1, this.context.sampleRate, this.context.sampleRate);
    const data = buffer.getChannelData(0);
    for (let i = 0; i < data.length; i += 1) {
      data[i] = Math.random() * 2 - 1;
    }
    this.noise = buffer;
    return this.context;
  }

  /// A filtered noise burst: digging dirt.
  private playDig(context: AudioContext): void {
    if (this.noise === null || this.master === null) {
      return;
    }
    const now = context.currentTime;
    const source = context.createBufferSource();
    source.buffer = this.noise;
    const filter = context.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.value = 700;
    const gain = context.createGain();
    gain.gain.setValueAtTime(0.25, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.09);
    source.connect(filter).connect(gain).connect(this.master);
    source.start(now);
    source.stop(now + 0.1);
  }

  /// A rising two-note blip: collecting a gem.
  private playGem(context: AudioContext): void {
    if (this.master === null) {
      return;
    }
    this.tone(context, 880.0, context.currentTime, 0.07, 'square', 0.14);
    this.tone(context, 1318.51, context.currentTime + 0.07, 0.09, 'square', 0.14);
  }

  /// A noise-and-sine collapse: a 3x3 explosion.
  private playExplode(context: AudioContext): void {
    if (this.noise === null || this.master === null) {
      return;
    }
    const now = context.currentTime;
    const source = context.createBufferSource();
    source.buffer = this.noise;
    const filter = context.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.setValueAtTime(1800, now);
    filter.frequency.exponentialRampToValueAtTime(150, now + 0.35);
    const gain = context.createGain();
    gain.gain.setValueAtTime(0.4, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.35);
    source.connect(filter).connect(gain).connect(this.master);
    source.start(now);
    source.stop(now + 0.4);
    this.tone(context, 120.0, now, 0.35, 'sine', 0.3, 45.0);
  }

  /// A short low thump: a rock landing (physics.md §2.2 — the landing SFX).
  private playThud(context: AudioContext): void {
    if (this.noise === null || this.master === null) {
      return;
    }
    const now = context.currentTime;
    const source = context.createBufferSource();
    source.buffer = this.noise;
    const filter = context.createBiquadFilter();
    filter.type = 'lowpass';
    filter.frequency.value = 300;
    const gain = context.createGain();
    gain.gain.setValueAtTime(0.2, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + 0.08);
    source.connect(filter).connect(gain).connect(this.master);
    source.start(now);
    source.stop(now + 0.09);
    this.tone(context, 90.0, now, 0.09, 'sine', 0.22, 55.0);
  }

  /// A staggered sequence of notes.
  private playArpeggio(
    context: AudioContext,
    frequencies: readonly number[],
    step: number,
    type: OscillatorType,
    gainValue: number,
  ): void {
    frequencies.forEach((frequency, index) => {
      this.tone(context, frequency, context.currentTime + index * step, step * 1.6, type, gainValue);
    });
  }

  /// One oscillator note with an exponential decay (optionally gliding to
  /// `endFrequency`).
  private tone(
    context: AudioContext,
    frequency: number,
    start: number,
    duration: number,
    type: OscillatorType,
    gainValue: number,
    endFrequency?: number,
  ): void {
    if (this.master === null) {
      return;
    }
    const oscillator = context.createOscillator();
    oscillator.type = type;
    oscillator.frequency.setValueAtTime(frequency, start);
    if (endFrequency !== undefined) {
      oscillator.frequency.exponentialRampToValueAtTime(endFrequency, start + duration);
    }
    const gain = context.createGain();
    gain.gain.setValueAtTime(gainValue, start);
    gain.gain.exponentialRampToValueAtTime(0.001, start + duration);
    oscillator.connect(gain).connect(this.master);
    oscillator.start(start);
    oscillator.stop(start + duration + 0.02);
  }
}