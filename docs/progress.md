# Progress

**Approved phase: P1** (P1-T1 to P1-T8, authorized by the owner on 2026-12-25). P0 was accepted the same day.
**P2 is not approved.** It needs a separate written authorization from the owner.

| Task | Status | Commit | Evidence | Active time | Machine time |
|---|---|---|---|---|---|
| P0-T1 Check the environment | done | uncommitted | `evidence/p0/environment.txt`, `environment-docker-down.txt` | not measured | not measured |
| P0-T2 Install what is missing | done | uncommitted | `evidence/p0/toolchain.txt` | not measured | not measured |
| P0-T3 Test network isolation | done | uncommitted | `evidence/p0/network.md`, `egress.md` | not measured | 60 s, final run |
| P0-T4 Test the database lifecycle | done | uncommitted | `evidence/p0/database-pg18.md`, `database.md` | not measured | about 90 s per run |
| P0-T5 Create governance files | done | uncommitted | `evidence/p0/permissions.md`, `ci-local.txt` | not measured | not measured |

## Open problems

1. The owner answered the three "defend" questions in conversation on 2026-12-25. `docs/learning/P0.md`, which the owner
   writes, doesn't exist yet.
2. Nothing is committed, so evidence records say "uncommitted" instead of naming a commit.
3. NOT VERIFIED: IPv6 isolation, native Linux, and the CI workflow on GitHub.
4. Cloning and dropping a database is much slower than the plan assumed, which puts the 15-minute target at risk (R3, U3).
5. WSL2 has 3.7 GiB of memory. That may limit parallel workers in P7.
