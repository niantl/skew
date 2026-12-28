# Checkpoint B: decision record

Engine `1cd3fc6` (tag `engine-b1`), protocol `protocol-v1`. Recompute the numbers of thresholds 3 to 6 with

    python3 bench/analysis/score.py bench/results/2026-12-26-1cd3fc6

**Result of the rule in 23.3 on the available evidence: STOP** (thresholds 4 and 5 both fail). The private `skew-sealed` set doesn't exist,
so threshold 2 can't be judged, and GO and PROVISIONAL GO are not available.

| # | Threshold | Needed for GO | Measured | Result |
|---|---|---|---|---|
| 1 | Harness failures counted as success | 0 | 0 known. All 12 injected faults were reported as failures, and so were the real ones below | pass |
| 2 | Planted defects detected | 10 of 12, and 5 of 6 sealed | 6 of 6 available (95% interval 54% to 100%); 0 sealed exist | **undecided** |
| 3 | Controls with an unexplained divergence | at most 1 of 24; 22 must count | 0 of 18 that count (0% to 19%); 19 ran, 1 never counts by design | **undecided**, too few controls |
| 4 | Defects missed by the baseline tool and by invariants | 3, of 2 mechanisms | 1 (`late-backfill`), of 1 mechanism | **fail** |
| 5 | Exploration, part one: found only by exhaustive exploration | 2 | 0. The seven fixed schedules found all 9 | **fail** |
| 5 | Exploration, part two: systematic against random order | not worse | 0.926 against a median of 0.907; found within 10%, 25%, 50%: 7, 9, 9 against 7, 8.5, 9 | pass |
| 6 | Historical defects detected | 2 of 3 | 3 of 3 (29% to 100%), on Skew's first run on them | pass |
| 7a | Reference workload, median of 5 | 15 min | `customers` 9.5 min (9.1 to 11.9), `orders` 9.8 min (8.3 to 10.5); all 303 schedules valid in every run | pass |
| 7b | Pilot apps integrated within 8 hours each | 2 of 3 | 2 of 3: ackify (99 of 99 schedules valid) and keeper.sh (42 of 42). giga_agent is blocked by memory | pass |
| 8 | Relevant migrations in the sample | 3 of 30, advisory | 5 of 30 (7% to 34%) | met |

## What could still change the result

Only the sealed set. It counts for thresholds 4 and 5, and would have to supply at least 2 defects that the fixed schedules miss and at least 2 that
the baseline tool misses, with a second mechanism among them.

## Caveats, in both directions

- **For Skew:** the baseline tool needs expected values written by hand. Claude Code wrote them and knew the defects by then, which favours the baseline.
  Skew derives its expectations from reference runs.
- **For Skew:** `late-backfill` depends on when a request arrives between two steps. The baseline tool doesn't try such an order.
- **Against Skew:** the planted defects, the controls, the baseline adapter and Skew have one author. This is an internal holdout, not independent validation.
- **Against Skew:** real apps need rules. ackify needed 10 and keeper.sh 18.
- **Against Skew:** 17 confirmed findings for ackify come from one or two causes. A reader has to work that out.
- The static verifier and the apps' own tests were not executed as baselines. They could only lower the count of threshold 4, which already fails.

## False positives, misses and inconclusive results

- **False positive:** the first run of keeper.sh (`docs/evidence/p9/keeper-first-run.txt`). A background job fills in fields, and a rollout step gives it time to
  finish. The delay is the same each time, so 3 reruns don't reveal it. Rules for these fields were added afterwards.
- **Intended change reported as a divergence:** the full run of keeper.sh, 2 confirmed findings (1 is downstream), 3 of 3 reruns each. Its migration switches meeting links
  off for calendars that exist already; new calendars follow another setting. The project has a test for this
  (`existing-calendars-keep-meeting-links-off`), so it is no defect. `expected.md` predicted no divergence and was wrong; it stays as it is.
- **Miss:** ackify 1.3.11 answers 500 when it adds a signer again after the migration. This was confirmed by hand
  (`docs/evidence/p9/ackify-by-hand.txt`). The scenario doesn't send that request, so Skew can't see it.
- **Inconclusive:** `undefined-order` as intended; 1 of 204 schedules of `nullable-column` (a connection timed out in a migration, seen in 0 of 3 reruns).

## Harness failures during the evaluation

All were reported as failures, none as a pass. The logs are in `docs/evidence/p10/`.

| Run | What happened | Then |
|---|---|---|
| `declared-rounding`, `random-token`, `random-uuid` | Removing containers failed (60 s limit, or already in progress) | Run again, clean |
| keeper.sh | PostgreSQL was not reachable in time | Run again, 42 of 42 valid |
| 10% rerun of `name-split.faulty` | A setup request got no answer in time, 0 of 21 run | Run again: 21 of 21 the same |
| 10% rerun of `partial-dual-write.faulty` | App starts took over 60 s, 3 of 21 valid; 1 of those 3 was inconclusive instead of a divergence, because its confirmation runs failed too | Run again: 21 of 21 the same |
| Four shutdowns of the computer | The run in progress was lost | Continued |

**Repeatability:** a random 10% of the schedules was run again for every fixture and both pilot apps, 501 in total. All completed reruns gave the same findings.

## Performance

4 processors, 3.8 GB of memory in WSL2 (about 1.4 GB free), Docker 29.9.3, 2 workers, images built before. Evidence: `docs/evidence/p7/`.

| Workload | Before P7 | After |
|---|---|---|
| 30 schedules of `customers`, one run each | 751 s | 163 s with 1 worker, 190 s with 2, 237 s with 3 |
| 303 schedules | not measured | 9.5 min and 9.8 min |
| 2,116 schedules, stopped after 15 min | not measured | 518 run (24%) |

The gain comes from reusing read-only containers (ADR 012). Other services get new containers: keeper.sh took 32 min for 42 schedules.
The scaling to 1, 2 and 3 workers was measured with 30 schedules, not with five full runs each, as the plan asks.
Finding, confirming and explaining divergences makes the faulty fixtures 6% to 27% slower than their corrected versions (one run each).

## Deviations from the protocol

- No sealed set. 18 countable controls instead of 24.
- The scoring script counted `undefined-order` as a control. `expected.md` says it never counts. Corrected after the results were known; it lowers the count.
- The rerun script first showed a rerun without any answer as "0 different". Corrected; such reruns are repeated.

## Decision

**STOP, accepted by the owner in writing on 2026-12-28**, under the original criteria and on the available evidence. No threshold was changed.

- The research hypothesis, that exploring the orders of a rollout finds defects which simpler methods miss, was **not** supported: 0 of 9 defects needed
  exhaustive exploration, and 1 of 9 was missed by the existing tool.
- Thresholds 2 and 3 stay undecided. They are neither passed nor failed.
- STOP ends the research roadmap: P11 to P16 will not be carried out as planned. The owner separately authorized a limited phase that finishes the
  existing software for publication. That phase changes no result in this record.
