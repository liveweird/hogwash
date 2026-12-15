// The Three.js renderer: a fixed side-on view of the cave drawn from the
// artist's sprite atlas — flat textured quads (no complex 3D objects), dynamic
// lighting, per-tick delta animation and particle bursts.
//
// The renderer never derives simulation state — it only *animates* what the
// WASM bridge reports: the snapshot grid is rebuilt each tick, entities
// interpolate between ticks, and [`CoreDeltaEvent`]s drive the particle and
// tile-move effects.

import * as THREE from 'three';

import {
  TILE_FRAME,
  applyFrameUv,
  minerFrameId,
  quadForFrame,
  type Atlas,
  type MinerFacing,
} from './atlas';
import type { Cave, CoreDeltaEvent, CorePoint, CoreSnapshot, CoreTile } from './types';

/// The world size of a tile quad: a touch smaller than the cell, so the cave
/// reads as a grid of distinct sprites.
const TILE_SIZE = 0.94;

/// Atlas sprites use hard-edged transparency. Alpha testing preserves depth
/// writes and instance batching while discarding each frame's transparent
/// background.
const SPRITE_ALPHA_TEST = 0.5;

/// How long one frame of the miner's walk cycle is shown, in milliseconds.
const WALK_FRAME_MS = 220;

/// The tile types that occupy a grid cell (Empty is "nothing drawn"). The
/// falling forms of the rocks draw their resting frame — the state is
/// simulation-internal, not visual.
const TILE_TYPES: readonly CoreTile[] = [
  'Dirt',
  'Boulder',
  'Diamond',
  'FallingBoulder',
  'FallingDiamond',
  'Brick',
  'Steel',
  'Magic',
  'Exit',
];

/// The maximum number of live particles (a hard cap keeps the frame cheap).
const MAX_PARTICLES = 360;

/// One in-flight tile-move animation.
interface TileAnimation {
  mesh: THREE.Mesh;
  from: THREE.Vector3;
  to: THREE.Vector3;
}

/// One live particle.
interface Particle {
  mesh: THREE.Mesh;
  material: THREE.MeshBasicMaterial;
  velocity: THREE.Vector3;
  life: number;
}

/// The cave renderer.
export class CaveRenderer {
  private readonly renderer: THREE.WebGLRenderer;
  private readonly scene: THREE.Scene;
  private readonly camera: THREE.PerspectiveCamera;
  private readonly atlas: Atlas;

  private readonly width: number;
  private readonly height: number;
  private readonly tickMs: number;

  private readonly tileGeometries = new Map<CoreTile, THREE.PlaneGeometry>();
  private readonly tileMeshes = new Map<CoreTile, THREE.InstancedMesh>();
  private readonly tileMaterials = new Map<CoreTile, THREE.MeshStandardMaterial>();
  private readonly exitMaterial: THREE.MeshStandardMaterial;

  private readonly playerMesh: THREE.Mesh;
  private readonly playerGeometry: THREE.PlaneGeometry;
  private readonly playerBaseUv: THREE.BufferAttribute;
  private readonly playerLight: THREE.PointLight;

  /// The miner's presentation state: the direction he last moved in, whether
  /// he is striding, the walk clock, and the frame currently drawn (so the
  /// UVs are only rewritten when the frame actually changes).
  private playerFrame = 'miner_idle_down';
  private facing: MinerFacing = 'down';
  private walking = false;
  private walkClockMs = 0;
  private previousCell: CorePoint | null = null;

  private enemyMeshes: THREE.Mesh[] = [];
  private readonly amoebaMesh: THREE.InstancedMesh;

  private readonly particles: Particle[] = [];
  private readonly liveMaterials = new Map<THREE.MeshBasicMaterial, number>();
  private readonly particleGeometry: THREE.BoxGeometry;
  private readonly animations: TileAnimation[] = [];

  private readonly dirtColor: THREE.Color;
  private readonly gemColor: THREE.Color;
  private readonly amoebaColor: THREE.Color;
  private readonly fireflyColor: THREE.Color;
  private readonly butterflyColor: THREE.Color;

