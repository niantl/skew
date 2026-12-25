# Test integrity

A failing test may be changed only if the test itself is wrong. Each change needs the owner's approval, its
own commit and a row here. Ignored tests count as failures at gates; `scripts/verify.sh` enforces that.
Skipped checks are reported as `SKIP`, never as passes.

| Date | Test | Change | Why the test was wrong | Approved by | Commit |
|---|---|---|---|---|---|
| 2026-12-25 | `app_without_ready_endpoint_times_out` | Time limit in the test raised from 3 to 20 s; also checks that the app runs and answers `/health` | The app sometimes needs more than 3 s to start listening, so the last answer was a closed connection and not the expected 404. Failed run: `evidence/p1/verify.txt` | owner | this row's commit |
| 2026-12-25 | `a_failed_migration_is_the_scenarios_fault_only_if_it_always_fails` | A migration that fails only after traffic now gives exit code 1, not 4; more cases added | It tested the plan's old rule, which the owner replaced with ADR 013 | owner | this row's commit |
| 2026-12-25 | `nothing_is_left_for_the_next_process` | Counts living processes, not every entry in `/proc`; still expects exactly 2 | New test that had never passed or been committed. It counted the killed process, which stays as a zombie, as ADR 012 says. State `Z` was checked by hand. Failed run: `evidence/p7/tests/new-paths.txt` | not asked: corrected before its first commit, for the owner to review | first commit of the test |

P0 experiment scripts were corrected while being written; those corrections are
listed in `evidence/p0/network.md` and `evidence/p0/database.md`.
