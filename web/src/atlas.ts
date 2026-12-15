// The sprite atlas: loads the artist-editable sheet (`art/sprites.png`) and its
// manifest (`art/sprites.json`), and hands the renderer crisp, nearest-filtered
// quads for every frame. The manifest's frame IDs are the contract — an artist
// redraws a frame in place without moving or renaming it, and the renderer
// keeps working.
//
// The atlas is loaded once per page and shared by every cave renderer; it is
// never disposed while the page lives.

import * as THREE from 'three';

import manifestJson from '../art/sprites.json';
import spritesUrl from '../art/sprites.png';
import type { CoreTile } from './types';

/// One frame's rectangle on the sheet, in pixels.
export interface AtlasFrame {
  id: string;
  x: number;
  y: number;
  width: number;
  height: number;
}

/// The sheet's layout: a clean grid of `frameSize`-pixel cells.
export interface AtlasManifest {
  frameSize: number;
  columns: number;
  width: number;
  height: number;
  frames: AtlasFrame[];
}

/// The frame IDs the renderer draws. An artist must keep all of these; the
/// manifest is checked against this list at load time.
export const REQUIRED_FRAMES: readonly string[] = [
  'dirt',
  'boulder',
  'diamond',
  'brick',
  'steel',
  'magic',
  'exit',
  'amoeba',
  'firefly',
  'butterfly',
  'miner_idle_down',
  'miner_idle_up',
  'miner_idle_left',
  'miner_idle_right',
  'miner_walk_down_0',
  'miner_walk_down_1',
  'miner_walk_up_0',
  'miner_walk_up_1',
  'miner_walk_left_0',
  'miner_walk_left_1',
  'miner_walk_right_0',
  'miner_walk_right_1',
];

/// The four grid directions the miner can face.
export type MinerFacing = 'down' | 'up' | 'left' | 'right';

/// The frame ID for the miner in one facing and pose: the idle frame while
/// standing, or the given phase of the walk cycle while moving. The walk cycle
/// has two phases; the phase wraps.
export function minerFrameId(facing: MinerFacing, walking: boolean, walkPhase: number): string {
  return walking ? `miner_walk_${facing}_${walkPhase % 2}` : `miner_idle_${facing}`;
}

/// Which frame each tile draws. The falling forms of the rocks reuse their
/// resting art — the state is simulation-internal, not visual (as in the
/// original). `Empty` is never drawn, so its entry is a placeholder.
export const TILE_FRAME: Record<CoreTile, string> = {
  Empty: 'dirt',
  Dirt: 'dirt',
  Boulder: 'boulder',
  Diamond: 'diamond',
  FallingBoulder: 'boulder',
  FallingDiamond: 'diamond',
  Brick: 'brick',
  Steel: 'steel',
  Magic: 'magic',
  Exit: 'exit',
};

/// A frame's UV rectangle on the sheet. `v0` is the bottom edge, `v1` the top
/// (Three.js textures are Y-flipped by default), inset by half a texel so
/// nearest-filtered sampling never bleeds into a neighbour.
export interface FrameUv {
  u0: number;
  v0: number;
  u1: number;
  v1: number;
}

/// Computes a frame's UV rectangle on a sheet of the given pixel dimensions.
export function frameUv(frame: AtlasFrame, sheetWidth: number, sheetHeight: number): FrameUv {
  const insetU = 0.5 / sheetWidth;
  const insetV = 0.5 / sheetHeight;
  return {
    u0: frame.x / sheetWidth + insetU,
    u1: (frame.x + frame.width) / sheetWidth - insetU,
    v1: 1 - frame.y / sheetHeight - insetV,
    v0: 1 - (frame.y + frame.height) / sheetHeight + insetV,
  };
}

/// Remaps a geometry's UV attribute onto a frame's rectangle. A default
/// `PlaneGeometry` has UVs spanning `[0,1]` with `v = 1` at the top, so the
/// rectangle's `v1` (top) lands on the plane's top edge. Pass the geometry's
/// original UV attribute when remapping the same geometry between frames.
export function applyFrameUv(
  geometry: THREE.BufferGeometry,
  uv: FrameUv,
  source = geometry.getAttribute('uv') as THREE.BufferAttribute,
): void {
  const attribute = geometry.getAttribute('uv') as THREE.BufferAttribute;
  for (let index = 0; index < attribute.count; index += 1) {
    const u = source.getX(index);
    const v = source.getY(index);
    attribute.setXY(index, uv.u0 + u * (uv.u1 - uv.u0), uv.v0 + v * (uv.v1 - uv.v0));
  }
  attribute.needsUpdate = true;
}