  private previousPlayer: THREE.Vector3;
  private currentPlayer: THREE.Vector3;
  private previousEnemies: THREE.Vector3[] = [];
  private currentEnemies: THREE.Vector3[] = [];
  private readonly focus: THREE.Vector3;
  private firstTick = true;
  private tickStartedAt = 0;
  private lastFrameAt = 0;
  private lastWidth = 0;
  private lastHeight = 0;
  private frameHandle = 0;
  private disposed = false;

  constructor(container: HTMLElement, cave: Cave, atlas: Atlas) {
    this.atlas = atlas;
    this.width = cave.width;
    this.height = cave.height;
    this.tickMs = cave.physics.tickMs > 0 ? cave.physics.tickMs : 150;

    this.dirtColor = new THREE.Color(cave.palette.dirt);
    this.gemColor = new THREE.Color(cave.palette.gem);
    this.amoebaColor = new THREE.Color(cave.palette.amoeba);
    this.fireflyColor = new THREE.Color(cave.palette.firefly);
    this.butterflyColor = new THREE.Color(cave.palette.butterfly);

    const startWidth = container.clientWidth > 0 ? container.clientWidth : 640;
    const startHeight = container.clientHeight > 0 ? container.clientHeight : 480;
    this.lastWidth = startWidth;
    this.lastHeight = startHeight;

    this.renderer = new THREE.WebGLRenderer({ antialias: true });
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
    this.renderer.setSize(startWidth, startHeight);
    container.append(this.renderer.domElement);

    this.scene = new THREE.Scene();
    this.scene.background = new THREE.Color(cave.palette.background);

    // A fixed side-on camera: it looks straight at the cave plane. The view is
    // framed a touch smaller than the cave in both axes and the smoothed
    // focus is clamped to the cave bounds, so the camera scrolls after the
    // miner without ever revealing the void beyond the cave edge.
    this.camera = new THREE.PerspectiveCamera(50, startWidth / startHeight, 0.1, 200);
    const distance = this.viewHeight() / 2 / Math.tan((25 * Math.PI) / 180) + 1.2;
    this.focus = new THREE.Vector3(this.width / 2, this.height / 2, 0);
    this.camera.position.set(this.focus.x, this.focus.y, distance);

    this.scene.add(new THREE.AmbientLight(0xffffff, 0.55));
    const key = new THREE.DirectionalLight(0xffffff, 1.6);
    key.position.set(this.width * 0.4, this.height + 6, 12);
    this.scene.add(key);

    // Dynamic lighting: a warm lamp that follows the miner.
    this.playerLight = new THREE.PointLight(0xffd9a0, 10, 12, 2);
    this.scene.add(this.playerLight);

    // ------------------------------------------------------------- tiles --
    // Every tile is a flat quad drawn with its atlas frame; the sprite is the
    // art, so the material tints it white and keeps only the surface feel
    // (roughness, metalness) and the glow (emissive) of the old materials.
    const capacity = this.width * this.height;
    for (const tile of TILE_TYPES) {
      const geometry = quadForFrame(this.atlas, TILE_FRAME[tile], TILE_SIZE);
      const material = this.tileMaterialFor(tile, cave);
      this.tileGeometries.set(tile, geometry);
      this.tileMaterials.set(tile, material);
      const mesh = new THREE.InstancedMesh(geometry, material, capacity);
      mesh.count = 0;
      mesh.frustumCulled = false;
      this.scene.add(mesh);
      this.tileMeshes.set(tile, mesh);
    }
    this.exitMaterial = this.tileMaterials.get('Exit') as THREE.MeshStandardMaterial;

    // ---------------------------------------------------------- entities --
    this.playerGeometry = new THREE.PlaneGeometry(0.9, 0.9);
    this.playerBaseUv = (this.playerGeometry.getAttribute('uv') as THREE.BufferAttribute).clone();
    applyFrameUv(
      this.playerGeometry,
      this.atlas.uvFor(minerFrameId('down', false, 0)),
      this.playerBaseUv,
    );
    this.playerMesh = new THREE.Mesh(
      this.playerGeometry,
      new THREE.MeshStandardMaterial({
        map: this.atlas.texture,
        color: 0xffffff,
        roughness: 0.6,
        alphaTest: SPRITE_ALPHA_TEST,
      }),
    );
    this.scene.add(this.playerMesh);

    this.amoebaMesh = new THREE.InstancedMesh(
      quadForFrame(this.atlas, 'amoeba', 0.9),
      new THREE.MeshStandardMaterial({
        map: this.atlas.texture,
        color: 0xffffff,
        roughness: 0.5,
        emissive: this.amoebaColor.clone(),
        emissiveMap: this.atlas.texture,
        emissiveIntensity: 0.4,
        alphaTest: SPRITE_ALPHA_TEST,
      }),
      capacity,
    );
    this.amoebaMesh.count = 0;
    this.amoebaMesh.frustumCulled = false;
    this.scene.add(this.amoebaMesh);

    this.particleGeometry = new THREE.BoxGeometry(0.14, 0.14, 0.14);

    this.previousPlayer = this.focus.clone();
    this.currentPlayer = this.focus.clone();

    this.lastFrameAt = performance.now();
    this.frameHandle = requestAnimationFrame(this.frame);
  }

