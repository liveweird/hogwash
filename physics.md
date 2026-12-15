# Classic Boulder Dash — Canonical Physics & Mechanics Specification

This specification documents the deterministic grid physics of the original 1984 *Boulder Dash* (based on the C64/Atari engine reverse-engineered by Peter Broadribb and Martijn Mooij), formatted for direct inclusion in your repository (e.g., `docs/PHYSICS_SPEC.md`) or as context for Phase 2 of your `hogwash-core` implementation.

---

## 1. The Golden Rule: Scan Order & Single-Update Flag

Every discrete logic tick (~150 ms, or 8–9 frames on a 50/60 Hz display), the simulation engine iterates through the `40 × 22` grid in-place:
- **Iteration Order:** Top-to-bottom (`y = 0` to `height - 1`), and within each row, left-to-right (`x = 0` to `width - 1`).
- **Single-Update Flag (`scanned`):** Every dynamic entity carries a `scanned: bool` flag, reset to `false` at the beginning of each tick.
- **Preventing Double Moves:** Whenever an entity moves down (`y + 1`) or right (`x + 1`) into a cell the scanner has not visited yet in the current tick, its `scanned` flag is set to `true` so it is skipped when the loop reaches its new coordinates.
- **Left-Before-Right Priority:** Because scanning proceeds left-to-right, if two boulders are positioned to roll into the same empty column between them, the **left boulder always wins** because it is evaluated first.

---

## 2. Gravity, Falling & Rolling Rules (Boulders & Diamonds)

Boulders and Diamonds follow identical movement physics and exist in one of two states:
- **Stationary:** `Boulder` / `Diamond`
- **Falling:** `FallingBoulder` / `FallingDiamond`

### 2.1 Stationary Boulder / Diamond at `(x, y)`

| Priority | Condition | Resulting State & Action |
| :--- | :--- | :--- |
| **1. Straight Drop** | `(x, y + 1)` is `Empty` | Move to `(x, y + 1)` and transition to **Falling**. |
| **2. Roll Left** | `(x, y + 1)` is **Rounded** (`Boulder`, `Diamond`, or `BrickWall`)<br>**AND** `(x - 1, y)` is `Empty`<br>**AND** `(x - 1, y + 1)` is `Empty` | Move horizontally to `(x - 1, y)` and transition to **Falling** *(shifts sideways only on this tick; drops vertically on the next tick)*. |
| **3. Roll Right** | Step 2 failed<br>**AND** `(x, y + 1)` is **Rounded**<br>**AND** `(x + 1, y)` is `Empty`<br>**AND** `(x + 1, y + 1)` is `Empty` | Move horizontally to `(x + 1, y)` and transition to **Falling**. |
| **4. Stay Put** | None of the above | Remain **Stationary** at `(x, y)`. |

### 2.2 Falling Boulder / Diamond at `(x, y)`

| Priority | Condition | Resulting State & Action |
| :--- | :--- | :--- |
| **1. Keep Falling** | `(x, y + 1)` is `Empty` | Move to `(x, y + 1)` and remain **Falling**. |
| **2. Impact Kill** | `(x, y + 1)` is `Player`, `Firefly`, or `Butterfly` | Trigger a **3×3 Explosion** centered at `(x, y + 1)`. |
| **3. Magic Wall** | `(x, y + 1)` is `MagicWall` | If the Magic Wall is dormant, activate its countdown timer. If active and `(x, y + 2)` is `Empty`, remove the falling object at `(x, y)` and spawn the opposite type (`Boulder` ↔ `Diamond`) in the **Falling** state at `(x, y + 2)`. Otherwise, consume and delete the falling object. |
| **4. Roll Off Rounded** | `(x, y + 1)` is **Rounded** (`Boulder`, `Diamond`, or `BrickWall`) | Check **Roll Left** and **Roll Right** using the exact same rules as stationary objects. If a roll succeeds, move sideways and remain **Falling**. |
| **5. Land** | Anything else (`Dirt`, `SteelWall`, `Amoeba`, or blocked roll) | Transition back to **Stationary** at `(x, y)` and trigger landing SFX. |

