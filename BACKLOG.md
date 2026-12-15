# Backlog

Open work for Hogwash, tracked by status tag: `[next]`, `[todo]`, `[new]`, `[parked]`,
`[blocked]`. Items Claude adds start as `[new]`; only the user promotes an item to `[todo]`
or `[next]`. A finished item is removed. Completed work lives in the README's
[phased execution](README.md#phased-execution) table and in Git history.

## Cave proving (solver)

Sixteen of the sixteen classic caves (A–P) ship byte-exact, but only seven (A, B, C, D, E,
I, J) are solver-proven; the API test suite re-verifies their winning replays. The other
nine (F, G, H, K–P) are imported but not yet proven. The solver's state hash now carries
the hidden engine state — the generator phase and the magic-wall activation — so the search
can tell genuinely different futures apart (the amoeba caves are no longer structurally
blocked).

- [next] **Planning beyond the greedy beam.** A diagnostic sweep of the nine unproven caves
  classified them by killer: F, G, H, K, L are hard-but-possible (fireflies, amoeba
  guidance, magic walls, boulders); M, O, P collect zero gems and need a reachability
  analysis to tell impossible from merely-hard; N is provably impossible (no gem source
  exists at all) and belongs with the excluded intermissions. Extend the solver's search (or
  its heuristics) until the possible caves can be pinned by verified completion replays
  like the other seven, and document the impossible ones alongside the intermissions.