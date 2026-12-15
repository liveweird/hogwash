// Unit tests for the sprite atlas: the manifest contract an external artist
// must honour, the UV maths that maps frames onto quads, and the tile→frame
// mapping the renderer draws from.

import { describe, expect, it } from 'vitest';
import * as THREE from 'three';

import manifest from '../../art/sprites.json';
import {
  REQUIRED_FRAMES,
  TILE_FRAME,
  applyFrameUv,
  frameUv,
  minerFrameId,
  validateManifest,
  type AtlasFrame,
  type AtlasManifest,
  type MinerFacing,
} from '../../src/atlas';

const sheet = manifest as AtlasManifest;

/// A minimal valid manifest for the negative cases.
function testManifest(frames: AtlasFrame[]): AtlasManifest {
  const rows = Math.ceil(frames.length / 4);
  return { frameSize: 32, columns: 4, width: 128, height: rows * 32, frames };
}

const dirt: AtlasFrame = { id: 'dirt', x: 0, y: 0, width: 32, height: 32 };

describe('atlas manifest contract', () => {
  it('the shipped sheet validates against every required frame', () => {
    expect(() => validateManifest(sheet)).not.toThrow();
    for (const id of REQUIRED_FRAMES) {
      expect(sheet.frames.some((frame) => frame.id === id)).toBe(true);
    }
  });

  it('rejects a manifest missing a required frame', () => {
    const frames = REQUIRED_FRAMES.filter((id) => id !== 'dirt').map((id, index) => ({
      id,
      x: (index % 4) * 32,
      y: Math.floor(index / 4) * 32,
      width: 32,
      height: 32,
    }));
    expect(() => validateManifest(testManifest(frames))).toThrow(/missing the required frame "dirt"/);
  });

  it('rejects overlapping frames', () => {
    const frames: AtlasFrame[] = [
      dirt,
      { id: 'boulder', x: 16, y: 0, width: 32, height: 32 }, // overlaps dirt
    ];
    expect(() => validateManifest(testManifest(frames))).toThrow(/overlap/);
  });

  it('rejects a frame outside the sheet', () => {
    const frames: AtlasFrame[] = [{ id: 'dirt', x: 112, y: 0, width: 32, height: 32 }];
    expect(() => validateManifest(testManifest(frames))).toThrow(/outside the 128x32 sheet/);
  });

  it('rejects a sheet whose dimensions disagree with its layout', () => {
    expect(() => validateManifest({ ...sheet, width: 129 })).toThrow(
      /width 129 != columns\*frameSize/,
    );
  });
});

describe('miner frames', () => {
  it('maps every facing and pose to a frame on the sheet', () => {
    const facings: MinerFacing[] = ['down', 'up', 'left', 'right'];
    for (const facing of facings) {
      expect(sheet.frames.some((f) => f.id === minerFrameId(facing, false, 0))).toBe(true);
      for (const phase of [0, 1]) {
        expect(sheet.frames.some((f) => f.id === minerFrameId(facing, true, phase))).toBe(true);
      }
    }
  });

  it('alternates the two walk phases and wraps', () => {
    expect(minerFrameId('left', true, 0)).toBe('miner_walk_left_0');
    expect(minerFrameId('left', true, 1)).toBe('miner_walk_left_1');
    expect(minerFrameId('left', true, 2)).toBe('miner_walk_left_0');
  });

  it('holds the idle frame of the facing while standing', () => {
    expect(minerFrameId('down', false, 1)).toBe('miner_idle_down');
    expect(minerFrameId('up', false, 0)).toBe('miner_idle_up');
  });
});

describe('sheet layout room', () => {
  it('keeps trailing empty cells as room for future frames', () => {
    // 22 frames on 8 columns need 3 rows; the shipped sheet keeps 4.
    expect(sheet.columns).toBe(8);
    expect(sheet.height).toBe(4 * sheet.frameSize);
    expect(() => validateManifest(sheet)).not.toThrow();
  });

  it('rejects a height that is not a whole number of rows', () => {
    expect(() => validateManifest({ ...sheet, height: 100 })).toThrow(/not a multiple of 32/);
  });
});

describe('frame UV maths', () => {
  it('maps the top-left frame to its rectangle, inset by half a texel', () => {
    // dirt is at (0,0) 32x32 on a 128x96 sheet.
    const uv = frameUv(dirt, 128, 96);
    const insetU = 0.5 / 128;
    const insetV = 0.5 / 96;
    expect(uv.u0).toBeCloseTo(insetU, 10);
    expect(uv.u1).toBeCloseTo(32 / 128 - insetU, 10);
    // Three.js textures are Y-flipped: the frame's top edge is v1.
    expect(uv.v1).toBeCloseTo(1 - insetV, 10);
    expect(uv.v0).toBeCloseTo(1 - 32 / 96 + insetV, 10);
  });

  it('maps a frame in the second row below the first', () => {
    // boulder is at (32,0); diamond at (64,0); brick at (96,0); steel (row 2) at (0,32).
    const steel: AtlasFrame = { id: 'steel', x: 0, y: 32, width: 32, height: 32 };
    const uv = frameUv(steel, 128, 96);
    expect(uv.v1).toBeCloseTo(1 - 32 / 96 - 0.5 / 96, 10);
    expect(uv.v0).toBeCloseTo(1 - 64 / 96 + 0.5 / 96, 10);
    expect(uv.u0).toBeCloseTo(0.5 / 128, 10);
  });

  it('remaps one geometry between frames from its original UVs', () => {
    const geometry = new THREE.PlaneGeometry(1, 1);
    const source = (geometry.getAttribute('uv') as THREE.BufferAttribute).clone();
    const first = { u0: 0.1, v0: 0.2, u1: 0.3, v1: 0.4 };
    const second = { u0: 0.6, v0: 0.5, u1: 0.9, v1: 0.8 };
    const expectUv = (expected: number[]): void => {
      const actual = Array.from(geometry.getAttribute('uv').array);
      expect(actual).toHaveLength(expected.length);
      expected.forEach((value, index) => expect(actual[index]).toBeCloseTo(value, 6));
    };

    applyFrameUv(geometry, first, source);
    applyFrameUv(geometry, second, source);
    expectUv([
      second.u0,
      second.v1,
      second.u1,
      second.v1,
      second.u0,
      second.v0,
      second.u1,
      second.v0,
    ]);

    applyFrameUv(geometry, first, source);
    expectUv([
      first.u0,
      first.v1,
      first.u1,
      first.v1,
      first.u0,
      first.v0,
      first.u1,
      first.v0,
    ]);
  });
});

describe('tile → frame mapping', () => {
  it('gives every tile a frame that exists on the sheet', () => {
    for (const frame of Object.values(TILE_FRAME)) {
      expect(sheet.frames.some((f) => f.id === frame)).toBe(true);
    }
  });

  it('draws the falling forms with their resting art', () => {
    expect(TILE_FRAME.FallingBoulder).toBe(TILE_FRAME.Boulder);
    expect(TILE_FRAME.FallingDiamond).toBe(TILE_FRAME.Diamond);
  });

  it('maps each tile to its expected frame', () => {
    expect(TILE_FRAME.Dirt).toBe('dirt');
    expect(TILE_FRAME.Boulder).toBe('boulder');
    expect(TILE_FRAME.Diamond).toBe('diamond');
    expect(TILE_FRAME.Brick).toBe('brick');
    expect(TILE_FRAME.Steel).toBe('steel');
    expect(TILE_FRAME.Magic).toBe('magic');
    expect(TILE_FRAME.Exit).toBe('exit');
  });
});
