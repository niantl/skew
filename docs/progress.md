# Progress

**Checkpoint B: STOP**, accepted by the owner on 2026-12-28 (`evidence/checkpoint-b/decision.md`). P11 to P16 are not carried out.

**Approved phase: finalization (F)**, a limited phase to finish the existing software for publication: decision record, ackify report, CLI and error
messages, quick start, README, demonstration, CI and licensing, checks before publication. No new architecture, no new evaluation campaign.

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
| P2-T8 Checkpoint A | **passed** | 4cc115a | `evidence/checkpoint-a/report.md` | not measured | 87 min |
| P3-T1, T2 Protocol and fixture-name check | verified | cf9ebf7, f24b8a6 | `evidence/p3/fixture-names.txt` | not measured | not measured |
| P3 Private `skew-sealed` repository | not done, the owner creates it | - | - | - | - |
| P4-T1 to T4 Schedules, orders, `skew plan` | verified | f24b8a6 | `evidence/p4/`, `evidence/p6/docker-rerun.txt` | not measured | not measured |
| P5-T1 to T6 Rules, identities, judgement | verified | f24b8a6 | `evidence/p5/mutations.txt` (12 of 12 caught; first run 11) | not measured | not measured |
| P6-T1 to T6 Explore, attribute, invariants, reports | verified | f24b8a6 to 258f77e | `evidence/p6/` | not measured | 48 min for both exhaustive checks |
| P7-T1 Reference workload | verified: 5 full runs per app | 1cd3fc6 | `evidence/p7/reference-b1/` | not measured | 1 h 40 min |
| P7-T2, T4 Workers, reuse, support services, login | verified | 1cd3fc6 | `evidence/p7/engine-b1/` | not measured | 65 min |
| P7-T3 Measure and freeze | partially verified: 2 workers frozen; scaling measured with 30 schedules, not with full runs | 1cd3fc6 | `evidence/p7/scaling-30/` | not measured | not measured |
| P8-T1 to T3 Runner, planted defects, controls | executed: 6 of 6 detected, 0 of 18 controls with a divergence | - | `../bench/results/2026-12-26-1cd3fc6/` | not measured | about 5 h |
| P8-T4 Sealed defects | not done, needs `skew-sealed` from the owner | - | - | - | - |
| P9-T1, T2 Historical cases | executed: 3 of 3 detected | - | `../bench/results/2026-12-26-1cd3fc6/`, `evidence/p9/historical-by-hand.txt` | not measured | 10 min |
| P9-T3 Sample of real migrations | executed: 5 of 30 relevant | - | `../bench/protocol/sample.md` | not measured | - |
| P9-T4 Baselines | partially: migration-safety-checker executed (8 of 9 detected); static verifier and app tests not executed | - | `../bench/results/baselines/` | not measured | 9 min |
| P9-T5 Pilot apps | executed: ackify and keeper.sh in full; giga_agent blocked by memory | - | `../bench/results/2026-12-26-1cd3fc6/`, `../bench/protocol/pilot-log.md` | see pilot log | 48 min |
| P10 Checkpoint B | executed; the rule gives **STOP** on the available evidence; accepted by the owner on 2026-12-28 | - | `evidence/checkpoint-b/decision.md` | - | - |
| F-T1 Decision and test approval recorded | verified | 2c6a3b7, 6714237 | `evidence/checkpoint-b/decision.md`, `evidence/finalize/mutant-wipe.txt` | not measured | 3 min |
| F-T2 ackify investigated and reported | verified by hand; sent as [issue 32](https://github.com/kOlapsis/ackify/issues/32), not confirmed by the maintainers | - | `evidence/ackify/` | not measured | 5 min |
| F-T3 CLI messages, progress, estimate | verified: 214 of 214 tests, with Docker | 8c41442 | `evidence/finalize/suite/` | not measured | 72 min |
| F-T4 to F-T6 Quick start, README, demonstration | verified on this computer: install from a fresh clone, demonstration | - | `evidence/finalize/demo.txt` | not measured | 7 min |
| F-T7 CI, licence, release preparation | verified: the workflow passed on GitHub, with the demonstration ([run](https://github.com/niantl/skew/actions/runs/52493292468)) | - | `RELEASE.md` | not measured | - |

P1 acceptance: 20 sessions in a row left the computer's Docker resources unchanged (`evidence/p1/sessions-in-a-row.txt`).
An earlier attempt stopped after 19, when WSL restarted (`sessions-in-a-row-interrupted.txt`).

P6 acceptance: all 60 schedules of both `address` rollouts ran. The faulty one shows 2 divergences in 3 schedules each, as
`expected.md` predicts, and the corrected one shows none.

Docker tests of P6: the complete run on 1a80677 had 2 failures (`docker-all-two-failures.txt`): a leftover flag in a test, and one
`docker create` that took over 60 s, whose cause is unproven. After the fix, all library tests and the end-to-end test passed on
258f77e (`docker-rerun.txt`). The cleanup, executor and fault tests were not repeated on that commit.

## Open problems

1. The owner answered the three "defend" questions in conversation on 2026-12-25. `docs/learning/P0.md`, which the owner
   writes, doesn't exist yet.
2. Closed: the test time limit that made one P1 run fail was corrected with approval (`test-integrity.md`).
3. NOT VERIFIED: IPv6 isolation, macOS, and the full Docker suite on native Linux. CI on GitHub covers the checks and the demonstration.
4. Closed: cloning is slower than assumed, but the 15-minute target is met (9.5 and 9.8 min).
5. WSL2 has 3.7 GiB of memory. That may limit parallel workers in P7.
6. Closed: a session still takes about a minute to start, which the measured 15-minute target includes.
7. The development computer often shuts down without warning. Long measurements must therefore be able to continue after a restart.
8. P4 to P6 are one commit instead of one per task, because they were written together and share types.
9. Nobody but their author has reviewed P2 to P6.
10. Published on 2026-12-29. Open: an answer to the ackify report ([issue 32](https://github.com/kOlapsis/ackify/issues/32)).
11. The evaluated engine is `engine-b1` (1cd3fc6). Later changes touch messages, progress output and the time estimate, not how schedules run or are compared.
