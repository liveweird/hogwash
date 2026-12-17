# Backlog

Open work for Hogwash, tracked by status tag: `[next]`, `[todo]`, `[new]`, `[parked]`,
`[blocked]`. Items Claude adds start as `[new]`; only the user promotes an item to `[todo]`
or `[next]`. A finished item is removed. Completed work lives in the README's
[phased execution](README.md#phased-execution) table and in Git history.

## Cave proving (solver)

Sixteen of the sixteen classic caves (A–P) ship byte-exact, and eight (A, B, C, D, E, F,
I, J) are solver-proven: the API test suite re-verifies their winning replays through the
real replay-verifying endpoint. The other eight (G, H, K–P) are imported but not yet
proven. The solver's state hash carries the hidden engine state — the generator phase and
the magic-wall activation — so the search can tell genuinely different futures apart (the
amoeba caves are no longer structurally blocked).

- [parked] **The remaining eight need plans the beam does not have.** Static triage
  (`triage_cave`) rates all eight PLAUSIBLE — every one carries a gem source, nothing is
  impossible — but the two search extensions built against them flipped no cave:
  single-tick terms (a magic-wall fuel bonus, release-cell goal seeding), then a
  mechanics-aware rollout (goal-field targeting of the wall's release cells plus a snap
  policy that plays the mechanic; reverted once empirically inert). Widening the beam to
  5,000 was inert too. The evidence says the gap is planning depth, not missing terms:

  | Cave | Quota | Best reached | What stopped it |
  | ---- | ----- | ------------ | --------------- |
  | G (07) | 15 | 4 | crush deaths dominate (9,032 of 14,697); amoeba guidance unencoded |
  | H (08) | 10 | 6 | the wall fired once (5 diamonds + 1 wall gem), then crush deaths and timeout |
  | K (11) | 6 | 5 | crush deaths dominate (17,726 of 22,061); one gem short |
  | L (12) | 19 | 16 | stalled three gems short; timed out with the beam alive |
  | M (13) | 50 | 0 | the beam never leaves the entrance; butterfly detonation unencoded |
  | N (14) | 30 | 0 | the beam never leaves the entrance; boulder-on-butterfly unencoded |
  | O (15) | 15 | 0 | the wall never fired; firefly deaths dominate (4,502) |
  | P (16) | 12 | 0 | the wall never fired |

  The magic walls are the subtle ones. The wall activates on the first falling object to
  strike it and never re-arms — the engine collapses the C64's four-state wall to a single
  activation — so a wall-only cave must generate its whole quota inside one fixed window
  (53 ticks in O, 133 in H and P). A release cell — the dirt cell directly below the
  lowest boulder resting in a wall's column — is the only way to free a boulder onto the
  wall, and the miner must snap-dig it from the side: walking into the cell drops the
  boulder it supports onto his head. H's one confirmed-reachable release cell is column 13
  (boulder (13,13) over dirt (13,14) over wall (13,15)); the wall fired once there and the
  plan still stalled at 6/10. O and P never fired at all — triage's "fueled" label only
  checks that a boulder is somewhere in the column, not that the column is clear for a
  fall, and no diggable release path was found. Finishing the eight needs butterfly
  detonation (M, N), amoeba guidance (G, M) and multi-step release-then-collect plans
  inside the one-shot window (H, O, P) — all beyond single-tick heuristics and the current
  beam.