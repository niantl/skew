# Progress

**Approved phase: P1** (P1-T1 to P1-T8, authorized by the owner on 2026-12-25). P0 was accepted the same day.
**P2 is not approved.** It needs a separate written authorization from the owner.

| Task | Status | Commit | Evidence | Active time | Machine time |
|---|---|---|---|---|---|
| P0-T1 Check the environment | done | 2e83156 | `evidence/p0/environment.txt`, `environment-docker-down.txt` | not measured | not measured |
| P0-T2 Install what is missing | done | 2e83156 | `evidence/p0/toolchain.txt` | not measured | not measured |
| P0-T3 Test network isolation | done | 2e83156 | `evidence/p0/network.md`, `egress.md` | not measured | 60 s, final run |
| P0-T4 Test the database lifecycle | done | 2e83156 | `evidence/p0/database-pg18.md`, `database.md` | not measured | about 90 s per run |
| P0-T5 Create governance files | done | 2e83156 | `evidence/p0/permissions.md`, `ci-local.txt` | not measured | not measured |
| P1-T1 External commands | implemented | 7cfefb0 | `evidence/p1/verify.txt` | not measured | not measured |
| P1-T2 Fixtures | implemented | b2aa8e1 | checked by hand, no saved evidence | not measured | not measured |
| P1-T3 Scenario loading | implemented | 65a3730 | `evidence/p1/verify.txt` | not measured | not measured |
| P1-T4 Journal | implemented | 5b99a7b | `evidence/p1/verify.txt` | not measured | not measured |
| P1-T5 Compose allowlist | implemented | 10fbcc9 | `evidence/p1/verify.txt` | not measured | not measured |
| P1-T6 Session | partially verified: one test fails sometimes | 282a18d | `evidence/p1/verify.txt`, `verify-rest.txt` | not measured | 774 s with T7 |
| P1-T7 Databases | implemented | 282a18d | `evidence/p1/verify.txt` | not measured | see T6 |
| P1-T8 Cleanup | implemented | 846ae70 | `evidence/p1/verify-rest.txt` | not measured | not measured |

P1 acceptance: 20 sessions in a row left the computer's Docker resources unchanged (`evidence/p1/sessions-in-a-row.txt`).
An earlier attempt stopped after 19, when WSL restarted (`sessions-in-a-row-interrupted.txt`).

## Open problems

1. The owner answered the three "defend" questions in conversation on 2026-12-25. `docs/learning/P0.md`, which the owner
   writes, doesn't exist yet.
2. `app_without_ready_endpoint_times_out` fails when the app needs more than 3 s to start listening. The limit in the test is
   too short. Changing it needs the owner's approval (rule 2), so P1 isn't fully verified.
3. NOT VERIFIED: IPv6 isolation, native Linux, and the CI workflow on GitHub.
4. Cloning and dropping a database is much slower than the plan assumed, which puts the 15-minute target at risk (R3, U3).
5. WSL2 has 3.7 GiB of memory. That may limit parallel workers in P7.
6. A session takes about a minute on this computer, most of it Docker starting containers. This puts the 15-minute target
   at risk.
7. WSL restarted four times on 2026-12-25 while P1 was being tested. The cause is unknown.
