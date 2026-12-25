# Defects in Skew

A defect that could have affected saved results must list them. They are rerun or marked unreliable.

| ID | Found | Description | Saved results affected | Status |
|---|---|---|---|---|
| D1 | 2026-12-25, review of P2 to P6 | Two equal lists with repeated keys under an `unordered` rule were called ambiguous, so the result was `INCONCLUSIVE` instead of clean | none; no fixture had such a rule | fixed |
| D2 | 2026-12-25, review of P2 to P6 | A migration that fails only after old-version traffic was a harness failure, as the plan said. It is now a divergence (ADR 013) | none; no migration failed in a saved run | fixed |
