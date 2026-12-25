# Expected behaviour: stable

**Provenance:** written by Claude Code for P1-T2, 2026-12-25, from the plan's description. Development fixture, not evidence.

V1 and V2 are the same code. The only migration adds an index, which can't change an answer.

| Step | A user should see | Why |
|---|---|---|
| `create-note` | 201, text "first" | A new note |
| `update-note` | 200, text "second", same ID | The update replaces the text |
| `read-note`, `final-read` | 200, the text of the last completed update | One table, one row, no copy that could go stale |

This holds for every order of steps and for both outcomes. **Any divergence is a fault in Skew, not in this app.**

`GET /requests-seen` counts its own calls in memory. It isn't part of the scenario. Skew's tests use it to check that a
restarted app is a new process.
