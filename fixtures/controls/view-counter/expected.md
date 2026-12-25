# Expected behaviour: view-counter

**Provenance:** written by Claude Code for P6-T3, 2026-12-25, from sections 12.5 and 16.5 of the plan. Control fixture for Skew's
own checks, not independent evidence.

V1 and V2 are the same code, and the only migration adds an index. Reading a note counts the view in the note's row. The
count isn't part of any response.

| File | What should happen | Why |
|---|---|---|
| `undeclared.yaml` | Rejected with exit code 3, naming `final-read` | The probe changes a table and nobody said so |
| `acknowledged.yaml` | Runs, finds no divergence, and the report names `final-read` with its reason | The change is declared |
| `invariants.yaml` | `never-viewed` is violated by V1 alone, so it needs no rollout. `text-present` holds. `writes`, `slow` and `broken` are inconclusive, never a pass. `after-index` is not checked in R1 | One invariant for each way a check can end |
