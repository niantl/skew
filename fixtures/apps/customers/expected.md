# Expected behaviour: customers

**Provenance:** `synthetic_planted` without a defect. Written by Claude Code for P7-T1, 2026-12-25. The reference workload of section 23.5
of the plan: 3 setup, 4 explored and 2 final operations, 1,000 rows, 303 schedules.

The migration moves the address from text to JSONB. A trigger keeps the new column up to date whenever the old one is written, so writes
by V1 reach V2. V2 writes both columns, so its writes reach V1.

A user always sees their last saved `address`, whichever version answers and in every order of steps. **No divergence is expected.**