  /// Applies one tick: rebuilds the grid from the snapshot, interpolates the
  /// entities, and spawns the delta effects the tick's events describe.
  applyTick(snapshot: CoreSnapshot, events: readonly CoreDeltaEvent[]): void {
    if (this.disposed) {
      return;
    }
    this.tickStartedAt = performance.now();

    // Cells whose tile is mid-animation are hidden in the static grid.
    const hidden = new Set<string>();
    for (const event of events) {
      if (typeof event !== 'string' && 'TileMoved' in event) {
        hidden.add(cellKey(event.TileMoved.to.x, event.TileMoved.to.y));
      }
    }

    this.rebuildGrid(snapshot, hidden);
    this.rebuildEnemies(snapshot);
    this.rebuildAmoeba(snapshot);
    this.exitMaterial.emissiveIntensity = snapshot.exit_open ? 0.9 : 0.05;

    this.spawnAnimations(events);
    this.spawnParticles(events);

    // Orientation and the walk cycle follow the last move: the miner faces
    // the direction he moved in and strides while he moves.
    const cell = snapshot.player.pos;
    const moved =
      this.previousCell !== null &&
      (cell.x !== this.previousCell.x || cell.y !== this.previousCell.y);
    if (moved && this.previousCell !== null) {
      const dx = cell.x - this.previousCell.x;
      const dy = cell.y - this.previousCell.y;
      this.facing = dx > 0 ? 'right' : dx < 0 ? 'left' : dy > 0 ? 'down' : 'up';
    }
    this.walking = moved;
    this.previousCell = { x: cell.x, y: cell.y };

    const player = this.cellToWorld(snapshot.player.pos.x, snapshot.player.pos.y);
    if (this.firstTick) {
      // The first tick snaps: there is no previous position to glide from.
      this.firstTick = false;
      this.previousPlayer = player.clone();
    } else {
      this.previousPlayer = this.currentPlayer;
    }
    this.currentPlayer = player;
  }

  /// Releases every GPU resource and stops the render loop. The atlas texture
  /// and the frames it owns outlive the renderer (it is shared per page).
  dispose(): void {
    this.disposed = true;
    cancelAnimationFrame(this.frameHandle);
    this.scene.traverse((object) => {
      if (object instanceof THREE.Mesh || object instanceof THREE.InstancedMesh) {
        object.geometry.dispose();
        const material = object.material;
        if (Array.isArray(material)) {
          for (const entry of material) {
            entry.dispose();
          }
        } else {
          material.dispose();
        }
      }
    });
    for (const material of this.liveMaterials.keys()) {
      material.dispose();
    }
    this.liveMaterials.clear();
    this.renderer.dispose();
    this.renderer.domElement.remove();
  }

  // ------------------------------------------------------------- internals --

