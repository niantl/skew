# Progress

**Approved phases: P2 to P6** (authorized by the owner on 2026-12-25, if P1's full verification passes). Checkpoint A at the
end of P2 is a technical gate: if a mandatory criterion fails, stop. **P7 is not approved.**

| Task | Status | Commit | Evidence | Active time | Machine time |
|---|---|---|---|---|---|
| P0-T1 Check the environment | done | 2e83156 | `evidence/p0/environment.txt`, `environment-docker-down.txt` | not measured | not measured |
| P0-T2 Install what is missing | done | 2e83156 | `evidence/p0/toolchain.txt` | not measured | not measured |
| P0-T3 Test network isolation | done | 2e83156 | `evidence/p0/network.md`, `egress.md` | not measured | 60 s, final run |
| P0-T4 Test the database lifecycle | done | 2e83156 | `evidence/p0/database-pg18.md`, `database.md` | not measured | about 90 s per run |
| P0-T5 Create governance files | done | 2e83156 | `evidence/p0/permissions.md`, `ci-local.txt` | not measured | not measured |
| P1-T1 External commands | verified | 7cfefb0 | `evidence/p1/verify-final.txt` | not measured | not measured |
| P1-T2 Fixtures | implemented | b2aa8e1 | checked by hand, no saved evidence | not measured | not measured |
| P1-T3 Scenario loading | verified | 65a3730 | `evidence/p1/verify-final.txt` | not measured | not measured |
| P1-T4 Journal | verified | 5b99a7b | `evidence/p1/verify-final.txt` | not measured | not measured |
| P1-T5 Compose allowlist | verified | 10fbcc9 | `evidence/p1/verify-final.txt` | not measured | not measured |
| P1-T6 Session | verified | 282a18d | `evidence/p1/verify-final.txt` | not measured | 774 s with T7 |
| P1-T7 Databases | verified | 282a18d | `evidence/p1/verify-final.txt` | not measured | see T6 |
| P1-T8 Cleanup | verified | 846ae70 | `evidence/p1/verify-final.txt` | not measured | not measured |
| P2-T1 to T6 Run, compare, replay one schedule | verified | fa58cb9 | `evidence/p2/` | not measured | not measured |
| P2-T7 Fault injection | verified | faf54c8 | `evidence/p2/faults.txt`, `docker.txt` | not measured | 1009 s |
| P2-T8 Checkpoint A | **passed** | next commit | `evidence/checkpoint-a/report.md` | not measured | 87 min |

P1 acceptance: 20 sessions in a row left the computer's Docker resources unchanged (`evidence/p1/sessions-in-a-row.txt`).
An earlier attempt stopped after 19, when WSL restarted (`sessions-in-a-row-interrupted.txt`).

## Open problems

1. The owner answered the three "defend" questions in conversation on 2026-12-25. `docs/learning/P0.md`, which the owner
   writes, doesn't exist yet.
2. Closed: the test time limit that made one P1 run fail was corrected with approval (`test-integrity.md`).
3. NOT VERIFIED: IPv6 isolation, native Linux, and the CI workflow on GitHub.
4. Cloning and dropping a database is much slower than the plan assumed, which puts the 15-minute target at risk (R3, U3).
5. WSL2 has 3.7 GiB of memory. That may limit parallel workers in P7.
6. A session takes about a minute on this computer, most of it Docker starting containers. This puts the 15-minute target
   at risk.
7. The development computer often shuts down without warning. Long measurements must therefore be able to continue after a restart.