// Unit tests for the synth's mute preference: it survives sessions through
// localStorage, and its absence (private windows, node) is never fatal.

import { afterEach, describe, expect, it, vi } from 'vitest';

import { Sfx } from '../../src/audio';

/// A stand-in for localStorage backed by a Map.
function stubStorage(initial?: Record<string, string>): Map<string, string> {
  const store = new Map(Object.entries(initial ?? {}));
  vi.stubGlobal('localStorage', {
    getItem: (key: string) => store.get(key) ?? null,
    setItem: (key: string, value: string) => store.set(key, value),
  });
  return store;
}

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('Sfx mute preference', () => {
  it('starts unmuted when nothing is stored', () => {
    stubStorage();
    expect(new Sfx().isMuted()).toBe(false);
  });

  it('persists the mute preference and restores it', () => {
    const store = stubStorage();
    const sfx = new Sfx();
    sfx.setMuted(true);
    expect(store.get('hogwash:muted')).toBe('1');
    expect(new Sfx().isMuted()).toBe(true);

    sfx.setMuted(false);
    expect(store.get('hogwash:muted')).toBe('0');
    expect(new Sfx().isMuted()).toBe(false);
  });

  it('works without any storage at all', () => {
    vi.stubGlobal('localStorage', undefined);
    const sfx = new Sfx();
    expect(sfx.isMuted()).toBe(false);
    expect(() => sfx.setMuted(true)).not.toThrow();
  });

  it('survives a storage that throws on read', () => {
    vi.stubGlobal('localStorage', {
      getItem() {
        throw new Error('denied');
      },
      setItem() {
        throw new Error('denied');
      },
    });
    expect(new Sfx().isMuted()).toBe(false);
    expect(() => new Sfx().setMuted(true)).not.toThrow();
  });
});