  /// The material of one tile type: the shared atlas map, tinted white (the
  /// sprite is the art), with the surface feel and glow of the old materials.
  private tileMaterialFor(tile: CoreTile, cave: Cave): THREE.MeshStandardMaterial {
    const map = this.atlas.texture;
    switch (tile) {
      case 'Dirt':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.95,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      case 'Boulder':
      case 'FallingBoulder':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.75,
          metalness: 0.05,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      case 'Diamond':
      case 'FallingDiamond':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.15,
          metalness: 0.35,
          emissive: this.gemColor.clone(),
          emissiveMap: map,
          emissiveIntensity: 0.35,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      case 'Brick':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.9,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      case 'Steel':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.4,
          metalness: 0.85,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      case 'Magic':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.5,
          emissive: new THREE.Color(0x7a3fb8),
          emissiveMap: map,
          emissiveIntensity: 0.6,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      case 'Exit':
        return new THREE.MeshStandardMaterial({
          map,
          color: 0xffffff,
          roughness: 0.4,
          emissive: new THREE.Color(cave.palette.exit),
          emissiveMap: map,
          emissiveIntensity: 0.05,
          alphaTest: SPRITE_ALPHA_TEST,
        });
      default:
        throw new RangeError(`tile has no material: ${tile}`);
    }
  }

  /// The render loop: interpolates entities, advances particles and the
  /// camera, then draws. Runs at display rate (60+ FPS) between logic ticks.
  private frame = (now: number): void => {
    if (this.disposed) {
      return;
    }
    const delta = Math.min((now - this.lastFrameAt) / 1000, 0.1);
    this.lastFrameAt = now;

    const alpha = THREE.MathUtils.clamp((now - this.tickStartedAt) / this.tickMs, 0, 1);

    // The miner glides between the tick's endpoints.
    this.playerMesh.position.lerpVectors(this.previousPlayer, this.currentPlayer, alpha);
    this.playerLight.position.set(this.playerMesh.position.x, this.playerMesh.position.y, 2.5);

    // The walk cycle advances on real time while he moves; standing still
    // freezes it back to the idle frame for his facing.
    this.walkClockMs = this.walking ? this.walkClockMs + delta * 1000 : 0;
    const frameId = minerFrameId(
      this.facing,
      this.walking,
      Math.floor(this.walkClockMs / WALK_FRAME_MS),
    );
    if (frameId !== this.playerFrame) {
      this.playerFrame = frameId;
      applyFrameUv(this.playerGeometry, this.atlas.uvFor(frameId), this.playerBaseUv);
    }

    // Enemies glide too, but only while their count is stable — an explosion
    // changes it, and then they snap (the snapshot is always the truth).
    if (this.previousEnemies.length === this.currentEnemies.length) {
      this.enemyMeshes.forEach((mesh, index) => {
        const from = this.previousEnemies[index];
        const to = this.currentEnemies[index];
        if (from !== undefined && to !== undefined) {
          mesh.position.lerpVectors(from, to, alpha);
        }
      });
    }

    // The camera scrolls smoothly after the miner, clamped to the cave.
    const ease = 1 - Math.exp(-6 * delta);
    const target = this.clampFocus(this.currentPlayer);
    this.focus.lerp(target, ease);
    this.camera.position.set(this.focus.x, this.focus.y, this.camera.position.z);
    this.camera.lookAt(this.focus.x, this.focus.y, 0);

    this.advanceAnimations(alpha);
    this.advanceParticles(delta);
    this.resizeIfNeeded();

    this.renderer.render(this.scene, this.camera);
    this.frameHandle = requestAnimationFrame(this.frame);
  };

  /// Rebuilds the tile instances from the snapshot grid.
  private rebuildGrid(snapshot: CoreSnapshot, hidden: ReadonlySet<string>): void {
    const counts = new Map<CoreTile, number>();
    const matrix = new THREE.Matrix4();
    for (let row = 0; row < this.height; row += 1) {
      for (let column = 0; column < this.width; column += 1) {
        const tile = snapshot.grid[row * this.width + column];
        if (tile === undefined || tile === 'Empty') {
          continue;
        }
        if (hidden.has(cellKey(column, row))) {
          continue;
        }
        const mesh = this.tileMeshes.get(tile);
        if (mesh === undefined) {
          continue;
        }
        matrix.makeTranslation(column + 0.5, this.height - 1 - row + 0.5, 0);
        const index = counts.get(tile) ?? 0;
        mesh.setMatrixAt(index, matrix);
        counts.set(tile, index + 1);
      }
    }
    for (const [tile, mesh] of this.tileMeshes) {
      mesh.count = counts.get(tile) ?? 0;
      mesh.instanceMatrix.needsUpdate = true;
    }
  }

