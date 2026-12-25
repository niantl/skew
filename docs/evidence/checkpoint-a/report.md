# Checkpoint A: feasibility

**Result: all eleven items are met** on the owner's computer, on 2026-12-25. The 40 runs used commit `commit.txt`.
The owner authorized P3 to P6 in advance, on the condition that this checkpoint passes.

| # | Requirement | Command or test | Result | Evidence |
|---|---|---|---|---|
| A1 | Real PostgreSQL, created and removed by Skew | `skew check`; 20 sessions in a row | PostgreSQL 18.7; nothing left | `../p1/sessions-in-a-row.txt` |
| A2 | Two runnable HTTP app versions | `fixtures/dev/address` | V1 stores text, V2 stores JSONB | `runs/` |
| A3 | R1 and R2 built independently | `exact_steps_for_the_address_scenario` | separate schemas, databases and containers; R2 has no transition | `../p2/verify.txt` |
| A4 | A genuine migration with a backfill | transitions `expand`, `backfill` | ran in every schedule | `runs/` |
| A5 | A faulty upgrade and its corrected twin | `faulty.yaml`, `corrected.yaml` | they differ in one migration step | `fixtures/dev/address/expected.md` |
| A6 | Detected by comparison alone | the scenario has no rule and no invariant | `read-address@v2 $.address value refs_agree` | `runs/01.txt` |
| A7 | 20 runs of each | `twenty-runs.sh` | faulty 20/20 with the same signature; corrected 20/20 clean; 0 inconclusive | `results.txt` |
| A8 | Clean state | runs 21 to 40 alternate; `plans_are_repeatable_and_leave_nothing_running` | same results in any order | `results.txt`, `../p2/docker.txt` |
| A9 | Reproduced from saved input | `the_address_defect_is_found_and_reproduced` | `reproduced` | `../p2/slice.txt`, `../p2/docker.txt` |
| A10 | Every injected fault is reported | `tests/docker_faults.rs` | 12 of 12 | `../p2/docker.txt` |
| A11 | Cost by stage | `timings.py` | below | `timings.txt` |

Zero failures in 20 runs supports only a failure rate below about 14% (one-sided 95% bound).

"Reference run fails, schedule succeeds" is tested with a scripted runner and not with Docker (`a_failure_is_never_clean`).

## Cost

One check of one schedule, with eight reference and control runs, takes 129 s (median of 40). Medians by stage: session start
28 s, two templates 10 s, clone 0.17 s, app start 3.1 s, readiness 0.16 s, migration 3.8 s, request 14 ms, removing containers
2.1 s, drop 0.13 s, final cleanup 9.3 s. Comparison takes less than 1 ms. A cold start, the first session after a restart, took
112 s in P1, against 38 to 64 s for the others.

Nearly all of it is Docker creating, starting and removing containers while the computer waits for its disk (86% I/O wait when
measured). At about 15 to 20 s for each schedule, 303 schedules would take well over an hour, so **the 15-minute target
is not reachable without the work planned for P7**.

## Problems on the way

- The laptop lost power during the first attempt. No result was lost, because none had been recorded yet.
- The script ended at run 11 because of its own bug: it treated "no finding" as an error. That run had finished clean. It was
  repeated and the first attempt is kept as `runs/11-not-counted.txt`.
