# Hogwash sprite atlas

Two files are the game's entire visual vocabulary:

- **`sprites.png`** — the sheet: a clean grid of 32×32-pixel frames
  (4 columns × 3 rows = 128×96 px), RGBA.
- **`sprites.json`** — the manifest: every frame's stable ID and its
  rectangle on the sheet.

The renderer draws every tile, the miner and the enemies as flat quads
sampled from this sheet (nearest-filtered, sRGB). It is the only place art
comes from.

## Editing the art

1. Open `sprites.png` in a pixel editor and redraw the frames **in place**.
2. Keep the sheet's dimensions (128×96) and grid (4 columns of 32 px cells)
   unless you also update `sprites.json` — see *Changing the layout* below.
3. Frame IDs are the contract: never rename or reorder them. The renderer
   references frames by ID, and the manifest is validated at load time.
4. Use transparent backgrounds for freestanding sprites. The renderer cuts
   out pixels below 50% alpha, so use solid pixels for the silhouette and
   fully transparent pixels around it.
5. Save as PNG, 8-bit RGBA, no interlacing. Draw in sRGB (the texture is
   tagged sRGB on load).

The renderer insets each frame by half a texel when sampling, so the very
outer half-pixel ring of a frame is never shown; keep detail a pixel or two
away from the frame edge and the art survives any filtering.

## The frames

| ID           | What it is                                              |
|--------------|---------------------------------------------------------|
| `dirt`       | Diggable ground (also the `Empty` cell's placeholder)   |
| `boulder`    | A rock — drawn for both resting and falling forms       |
| `diamond`    | A gem — drawn for both resting and falling forms        |
| `brick`      | Diggable wall                                           |
| `steel`      | Indestructible wall                                     |
| `magic`      | Magic wall (transforms; the renderer glows it)          |
| `exit`       | The exit door (glows when open)                         |
| `miner`      | The player                                              |
| `amoeba`     | The amoeba colony                                       |
| `firefly`    | Enemy — blasts to *empty* on contact                    |
| `butterfly`  | Enemy — blasts to *diamonds* on contact                 |

The falling forms of the rocks deliberately reuse the resting art: the
state is simulation-internal, not visual (as in the 1984 original).

## Regenerating the placeholders

```sh
npm run gen-sprites
```

restores the deterministic placeholder art (`scripts/gen-sprites.mjs`).
It overwrites both atlas files, including the shipped artwork.

## Verifying

- `npm test` validates the shipped manifest (every required frame present,
  rectangles inside the sheet, no overlaps) and the tile→frame mapping.
- In the browser, a sheet that fails to load or validate stops the run with
  *"the sprite atlas failed to load"* — the failure is loud, never silent.

## Changing the layout

The renderer reads the layout from the manifest, so frame size and column
count are not hard-coded — but the manifest must stay self-consistent:

- `width = columns × frameSize`
- `height = ceil(frames ÷ columns) × frameSize`
- every frame rectangle inside the sheet, no two overlapping

If you change the layout, update `sprites.json` to match the new PNG (and
`scripts/gen-sprites.mjs` if you want the generator to keep up). The safest
path, though: keep the 32×32 / 4-column layout and only redraw pixels.