/// Builds a flat quad of `size` world units drawn with `frameId`'s art. The
/// caller owns the geometry (the renderer disposes it).
export function quadForFrame(atlas: Atlas, frameId: string, size: number): THREE.PlaneGeometry {
  const geometry = new THREE.PlaneGeometry(size, size);
  applyFrameUv(geometry, atlas.uvFor(frameId));
  return geometry;
}

/// Validates the manifest against the renderer's contract: every required frame
/// is present, every rectangle sits inside the sheet, and no two frames overlap.
/// Throws a descriptive `Error` on the first violation.
export function validateManifest(manifest: AtlasManifest): void {
  const { frameSize, columns, width, height, frames } = manifest;
  if (frameSize <= 0 || columns <= 0) {
    throw new Error(`atlas manifest: frameSize and columns must be positive`);
  }
  if (width !== columns * frameSize) {
    throw new Error(`atlas manifest: width ${width} != columns*frameSize ${columns * frameSize}`);
  }
  const rows = Math.ceil(frames.length / columns);
  if (height % frameSize !== 0 || height < rows * frameSize) {
    throw new Error(
      `atlas manifest: height ${height} is not a multiple of ${frameSize} covering at least ${rows} rows`,
    );
  }
  const byId = new Map<string, AtlasFrame>();
  for (const frame of frames) {
    if (frame.x < 0 || frame.y < 0 || frame.x + frame.width > width || frame.y + frame.height > height) {
      throw new Error(`atlas frame "${frame.id}" lies outside the ${width}x${height} sheet`);
    }
    for (const other of byId.values()) {
      const overlaps =
        frame.x < other.x + other.width &&
        other.x < frame.x + frame.width &&
        frame.y < other.y + other.height &&
        other.y < frame.y + frame.height;
      if (overlaps) {
        throw new Error(`atlas frames "${frame.id}" and "${other.id}" overlap`);
      }
    }
    byId.set(frame.id, frame);
  }
  for (const id of REQUIRED_FRAMES) {
    if (!byId.has(id)) {
      throw new Error(`atlas manifest is missing the required frame "${id}"`);
    }
  }
}

/// A loaded sprite sheet: the shared texture plus frame lookup and UV maths.
export class Atlas {
  readonly texture: THREE.Texture;
  readonly manifest: AtlasManifest;
  private readonly frames: Map<string, AtlasFrame>;

  constructor(texture: THREE.Texture, manifest: AtlasManifest) {
    validateManifest(manifest);
    this.texture = texture;
    this.manifest = manifest;
    this.frames = new Map(manifest.frames.map((frame) => [frame.id, frame]));
  }

  /// The frame with the given ID.
  frame(id: string): AtlasFrame {
    const frame = this.frames.get(id);
    if (frame === undefined) {
      throw new RangeError(`unknown atlas frame: ${id}`);
    }
    return frame;
  }

  /// The UV rectangle of the frame with the given ID.
  uvFor(id: string): FrameUv {
    const frame = this.frame(id);
    return frameUv(frame, this.manifest.width, this.manifest.height);
  }
}

const manifest = manifestJson as AtlasManifest;

let cached: Promise<Atlas> | null = null;

/// Loads (once per page) the sprite sheet and validates it against the
/// renderer's contract. Rejections surface as a thrown `Error`.
export function loadAtlas(): Promise<Atlas> {
  cached ??= (async () => {
    const texture = await new THREE.TextureLoader().loadAsync(spritesUrl);
    texture.colorSpace = THREE.SRGBColorSpace;
    texture.magFilter = THREE.NearestFilter;
    texture.minFilter = THREE.NearestFilter;
    texture.generateMipmaps = false;
    texture.needsUpdate = true;
    if (texture.image.width !== manifest.width || texture.image.height !== manifest.height) {
      throw new Error(
        `atlas sheet is ${texture.image.width}x${texture.image.height}, manifest says ${manifest.width}x${manifest.height}`,
      );
    }
    return new Atlas(texture, manifest);
  })();
  return cached;
}