> **Key Rule:** A stationary boulder resting directly on top of the player's head does **not** kill the player. An object must already be in the **Falling** state—having dropped at least 1 tile or rolled sideways off a rounded surface—to trigger a lethal impact on the tile below it.

> **Blast Result on an Enemy Strike:** The 3×3 explosion a falling object triggers when it strikes an enemy follows the enemy's kind — a **Firefly** is blown away leaving `Empty` tiles, a **Butterfly** leaves `Diamond` tiles (the original's `check_hit_enemy`). `SteelWall` stays immune either way.

---

## 3. Player Death Conditions

In classic *Boulder Dash*, the player (Rockford) dies under **five** specific conditions:

1. **Crushed by a Falling Object (Direct Impact):**
   A `FallingBoulder` or `FallingDiamond` evaluates `(x, y + 1)` during its update step and finds `Player`. This triggers a `3×3` explosion centered on `(x, y + 1)`.
   - *Note on Sideways Rolling:* Rolling sideways into `(x - 1, y)` or `(x + 1, y)` requires that destination tile to be `Empty`. A boulder cannot roll sideways *into* the player—only into an empty tile *above* the player, dropping onto them on the subsequent tick.
2. **Caught in Any 3×3 Explosion:**
   Any `3×3` explosion (triggered by a falling object hitting the player or an enemy, or a Firefly touching Amoeba) overwrites all 9 tiles in the `3×3` area except `SteelWall`. If `Player` is anywhere within that `3×3` footprint, the player dies.
3. **Orthogonal Contact with an Enemy (Firefly or Butterfly):**
   During a Firefly's or Butterfly's update step—before attempting movement—it inspects its four orthogonal neighbors: `(x, y - 1)`, `(x, y + 1)`, `(x - 1, y)`, and `(x + 1, y)`. If **any** of these four tiles contains `Player`, the enemy immediately detonates in a `3×3` explosion, killing the player.
   - *Note:* Diagonal adjacency to an enemy is safe.
4. **Timer Expiration:**
   When the cave countdown timer reaches `0`, the player dies immediately.
5. **Manual Self-Destruct (Abort / Suicide Input):**
   Triggering the abort/reset action initiates the player's death explosion so the player can restart if trapped by boulders or soft-locked without enough diamonds.

---

## 4. Critical Edge Cases for Implementation (`hogwash-core`)

- **The "Roll-Kill" Sequence:**
  Suppose `Player` is at `(5, 10)`, `(5, 9)` is `Empty`, and a stationary `Boulder` is at `(6, 8)` resting on a `BrickWall` at `(6, 9)`:
  - *Tick 1:* Boulder sees `(5, 8)` and `(5, 9)` are `Empty`, rolls left to `(5, 8)`, and becomes `FallingBoulder`.
  - *Tick 2:* `FallingBoulder` at `(5, 8)` sees `(5, 9)` is `Empty` and drops to `(5, 9)`.
  - *Tick 3:* `FallingBoulder` at `(5, 9)` sees `Player` at `(5, 10)` and triggers a fatal `3×3` explosion.
- **Walking Underneath a Stationary Boulder:**
  If `Boulder` is stationary at `(5, 8)` and `Player` walks into `(5, 9)`, `Player` acts as a flat support surface and the boulder stays stationary. Once `Player` moves out of `(5, 9)`, `(5, 9)` becomes `Empty`, causing the boulder to transition to `FallingBoulder` on the next scan and drop into `(5, 9)`.
- **Explosion Blast Immunity & Conversion:**
  - `SteelWall` is the **only** tile immune to `3×3` explosions (Exits, Magic Walls, Dirt, Boulders, and Diamonds inside the blast radius are destroyed).
  - Explosions triggered by a **Butterfly** convert all non-`SteelWall` tiles in the `3×3` area into `Diamond` tiles instead of `Empty` tiles.