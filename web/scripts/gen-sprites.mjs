// Generates the placeholder sprite sheet and its manifest — the artist-facing
// contract the renderer draws from. Every frame is a fixed-size cell on a clean
// grid; an external artist edits `art/sprites.png` in place (same layout) and
// the manifest's frame IDs never move.
//
// Run:  node scripts/gen-sprites.mjs
// It rewrites art/sprites.png and art/sprites.json deterministically (the noise
// is seeded), so the output is stable across regenerations.
//
// WARNING: this overwrites the shipped artwork. Run it only before real art
// exists (see art/README.md).

import { deflateSync } from 'node:zlib';
import { mkdirSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

/// Pixel size of one frame, the sheet's column count, and its row count. The
/// sheet keeps a few trailing empty cells on purpose: room for frames the
/// artist adds later without moving anything that exists.
const FRAME = 32;
const COLUMNS = 8;
const SHEET_ROWS = 4;

/// The frame IDs, in sheet order (row-major). This list is the contract: the
/// renderer references these IDs, and an artist must not rename or reorder them.
const FRAMES = [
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

// ---------------------------------------------------------------- drawing --

/// A deterministic PRNG (mulberry32) so placeholder noise is reproducible.
function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a |= 0;
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/// A tiny RGBA drawing surface for one frame.
class Canvas {
  constructor(size) {
    this.size = size;
    this.data = new Uint8Array(size * size * 4); // fully transparent
  }

  px(x, y, [r, g, b], a = 255) {
    if (x < 0 || y < 0 || x >= this.size || y >= this.size) {
      return;
    }
    const i = (y * this.size + x) * 4;
    this.data[i] = r;
    this.data[i + 1] = g;
    this.data[i + 2] = b;
    this.data[i + 3] = a;
  }

  /// Filled rectangle. Color is [r, g, b] 0-255.
  rect(x, y, w, h, color, a = 255) {
    for (let yy = y; yy < y + h; yy += 1) {
      for (let xx = x; xx < x + w; xx += 1) {
        this.px(xx, yy, color, a);
      }
    }
  }

  /// Filled circle centred at (cx, cy) with the given radius.
  circle(cx, cy, radius, color, a = 255) {
    const r2 = radius * radius;
    for (let yy = cy - radius; yy <= cy + radius; yy += 1) {
      for (let xx = cx - radius; xx <= cx + radius; xx += 1) {
        const dx = xx - cx;
        const dy = yy - cy;
        if (dx * dx + dy * dy <= r2) {
          this.px(xx, yy, color, a);
        }
      }
    }
  }

  /// A 1px rectangle outline.
  frame(x, y, w, h, color, a = 255) {
    for (let xx = x; xx < x + w; xx += 1) {
      this.px(xx, y, color, a);
      this.px(xx, y + h - 1, color, a);
    }
    for (let yy = y; yy < y + h; yy += 1) {
      this.px(x, yy, color, a);
      this.px(x + w - 1, yy, color, a);
    }
  }
}

const hex = (n) => [(n >> 16) & 255, (n >> 8) & 255, n & 255];

// The placeholder palette. An artist replaces the frames; these are only the
// starting point so the game looks right out of the box.
const C = {
  dirt: hex(0x8a5a2b),
  dirtDark: hex(0x6b4520),
  dirtLight: hex(0xa5713a),
  boulder: hex(0x9c8f7f),
  boulderDark: hex(0x77695a),
  boulderLight: hex(0xb8ab97),
  gem: hex(0x45d6e8),
  gemDark: hex(0x2198ab),
  gemLight: hex(0xb2f2fb),
  white: hex(0xffffff),
  brick: hex(0xb0563a),
  brickDark: hex(0x8a4030),
  mortar: hex(0x9a938a),
  steel: hex(0x8a9199),
  steelDark: hex(0x646a72),
  steelLight: hex(0xaeb6be),
  rivet: hex(0x4d5359),
  magic: hex(0x6a35a8),
  magicGlow: hex(0xb06ee8),
  magicLight: hex(0xe0b8f8),
  exitSteel: hex(0x646a72),
  exitInner: hex(0x123b36),
  exitGlow: hex(0x2fd4bf),
  helmet: hex(0xf2f2f2),
  helmetDark: hex(0xc9c9c9),
  face: hex(0xe0ac69),
  body: hex(0x3f6ea5),
  bodyDark: hex(0x2d5380),
  boots: hex(0x5a4632),
  amoeba: hex(0x57b656),
  amoebaDark: hex(0x3a8a3a),
  amoebaCore: hex(0x276b27),
  fireflyGlow: hex(0xffd24a),
  fireflyGlowSoft: hex(0xffb02e),
  fireflyBody: hex(0x3a3a3a),
  wing: hex(0x6ea8e8),
  wing2: hex(0xb06ee8),
  insectBody: hex(0x2d2d3a),
};

/// Paints the miner for one facing and leg pose. `legs` is 'together' (idle /
/// pass pose) or 'apart' (the contact pose of the walk cycle). The side
/// views are profiles; 'right' mirrors 'left'.
function paintMiner(c, facing, legs) {
  const side = facing === 'left' || facing === 'right';
  const mirror = facing === 'right';
  // Horizontal placement: `x` is measured from the facing edge, so the same
  // code draws both profiles.
  const mx = (x, w) => (mirror ? FRAME - x - w : x);

  // Helmet dome.
  c.rect(mx(11, 10), 3, 10, 4, C.helmet);
  c.rect(mx(11, 10), 3, 10, 1, C.helmetDark);
  if (side) {
    // The brim sticks out towards the facing direction.
    c.rect(mx(8, 4), 6, 4, 2, C.helmet);
    // A profile face: one eye, towards the brim.
    c.rect(mx(12, 7), 7, 7, 6, C.face);
    c.px(mx(13, 1), 9, C.insectBody);
    // One visible arm, hanging in the middle of the body.
    c.rect(mx(12, 9), 13, 9, 9, C.body);
    c.rect(mx(14, 4), 14, 4, 7, C.bodyDark);
  } else if (facing === 'down') {
    // A front view: two eyes under the brim.
    c.rect(12, 7, 8, 6, C.face);
    c.px(14, 9, C.insectBody);
    c.px(17, 9, C.insectBody);
    c.rect(11, 13, 10, 9, C.body);
    c.rect(11, 13, 3, 9, C.bodyDark);
  } else {
    // A back view: the helmet covers the head, no face.
    c.rect(12, 7, 8, 6, C.helmetDark);
    c.rect(11, 13, 10, 9, C.body);
    c.rect(18, 13, 3, 9, C.bodyDark);
  }

  // Legs and feet.
  if (legs === 'apart') {
    if (side) {
      c.rect(mx(11, 3), 22, 3, 6, C.boots);
      c.rect(mx(17, 3), 22, 3, 6, C.boots);
      c.rect(mx(10, 4), 27, 4, 2, C.boots);
      c.rect(mx(17, 4), 27, 4, 2, C.boots);
    } else {
      c.rect(10, 22, 3, 6, C.boots);
      c.rect(19, 22, 3, 6, C.boots);
      c.rect(9, 27, 4, 2, C.boots);
      c.rect(19, 27, 4, 2, C.boots);
    }
  } else {
    if (side) {
      c.rect(mx(13, 5), 22, 5, 6, C.boots);
      c.rect(mx(12, 6), 27, 6, 2, C.boots);
    } else {
      c.rect(13, 22, 3, 6, C.boots);
      c.rect(16, 22, 3, 6, C.boots);
      c.rect(12, 27, 4, 2, C.boots);
      c.rect(16, 27, 4, 2, C.boots);
    }
  }
}

/// Each painter draws one 32x32 frame. They are deliberately simple, readable
/// placeholders — the external artist's replacements own the final look.
const PAINTERS = {
  dirt(c) {
    c.rect(0, 0, FRAME, FRAME, C.dirt);
    const rand = rng(11);
    for (let i = 0; i < 90; i += 1) {
      const x = Math.floor(rand() * FRAME);
      const y = Math.floor(rand() * FRAME);
      c.px(x, y, rand() < 0.5 ? C.dirtDark : C.dirtLight);
    }
    c.frame(0, 0, FRAME, FRAME, C.dirtDark);
  },

  boulder(c) {
    // A rock: base circle, a top-left highlight, and a few crack pixels.
    c.circle(16, 17, 13, C.boulder);
    c.circle(12, 13, 6, C.boulderLight);
    c.px(12, 15, C.boulderDark);
    c.px(13, 16, C.boulderDark);
    c.px(14, 17, C.boulderDark);
    c.px(18, 19, C.boulderDark);
    c.px(19, 20, C.boulderDark);
    c.px(20, 21, C.boulderDark);
    // A darker rim along the bottom-right for weight.
    for (let a = 20; a <= 80; a += 8) {
      const rad = (a * Math.PI) / 180;
      c.px(Math.round(16 + Math.cos(rad) * 12), Math.round(17 + Math.sin(rad) * 12), C.boulderDark);
    }
  },

  diamond(c) {
    // A faceted gem: a diamond silhouette with a lighter crown and a sparkle.
    const mid = 16;
    for (let y = 5; y <= 27; y += 1) {
      const half = y <= mid ? Math.round((y - 5) * 0.9) + 2 : Math.round((27 - y) * 0.9) + 2;
      c.rect(mid - half, y, half * 2, 1, y <= 12 ? C.gemLight : C.gem);
    }
    c.rect(mid - 2, 5, 4, 3, C.white); // crown sparkle
    // Outline.
    for (let y = 5; y <= 27; y += 1) {
      const half = y <= mid ? Math.round((y - 5) * 0.9) + 2 : Math.round((27 - y) * 0.9) + 2;
      c.px(mid - half, y, C.gemDark);
      c.px(mid + half - 1, y, C.gemDark);
    }
  },

  brick(c) {
    c.rect(0, 0, FRAME, FRAME, C.mortar);
    const bh = 7;
    const bw = 15;
    for (let row = 0; row * bh < FRAME; row += 1) {
      const y = row * bh;
      const offset = row % 2 === 0 ? 0 : -Math.floor(bw / 2);
      for (let x = offset; x < FRAME; x += bw) {
        c.rect(x + 1, y + 1, bw - 2, bh - 2, C.brick);
        c.px(x + 1, y + 1, C.brickDark);
      }
    }
  },

  steel(c) {
    c.rect(0, 0, FRAME, FRAME, C.steel);
    c.frame(0, 0, FRAME, FRAME, C.steelDark);
    // Brushed sheen.
    for (let y = 2; y < FRAME - 2; y += 4) {
      c.rect(2, y, FRAME - 4, 1, C.steelLight);
    }
    // Corner rivets.
    for (const [x, y] of [
      [4, 4],
      [FRAME - 5, 4],
      [4, FRAME - 5],
      [FRAME - 5, FRAME - 5],
    ]) {
      c.circle(x, y, 2, C.rivet);
      c.px(x - 1, y - 1, C.steelLight);
    }
  },

  magic(c) {
    c.rect(0, 0, FRAME, FRAME, C.magic);
    // A glowing rune ring with a bright core.
    c.circle(16, 16, 9, C.magicGlow);
    c.circle(16, 16, 6, C.magic);
    c.circle(16, 16, 3, C.magicLight);
    const rand = rng(23);
    for (let i = 0; i < 26; i += 1) {
      const x = Math.floor(rand() * FRAME);
      const y = Math.floor(rand() * FRAME);
      c.px(x, y, C.magicLight);
    }
  },

  exit(c) {
    // A steel door with a dark interior and a glowing threshold.
    c.rect(0, 0, FRAME, FRAME, C.exitSteel);
    c.frame(0, 0, FRAME, FRAME, C.steelDark);
    c.rect(6, 6, FRAME - 12, FRAME - 10, C.exitInner);
    c.rect(7, FRAME - 9, FRAME - 14, 3, C.exitGlow); // glowing threshold
    c.rect(6, 6, FRAME - 12, 2, C.exitGlow); // lit lintel
  },

  amoeba(c) {
    // An irregular green blob with a darker nucleus.
    const rand = rng(31);
    for (let y = 4; y < 28; y += 1) {
      for (let x = 4; x < 28; x += 1) {
        const dx = x - 16;
        const dy = y - 16;
        const wobble = 10 + Math.sin(dx * 0.9 + dy * 0.6) * 1.6 + rand() * 1.2;
        if (dx * dx + dy * dy <= wobble * wobble) {
          c.px(x, y, C.amoeba);
        }
      }
    }
    c.circle(16, 17, 4, C.amoebaCore);
    c.circle(13, 13, 2, C.amoebaDark);
  },

  firefly(c) {
    // A soft glow with a small dark bug at its heart.
    c.circle(16, 16, 12, C.fireflyGlowSoft, 70);
    c.circle(16, 16, 8, C.fireflyGlow, 150);
    c.circle(16, 16, 4, C.fireflyGlow);
    c.rect(14, 13, 4, 6, C.fireflyBody);
    c.px(14, 12, C.fireflyBody);
    c.px(17, 12, C.fireflyBody);
  },

  butterfly(c) {
    // Two wings and a body.
    c.rect(6, 8, 8, 12, C.wing); // left wing
    c.rect(18, 8, 8, 12, C.wing2); // right wing
    c.rect(6, 8, 8, 3, C.wing2);
    c.rect(18, 8, 8, 3, C.wing);
    c.rect(14, 7, 4, 16, C.insectBody); // body
    c.px(13, 6, C.insectBody); // antennae
    c.px(18, 6, C.insectBody);
    c.px(10, 12, C.white); // wing dots
    c.px(21, 12, C.white);
  },

  // The miner: one idle and two walk poses per facing.
  miner_idle_down(c) {
    paintMiner(c, 'down', 'together');
  },
  miner_idle_up(c) {
    paintMiner(c, 'up', 'together');
  },
  miner_idle_left(c) {
    paintMiner(c, 'left', 'together');
  },
  miner_idle_right(c) {
    paintMiner(c, 'right', 'together');
  },
  miner_walk_down_0(c) {
    paintMiner(c, 'down', 'apart');
  },
  miner_walk_down_1(c) {
    paintMiner(c, 'down', 'together');
  },
  miner_walk_up_0(c) {
    paintMiner(c, 'up', 'apart');
  },
  miner_walk_up_1(c) {
    paintMiner(c, 'up', 'together');
  },
  miner_walk_left_0(c) {
    paintMiner(c, 'left', 'apart');
  },
  miner_walk_left_1(c) {
    paintMiner(c, 'left', 'together');
  },
  miner_walk_right_0(c) {
    paintMiner(c, 'right', 'apart');
  },
  miner_walk_right_1(c) {
    paintMiner(c, 'right', 'together');
  },
};

// ------------------------------------------------------------------ sheet --

/// Builds the sprite sheet pixels and its manifest. Pure — no I/O.
export function buildSheet() {
  const rows = Math.max(SHEET_ROWS, Math.ceil(FRAMES.length / COLUMNS));
  const width = COLUMNS * FRAME;
  const height = rows * FRAME;
  const pixels = new Uint8Array(width * height * 4);

  const frames = FRAMES.map((id, index) => {
    const canvas = new Canvas(FRAME);
    PAINTERS[id](canvas);
    const x = (index % COLUMNS) * FRAME;
    const y = Math.floor(index / COLUMNS) * FRAME;
    // Blit the frame into the sheet.
    for (let fy = 0; fy < FRAME; fy += 1) {
      for (let fx = 0; fx < FRAME; fx += 1) {
        const src = (fy * FRAME + fx) * 4;
        const dst = ((y + fy) * width + (x + fx)) * 4;
        pixels[dst] = canvas.data[src];
        pixels[dst + 1] = canvas.data[src + 1];
        pixels[dst + 2] = canvas.data[src + 2];
        pixels[dst + 3] = canvas.data[src + 3];
      }
    }
    return { id, x, y, width: FRAME, height: FRAME };
  });

  return {
    width,
    height,
    pixels,
    manifest: { frameSize: FRAME, columns: COLUMNS, width, height, frames },
  };
}

// ------------------------------------------------------------------- png ---

const CRC_TABLE = (() => {
  const table = new Int32Array(256);
  for (let n = 0; n < 256; n += 1) {
    let c = n;
    for (let k = 0; k < 8; k += 1) {
      c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    }
    table[n] = c;
  }
  return table;
})();

function crc32(buf) {
  let c = -1;
  for (let i = 0; i < buf.length; i += 1) {
    c = CRC_TABLE[(c ^ buf[i]) & 255] ^ (c >>> 8);
  }
  return (c ^ -1) >>> 0;
}

function chunk(type, data) {
  const len = Buffer.alloc(4);
  len.writeUInt32BE(data.length, 0);
  const body = Buffer.concat([Buffer.from(type, 'ascii'), data]);
  const crc = Buffer.alloc(4);
  crc.writeUInt32BE(crc32(body), 0);
  return Buffer.concat([len, body, crc]);
}

/// Encodes RGBA pixels as a PNG (color type 6, no interlace).
export function encodePng(width, height, pixels) {
  const signature = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(width, 0);
  ihdr.writeUInt32BE(height, 4);
  ihdr[8] = 8; // bit depth
  ihdr[9] = 6; // color type: RGBA
  const stride = width * 4;
  const raw = Buffer.alloc((stride + 1) * height);
  for (let y = 0; y < height; y += 1) {
    raw[y * (stride + 1)] = 0; // filter: none
    Buffer.from(pixels.buffer, pixels.byteOffset + y * stride, stride).copy(
      raw,
      y * (stride + 1) + 1,
    );
  }
  return Buffer.concat([
    signature,
    chunk('IHDR', ihdr),
    chunk('IDAT', deflateSync(raw, { level: 9 })),
    chunk('IEND', Buffer.alloc(0)),
  ]);
}

// -------------------------------------------------------------------- cli --

function main() {
  const here = dirname(fileURLToPath(import.meta.url));
  const artDir = join(here, '..', 'art');
  mkdirSync(artDir, { recursive: true });
  const { width, height, pixels, manifest } = buildSheet();
  writeFileSync(join(artDir, 'sprites.png'), encodePng(width, height, pixels));
  writeFileSync(join(artDir, 'sprites.json'), `${JSON.stringify(manifest, null, 2)}\n`);
  process.stdout.write(`wrote art/sprites.png (${width}x${height}) + art/sprites.json\n`);
}

if (process.argv[1] !== undefined && import.meta.url === new URL(`file://${process.argv[1]}`).href) {
  main();
}