  /// Rebuilds the enemy meshes from the snapshot.
  private rebuildEnemies(snapshot: CoreSnapshot): void {
    for (const mesh of this.enemyMeshes) {
      this.scene.remove(mesh);
      mesh.geometry.dispose();
      (mesh.material as THREE.Material).dispose();
    }
    this.enemyMeshes = [];
    this.previousEnemies = this.currentEnemies;
    this.currentEnemies = [];
    for (const enemy of snapshot.enemies) {
      const isFirefly = enemy.kind === 'Firefly';
      const color = isFirefly ? this.fireflyColor : this.butterflyColor;
      const material = new THREE.MeshStandardMaterial({
        map: this.atlas.texture,
        color: 0xffffff,
        emissive: color.clone(),
        emissiveMap: this.atlas.texture,
        emissiveIntensity: 0.7,
        roughness: 0.4,
        alphaTest: SPRITE_ALPHA_TEST,
      });
      const mesh = new THREE.Mesh(
        quadForFrame(this.atlas, isFirefly ? 'firefly' : 'butterfly', 0.7),
        material,
      );
      const position = this.cellToWorld(enemy.pos.x, enemy.pos.y);
      mesh.position.copy(position);
      this.scene.add(mesh);
      this.enemyMeshes.push(mesh);
      this.currentEnemies.push(position.clone());
    }
  }

  /// Rebuilds the amoeba colony instances.
  private rebuildAmoeba(snapshot: CoreSnapshot): void {
    const matrix = new THREE.Matrix4();
    let count = 0;
    for (const cell of snapshot.amoeba) {
      matrix.makeTranslation(cell.pos.x + 0.5, this.height - 1 - cell.pos.y + 0.5, 0);
      this.amoebaMesh.setMatrixAt(count, matrix);
      count += 1;
    }
    this.amoebaMesh.count = count;
    this.amoebaMesh.instanceMatrix.needsUpdate = true;
  }

  /// Spawns the tile-move animations the tick's events describe.
  private spawnAnimations(events: readonly CoreDeltaEvent[]): void {
    for (const animation of this.animations) {
      // The geometry and material are shared with the tile instances — they
      // must not be disposed here, only unlinked from the scene.
      this.scene.remove(animation.mesh);
    }
    this.animations.length = 0;
    for (const event of events) {
      if (typeof event !== 'string' && 'TileMoved' in event) {
        const { from, to, tile } = event.TileMoved;
        const geometry = this.tileGeometries.get(tile);
        const material = this.tileMaterials.get(tile);
        if (geometry === undefined || material === undefined) {
          continue;
        }
        const mesh = new THREE.Mesh(geometry, material);
        const start = this.cellToWorld(from.x, from.y);
        const end = this.cellToWorld(to.x, to.y);
        mesh.position.copy(start);
        this.scene.add(mesh);
        this.animations.push({ mesh, from: start, to: end });
      }
    }
  }

  /// Advances (and holds finished) tile-move animations.
  private advanceAnimations(alpha: number): void {
    for (const animation of this.animations) {
      animation.mesh.position.lerpVectors(animation.from, animation.to, alpha);
    }
  }

  /// Spawns particle bursts for the tick's events.
  private spawnParticles(events: readonly CoreDeltaEvent[]): void {
    for (const event of events) {
      if (typeof event === 'string') {
        continue;
      }
      if ('DirtDug' in event) {
        this.burst(event.DirtDug.at, this.dirtColor, 8, 2.2);
      } else if ('GemCollected' in event) {
        this.burst(event.GemCollected.at, this.gemColor, 12, 3.0);
      } else if ('Explosion' in event) {
        const color =
          event.Explosion.kind === 'ToDiamonds' ? this.gemColor : new THREE.Color(0xff8c42);
        this.burst(event.Explosion.at, color, 26, 4.2);
      } else if ('AmoebaGrew' in event) {
        this.burst(event.AmoebaGrew.at, this.amoebaColor, 5, 1.6);
      } else if ('MagicWallTransformed' in event) {
        this.burst(event.MagicWallTransformed.at, new THREE.Color(0xb06ee8), 8, 2.4);
      }
    }
  }

