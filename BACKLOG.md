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

- [next] **Planning beyond the greedy beam.** Static triage of the nine unproven caves
  (`triage_cave`) found every one of them carries a gem source — the earlier diagnostic had
  misjudged cave N as impossible, but a butterfly is detonated by a falling object as well as
  by amoeba contact (cave D already scores that way). The unproven set is therefore uniformly
  hard-but-possible, with nothing impossible: the killers are fireflies (F, N), amoeba
  guidance (G, M), magic walls (H, O, P) and boulder pressure (K, L). Extend the solver's
  search (or its heuristics) until these can be pinned by verified completion replays like the
  other seven.