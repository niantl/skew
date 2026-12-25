# Evaluation protocol, version 1

Frozen by the Git tag `protocol-v1`, before the comparison engine was developed beyond the strict version of P2. A later change
needs a new version, a reason, and a statement of which results had already been seen.

**Seen before this version was frozen:** only the `address` development fixture and its corrected twin, at Checkpoint A.

The sections keep their numbers from the implementation plan, so a rule is cited as, for example, "protocol 22.4 rule 7". Where this
text and the plan differ, this text applies to the evaluation.

## Rules added here

1. **Allowed comparison rules** are the eight kinds in 13.4 and no others. A fixture's rules describe its API, not its defect.
2. **Exploration order** is generation order unless a comparison of orders is being made. Orders and the tie-break are in 14.1.
3. **Budgets** for comparing orders are 10%, 25% and 50% of each fixture's legal schedules, rounded up. Seeds are 1 to 20.
4. **References** R1 and R2 run three times each. A finding counts only if three more runs confirm it.
5. **Time limit** for one baseline tool: 60 minutes of setup for each fixture, recorded.
6. **Inconclusive** counts as not detected for a defect, and as not counted for a control (coverage rule in 23.2).
7. **Threshold 1** blocks every GO while it fails. The defect is repaired, affected evidence is marked invalid in
   `docs/defects.md`, the affected experiments are rerun, and the threshold is evaluated again.
8. **Machine.** Every timing states the machine, its load, the sample size, median, 95th percentile and maximum.
9. **Interrupted runs** are repeated and listed. They are never counted and never silently dropped.

### 13.4 Rules

| Rule | Meaning |
|---|---|
| `identity: <namespace>` | Values map one-to-one within the namespace |
| `timestamp: {not_before: <operation or run_start>}` | Valid RFC 3339 time and, if given, not earlier than that event, with a 2-second tolerance |
| `format: <pattern>` | Both values match the pattern |
| `unordered: {key: <path>}` | Lists match by key; `key` may be omitted only for lists of plain values |
| `same_number` | Same decimal value, any notation |
| `ignore` | Not compared. Needs a reason and is always reported |
| `view` | Per-version mapping to a common shape |
| `expected` | Intended difference with a reason and a relation that must still hold |

Relations for `expected`: `equals_serving_reference`, `equals_v1`, `equals_v2`.

Each use of a rule that hides a strict difference is counted and reported. Unused rules produce a warning. Skew may suggest a rule but never applies one by itself.

### 14.1 Exploration orders

- **Exhaustive:** generation order. The correctness baseline.
- **Systematic:** greedy interaction coverage. For each pair of operations, including setup and probes, a feature records the phase and version of both. Repeatedly pick the schedule with the most features not yet seen. Break ties by the schedule's text form.
- **Random:** a Fisher-Yates shuffle using ChaCha8 and a recorded seed, without replacement.
- **Fixed:** the scenarios below, used as a baseline.

Greedy ordering is quadratic in the number of schedules. Above 5,000 schedules it applies to a seeded sample of 5,000, and the report says so.

### 14.2 Fixed scenarios

With `h = ceil(n/2)`, for the standard four transitions:

| ID | Schedule |
|---|---|
| FS1 | All operations in P0 |
| FS2 | All operations in P4 |
| FS3 | First `h` in P0, the rest in P4 |
| FS4 | All in P3, alternating V1, V2 |
| FS5 | All in P3, alternating V2, V1 |
| FS6 | First `h` in P2 on V2, the rest in P3 on V1 |
| FS7 | Abort: first `h` in P3 on V2, the rest after the abort on V1 |

These are deliberately strong. FS4 catches the address bug.

## 22. Benchmark method

### 22.1 Case sets

| Set | Contents | Kept in |
|---|---|---|
| Development | 6 planted defects with corrected twins | `fixtures/dev` |
| Sealed | 6 planted defects with corrected twins | `skew-sealed` |
| Controls | 12 legitimate changes, plus the 12 corrected twins | `fixtures/controls` |
| Historical | Up to 3 documented defects | `fixtures/historical` |
| Pilot | 3 real migrations | `bench/` |
| Held-out | Real migrations for P14 | listed in the protocol, not opened |

### 22.2 Provenance

Each case has one label: `authentic_historical_version`, `faithful_minimal_reproduction`, `synthetic_planted` or `previously_unknown`. Results are never added across labels.