  /// Spawns one particle burst at a cell. The burst's particles share one
  /// material, ref-counted so it is disposed exactly when the last dies.
  private burst(
    at: { x: number; y: number },
    color: THREE.Color,
    count: number,
    speed: number,
  ): void {
    if (this.particles.length >= MAX_PARTICLES) {
      return;
    }
    const center = this.cellToWorld(at.x, at.y);
    const material = new THREE.MeshBasicMaterial({ color, transparent: true });
    this.liveMaterials.set(material, 0);
    let spawned = 0;
    for (let index = 0; index < count && this.particles.length < MAX_PARTICLES; index += 1) {
      const mesh = new THREE.Mesh(this.particleGeometry, material);
      mesh.position.copy(center);
      this.scene.add(mesh);
      const angle = Math.random() * Math.PI * 2;
      const magnitude = speed * (0.4 + Math.random() * 0.6);
      this.particles.push({
        mesh,
        material,
        velocity: new THREE.Vector3(
          Math.cos(angle) * magnitude,
          Math.sin(angle) * magnitude + 1.2,
          (Math.random() - 0.5) * 1.5,
        ),
        life: 0.5 + Math.random() * 0.4,
      });
      spawned += 1;
    }
    const live = this.liveMaterials.get(material);
    if (live !== undefined) {
      this.liveMaterials.set(material, live + spawned);
    }
  }

  /// Advances (and retires) the particle simulation.
  private advanceParticles(delta: number): void {
    for (let index = this.particles.length - 1; index >= 0; index -= 1) {
      const particle = this.particles[index];
      if (particle === undefined) {
        continue;
      }
      particle.life -= delta;
      if (particle.life <= 0) {
        this.scene.remove(particle.mesh);
        const live = this.liveMaterials.get(particle.material) ?? 0;
        if (live <= 1) {
          particle.material.dispose();
          this.liveMaterials.delete(particle.material);
        } else {
          this.liveMaterials.set(particle.material, live - 1);
        }
        this.particles.splice(index, 1);
        continue;
      }
      particle.velocity.y -= 6 * delta;
      particle.mesh.position.addScaledVector(particle.velocity, delta);
      const scale = THREE.MathUtils.clamp(particle.life / 0.9, 0, 1);
      particle.mesh.scale.setScalar(scale);
    }
  }

  /// Keeps the canvas matched to its container.
  private resizeIfNeeded(): void {
    const parent = this.renderer.domElement.parentElement;
    if (parent === null) {
      return;
    }
    const width = parent.clientWidth;
    const height = parent.clientHeight;
    if (width > 0 && height > 0 && (width !== this.lastWidth || height !== this.lastHeight)) {
      this.lastWidth = width;
      this.lastHeight = height;
      this.renderer.setSize(width, height);
      this.camera.aspect = width / height;
      this.camera.updateProjectionMatrix();
    }
  }

  /// Maps a grid cell onto its world-space centre.
  private cellToWorld(x: number, y: number): THREE.Vector3 {
    return new THREE.Vector3(x + 0.5, this.height - 1 - y + 0.5, 0);
  }

  /// The world-space height the camera frames: a touch smaller than the cave
  /// on both axes, so the smoothed focus can follow the miner without ever
  /// sliding the view past the cave's edge.
  private viewHeight(): number {
    return Math.max(this.height * 0.9, 4);
  }

  /// Keeps the smoothed camera focus inside the cave: each axis is clamped to
  /// the range where the framed view stays within the cave bounds (an axis
  /// the view already spans is simply centred).
  private clampFocus(target: THREE.Vector3): THREE.Vector3 {
    const viewHeight = this.viewHeight();
    const viewWidth = viewHeight * this.camera.aspect;
    const minY = Math.min(viewHeight / 2, this.height / 2);
    const maxY = Math.max(this.height - viewHeight / 2, this.height / 2);
    const minX = Math.min(viewWidth / 2, this.width / 2);
    const maxX = Math.max(this.width - viewWidth / 2, this.width / 2);
    return new THREE.Vector3(
      THREE.MathUtils.clamp(target.x, minX, maxX),
      THREE.MathUtils.clamp(target.y, minY, maxY),
      0,
    );
  }
}

/// A stable key for a grid cell.
function cellKey(x: number, y: number): string {
  return `${x},${y}`;
}
