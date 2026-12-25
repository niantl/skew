# Summary, 2026-12-25

**All P0 tasks are done and every acceptance criterion is met. P1 hasn't been started and isn't authorized.**

**What changed the design**
- The plan's network let an app reach the Docker VM, and let it out through PostgreSQL if `dblink` was installed. The layout
  approved in ADR 007 closed both in testing.
- Docker silently accepts a misspelled isolation option. Skew must check the result and stop if it's wrong.
- A cloned database loses its access restrictions, so Skew must set them on every clone.
- One clone and drop takes about 1.0 to 1.4 s on PostgreSQL 18, which puts the 15-minute target at risk.

**Not verified:** IPv6 isolation, native Linux, and the CI workflow on GitHub.

**Needed from you:** your "defend" answers written in `docs/learning/P0.md`, a decision on committing, and written authorization for P1.

Details: `P0_COMPLETION_REPORT.md`.