### 22.3 Mechanism mix, fixed in advance

| Mechanism | Development | Sealed |
|---|---|---|
| Stale read after backfill | 1 | 0 |
| Incomplete dual write | 1 | 0 |
| Wrong transformation | 1 | 0 |
| Wrong default | 1 | 0 |
| Placement-dependent | 1 | 1 |
| Representation mismatch | 1 | 1 |
| Information loss | 0 | 1 |
| Rollback incompatibility | 0 | 1 |
| Relationship mapping | 0 | 1 |
| Version interaction | 0 | 1 |

### 22.4 Integrity rules

1. Freeze selection rules, mechanism mix, fixed scenarios, exploration order, allowed comparison rules, budgets, seeds and decision rules in P3, before the comparator is developed further.
2. Write and commit each fixture's expected behaviour before its first Skew run.
3. Write sealed fixtures in a separate session that has only the fixture template and mechanism list. Commit only their hashes.
4. Record every exposure of sealed or held-out material: who, when, why.
5. A build check fails if a fixture name appears in `src/`.
6. Keep first results permanently, including bad ones.
7. If the comparator changes after the sealed set is opened, that set becomes development data.
8. A fixture's rules describe its API, not its defect. Each rule has a reason.

**Limitation.** The same owner and the same AI assistant will probably write or see both sets. This is an internal holdout, not independent validation. A classmate or mentor could write some sealed cases, but nothing depends on it.

### 22.5 Baselines

| Baseline | Applies to |
|---|---|
| Each version's own tests | All fixtures |
| Static verifier (Expand-Contract Verification) | Changes and frameworks it supports |
| migration-safety-checker | Scenarios it can express |
| Fixed scenarios with general invariants | All fixtures |
| Fixed scenarios with comparison | All fixtures |
| Random exploration with comparison | All fixtures |

- An unsupported case is `not_applicable`, never a miss.
- Each tool gets up to 60 minutes of setup per fixture and its recommended configuration. The time is recorded.
- General invariants are written from the API description, before the defect is known to their author, with at most five per fixture.
- Static tools and runtime tools answer different questions. Reports say which.

### 22.6 Ablation

| Component | On | Off | Measured in |
|---|---|---|---|
| Comparison | comparison | general invariants only | P10 |
| Transition exploration | exhaustive | fixed scenarios | P10 |
| Version assignment | all assignments | "V1 until stopped" and "V2 once available" | P10 |
| Invariants | on | off | P10 |
| Minimization | on | off | P11, P14 |
| Search optimizations | on | exhaustive | P15 |

Minimization and optimizations don't exist at Checkpoint B, so they can't be judged there. No decision at B depends on them.



### 23.2 Checkpoint B: value (end of P10)

| # | Threshold | GO | PROVISIONAL GO |
|---|---|---|---|
| 1 | Harness failures counted as success | 0 | 0 |
| 2 | Planted defects detected without defect-specific rules; inconclusive counts as not detected | ≥ 10 of 12 and ≥ 5 of 6 sealed | same |
| 3 | Controls with an unexplained divergence | ≤ 1 of 24, with the coverage rule | same |
| 4 | Defects missed by applicable baselines and general invariants | ≥ 3 over ≥ 2 mechanisms | same |
| 5 | Exploration value (23.4) | pass | same |
| 6 | Historical defects detected | ≥ 2 of 3 | ≥ 1, with conditions |
| 7a | Reference workload, end to end | ≤ 15 min | ≤ 30 min |
| 7b | Pilot apps integrated within 8 hours each | ≥ 2 of 3 | ≥ 1 of 3, with conditions |
| 8 | Relevant migrations in the sample | ≥ 3 of 30, advisory | advisory |

**Coverage rule for threshold 3.** A control counts only if its references are stable and at least 95% of its scheduled runs are valid. At least 22 of 24 must count. Unexplained divergences plus uncounted controls may not exceed 3.

**Conditions for threshold 6.** A logged search of at least 8 hours found fewer than three suitable cases, and every suitable case was detected except where no more than one was inconclusive. If a suitable case ran validly and Skew **missed** it, PROVISIONAL GO isn't available.

A case is suitable if it involves two versions, HTTP-visible wrong data, PostgreSQL or behaviour that can be reproduced faithfully on it, sequential steps, and a public description of cause and effect.

**Conditions for threshold 7.** The two parts are judged separately, and **neither can excuse the other.**

