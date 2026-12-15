# Backlog

Open work for Hogwash, tracked by status tag: `[next]`, `[todo]`, `[new]`, `[parked]`,
`[blocked]`. Items Claude adds start as `[new]`; only the user promotes an item to `[todo]`
or `[next]`. A finished item is removed. Completed work lives in the README's
[phased execution](README.md#phased-execution) table and in Git history.

## Cave proving (solver)

Sixteen of the sixteen classic caves (A–P) ship byte-exact, but only six (A, B, C, D, E, I)
are solver-proven; the API test suite re-verifies their winning replays. The other ten
(F, G, H, J–P) are imported but not yet proven. The solver's state hash now carries the
hidden engine state — the generator phase and the magic-wall activation — so the search
can tell genuinely different futures apart (the amoeba caves are no longer structurally
blocked).

- [next] **Planning beyond the greedy beam.** The remaining caves' winning strategies —
  firefly-maze navigation, amoeba guidance, boulder-on-butterfly conversion — exceed the
  greedy beam's planning ability. Extend the solver's search (or its heuristics) until the
  ten unproven caves can be pinned by verified completion replays like the other six.