- **7a:** more than 30 minutes fails.
- **7b:** with one app integrated, at least one other must have a specific identified blocker and an estimate of at most 8 more hours. Zero of three fails.

**Small samples.** 95% confidence intervals: 10 of 12 is 52% to 98%; 5 of 6 is 36% to 99.6%; 1 of 24 is 0.1% to 21%; 3 of 30 is 2% to 27%. These thresholds are engineering judgements, not statistical proof. Finding no new defect in the pilot counts neither way: 0 of 3 fits a true rate as high as 71%.

### 23.3 Decision rule


```text
if 1 fails and can't be fixed:                          STOP
if 4 fails and 5 fails:                                 STOP
if 2 fails: one fix and one new sealed set allowed; if it fails again, STOP
if 3, 4 or 5 fails:                                     PIVOT
if 7a or 7b is below its PROVISIONAL limit:             PIVOT
if 6 fails and PROVISIONAL conditions aren't met:       PIVOT
if 6, 7a or 7b is only at PROVISIONAL level:            PROVISIONAL GO
otherwise:                                              GO
```

| Decision | Meaning |
|---|---|
| **GO** | Continue with P11 |
| **PROVISIONAL GO** | At most four weeks, covering the missing evidence and P11 work that doesn't depend on it. No flagship claims. Then decide again: GO, PIVOT or STOP |
| **PIVOT** | Name the failed assumption and test one alternative for at most three weeks |
| **STOP** | Publish the benchmark, measurements and negative result |

| Failed | Pivot |
|---|---|
| 5 | Simple comparison tool with fixed scenarios |
| 3 | Narrow to one framework or API style |
| 4 | Exploration with invariants |
| 6 | One more limited search, then reconsider the audience |
| 7a | Fewer schedules with honest coverage, or faster resets checked against the baseline |
| 7b | Reuse existing test suites as workloads |

A pivot that shows no added value after three weeks becomes STOP.

### 23.4 Threshold 5, fixed in advance

**Part one.** At least two defects are detected by exhaustive exploration with comparison and missed by all seven fixed scenarios with comparison. At least one comes from the sealed or historical set.

**Part two.** Systematic order performs at least as well as median random order.

- **Fixtures:** all planted and historical defects that exhaustive exploration detects. `N` is their number.
- **Budgets:** 10%, 25% and 50% of each fixture's legal schedules, rounded up.
- **Seeds:** 1 to 20, chosen now.
- **D(order, b):** number of fixtures detected within budget `b`.
- **Score:** `A(order) = [D(10%) + D(25%) + D(50%)] / (3N)`. Each budget has equal weight.
- **Pass** if both hold:
  1. `A(systematic) ≥ median over seeds of A(random)`
  2. At every budget, `D(systematic, b) ≥ median D(random, b) − 1`

No single budget may be quoted as the headline result. All three are always shown.

**Time to first detection** is reported separately, as the position of the first detecting schedule divided by the number of legal schedules. Undetected fixtures are shown as such and not averaged in.

**Offline evaluation.** The exhaustive run already holds each schedule's result, so orders are scored by looking results up. This is valid only if results are deterministic. A random 10% of schedules is therefore rerun. If any result differs, that fixture's orders are scored with real runs.

### 23.5 Reference workload, fixed in advance

| Item | Value |
|---|---|
| Setup, explored operations, probes | 3, 4, 2 |
| Transitions | expand, start_v2, backfill, stop_v1 |
| Outcome | complete only |
| Legal schedules | **303, all of which must run** |
| Rows | 1,000 per table, created by one bulk setup operation |
| Apps | `customers` (Python) and `orders` (Node.js); each must meet the limit |
| Valid runs | ≥ 95% |
| Time | From starting the command to its exit: images already built; includes session start, templates, references, setup, probes, comparison, confirmation and cleanup |
| Workers | Chosen and frozen in P7, before Checkpoint B |
| Hardware | CPU, memory, Windows, WSL2 and Docker versions, WSL2 limits |
| Repeats | 5; the median is judged and all five are reported |

Image build and first-time setup are reported separately. A 6-operation workload (2,116 schedules) is reported beside it with its real coverage.

At an assumed 3.1 s per schedule, 303 schedules take 15 min 39 s before any overhead. **The target therefore needs faster restarts or parallel workers.** Whether it can be met is unknown.

Every report shows: legal schedules, executed schedules, coverage, valid, inconclusive, time to first finding, total time and setup time.

