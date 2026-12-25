# Skew Implementation Plan

> **For agentic workers:** don't start until the owner has approved this plan **and** named the phase to run. Then REQUIRED SUB-SKILL: use superpowers:subagent-driven-development or superpowers:executing-plans, one phase at a time. Steps use checkbox (`- [ ]`) syntax. Never continue into the next phase without the owner's approval.

**Goal:** Build a command-line tool that finds unexpected changes in application behaviour caused by a rolling deployment, by comparing mixed-version runs with runs that had no rollout.

**Architecture:** A black-box replay controller. It starts clean app containers and a clean PostgreSQL database for every schedule, sends HTTP operations, runs migrations as opaque commands, records everything, and compares the traces afterwards.

**Tech stack:** Rust (blocking, no async in our code), PostgreSQL 18, Docker Compose, YAML scenarios, JSON traces. Demo apps in Python and Node.js.

**Spec:** Part I of this document. It is self-contained and replaces the earlier design files.

**Status:** plan for independent technical review, 24 December 2026. Nothing has been implemented.

## Contents

- **Part I. Specification:** sections 1 to 22
- **Part II. Evaluation and checkpoints:** section 23
- **Part III. Implementation phases:** section 24
- **Part IV. Governance, learning, risks and delivery:** sections 25 to 35

## Global constraints

Every task includes these.

- Rust edition 2024 on stable; exact version pinned in `rust-toolchain.toml`. No async runtime in our code. No `unsafe`.
- Linux only (WSL2 Ubuntu and Linux CI).
- No option to supply a database address. No global Docker cleanup.
- An error, timeout or missing result never becomes a pass.
- Generation and comparison are pure and need no Docker.
- No fixture names in `src/`.
- New dependencies, traits or services need an ADR.
- Tests come first. One task per commit, with the task ID in the message.

## Review focus

Inputs most likely to surprise a real user. Each has a test in the named task.

| Input | Expected behaviour | Task |
|---|---|---|
| The app runs migrations when it starts | Detected, because the schema changed before the first operation; rejected with an explanation | P2-T3 |
| Two Skew runs at the same time | Neither affects the other | P1-T6 |
| An HTML error page, invalid JSON or an empty 204 | Compared as text or empty; no crash | P2-T2 |
| Timestamps without a time zone | The timestamp rule fails with a clear message instead of guessing | P5-T3 |
| The scenario is stored under `/mnt/c` | Warns that it will be slow and permissions may not work | P1-T3 |

---

# Part I. Specification

## 1. Executive summary

During a rolling deployment, old and new versions of an app share one database. Each version can pass its tests, and the migration can succeed, while users still see wrong data. Skew looks for those failures without needing a handwritten check for each one.

It runs the same operations three ways: only on the old version, only on the new version, and across a rollout. If the rollout changes what users see in a way neither pure version explains, Skew reports it, tests which factors are necessary for it, and saves a replay file.

Whether this idea adds enough value is **unproven**. The plan therefore validates before it builds: Checkpoint A tests feasibility, and Checkpoint B decides GO, PROVISIONAL GO, PIVOT or STOP. Phases after Checkpoint B are conditional.

## 2. Mission

Give backend, database and platform engineers credible evidence about whether a deployment transition changes application behaviour, and state plainly what was not checked.

Priorities, highest first: defensible contribution, correct execution and comparison, finding what other approaches miss, reproducibility, minimization, meaningful benchmarks, usability, visualization.

## 3. Problem statement

**Running example.** Version 1 (V1) stores an address as text. Version 2 (V2) reads a new JSONB column. A migration adds the column and a backfill copies existing addresses.

1. The backfill finishes.
2. A customer changes their address through V1, which updates only the text column.
3. V2 reads the JSONB column and returns the old address.

Every SQL statement succeeds. The result is wrong. It isn't a race: it happens every time these steps occur in this order.

## 4. Prior art

Most entries were read as project pages or papers. None of the tools has been run. **Repeat this search before any public claim of novelty.**

| Work | What it does | What it leaves open |
|---|---|---|
| [UpFuzz](https://www.usenix.org/system/files/nsdi26-han.pdf) | Compares old-version and new-version results to find storage-system upgrade bugs | Rolling upgrades are left to future work; not aimed at apps on a shared SQL database |
| [Tedsuto](https://www.cs.umd.edu/~mwh/papers/tedsuto.pdf) | Applies live updates at many points in a test | The test itself decides correctness |
| [Testing dynamic updates](https://www.cs.umd.edu/~mwh/papers/dsutesting.pdf) | Shows that many update points are equivalent | Needs to see inside the program |
| [Mvedsua](https://www.cs.umd.edu/~mwh/papers/mvedsua.pdf) | Runs two versions together, with rules for expected differences | Works on system calls of one service |
| [migration-safety-checker](https://github.com/ram15x/migration-safety-checker) | Runs old and new app commands at each rollout phase, with SQL invariants | No reference comparison or systematic placement described |
| [migcheck](https://github.com/Genetic-Pottery/migcheck) | Replays the old release's queries on the new schema | States that different rows still pass |
| [Expand-Contract Verification](https://github.com/MrSatan/expand-contract-verify-replication) | Static check of schema changes against old and new ORM models | Its replay script checks that queries run, not what they return |
| [PgLoom](https://github.com/Voskan/pgloom) | Explores PostgreSQL transaction interleavings, with replay and minimization | README doesn't mention mixed versions |
| [pg-interleave](https://hnshowcase.com/post/50437720/pg-interleave-postgres-proxy-for-reproducible-race-condition) | Reorders queries to reproduce races | No migration support described |
| [CockroachDB mixedversion](https://github.com/cockroachdb/cockroach/blob/master/pkg/cmd/roachtest/roachtestutil/mixedversion/README.md) | Randomized upgrade and downgrade plans | Handwritten checks; specific to CockroachDB |
| [Jepsen on TigerBeetle](https://jepsen.io/analyses/tigerbeetle-0.16.11) | Real mixed-version upgrades with faults | Uses consistency checks and a custom model; no comparison run mentioned |
| [Elle](https://arxiv.org/abs/2003.10554) | Finds isolation anomalies from transaction histories | Doesn't know what the app means |
| [Antithesis](https://antithesis.com/docs/faq/customer_faq.md) | Deterministic fault exploration | You supply the properties |
| [MadSim](https://lib.rs/crates/madsim-tokio-postgres) | Deterministic simulation for Rust | The app must swap its runtime |
| [Diffy](https://blog.x.com/engineering/en_us/a/2015/diffy-testing-services-without-writing-tests) | Uses two known-good copies to measure noise | Doesn't address stateful rollouts |
| [Differential testing of REST APIs](https://www.microsoft.com/en-us/research/publication/differential-regression-testing-for-rest-apis/) | Compares API versions on the same requests | Compares versions, not transitions |
| [Mediator](https://arxiv.org/abs/1710.07660) | Proves equivalence of database programs before and after a schema change | Proves pure versions, not a rollout in progress |

[A study of 123 upgrade failures](https://www.cs.purdue.edu/homes/yonglezh/pub/upgrade-sosp21.pdf) in distributed systems found that close to 90% needed no special timing. This supports exploring whole operations before fine-grained concurrency. It is suggestive only, because those systems aren't web apps.

## 5. Differentiation hypothesis

> For HTTP apps that share a PostgreSQL database, comparing rollout runs with version-pure references, while systematically varying where transitions fall and which version serves each request, finds silent defects that simpler approaches miss, at an acceptable false-alarm rate and cost.

It has two independently testable claims:

- **Comparison claim:** references find defects without defect-specific checks.
- **Exploration claim:** systematic placement finds defects that a few fixed scenarios miss.

The second is the weaker one. If only the first holds, Skew becomes a simpler comparison tool.

## 6. Scope

**In scope**

- Two app versions, any language, synchronous HTTP.
- One shared PostgreSQL, created by Skew.
- Docker Compose services.
- Sequential operations.
- Declared migrations and backfills, including batched backfills as separate steps.
- Completed rollouts and aborted rollouts (V2 stops, V1 stays, schema stays expanded).
- Optional SQL invariants, replay, minimization, CI use.

**Not in scope for the MVP or flagship:** background workers, queues, Kafka, RabbitMQ, gRPC, WebSockets, distributed databases, other databases, statement-level interleaving, process checkpointing, SQL protocol interception, reverse schema migrations, web dashboard, connecting to an existing database.

## 7. Functional requirements

| ID | Requirement |
|---|---|
| F1 | Load and strictly validate a scenario before creating any resource |
| F2 | Generate every legal schedule from declared constraints |
| F3 | Run any schedule or reference from clean state |
| F4 | Record every request, response, transition and serving version |
| F5 | Compare runs using strict defaults and declared rules |
| F6 | Match generated identities one-to-one |
| F7 | Detect unstable references |
| F8 | Classify results without treating failure as success |
| F9 | Separate observed divergence, suspected factors, necessary factors and invariant violations |
| F10 | Run final probes and verify that they don't change state |
| F11 | Replay a saved finding |
| F12 | Reduce a finding while preserving its identity, and state the exact claim |
| F13 | Report coverage, validity, time and rules used on every run |
| F14 | Clean up only resources it owns, including after interruption |

## 8. Non-functional requirements

| ID | Requirement |
|---|---|
| N1 | **No option exists to supply a database address** |
| N2 | No harness failure is ever reported as a pass |
| N3 | Same scenario, images, seed and version give the same schedule list |
| N4 | Schedule generation and comparison are pure and run without Docker |
| N5 | Everything runs locally with free software on Windows, WSL2 Ubuntu and Docker Desktop |
| N6 | Traces contain no undeclared secrets and are readable only by their owner |
| N7 | Every external action has a timeout |
| N8 | Runtime target: the reference workload (section 23.5) finishes within 15 minutes end to end |

## 9. Architecture decisions

> **Amended** by [correction](plan-corrections.md) F: ADR 007 now uses isolated gateway mode and puts PostgreSQL behind its own forwarder.

| ADR | Decision | Rejected alternative and reason |
|---|---|---|
| 001 | Black-box replay controller | Checkpointed explorer: [Docker checkpoints are experimental](https://docs.docker.com/reference/cli/docker/checkpoint) and risk contaminated state. SQL proxy: repeats PgLoom and gives control that sequential operations don't need |
| 002 | Rust core | Python would be quicker at first, but Rust gives strong state modelling, one binary and the owner's learning goals. **Rust isn't chosen for speed**; app restarts are expected to dominate |
| 003 | Blocking code with threads | Async adds concepts that sequential work doesn't need |
| 004 | Call the `docker` command | A client library is a large dependency and hides the lifecycle. Kept behind one interface so it can change |
| 005 | Skew creates its own database | A connection option would make a production accident possible |
| 006 | Setup data comes from operations | Migrated or dumped data would let the tested migration corrupt its own reference |
| 007 | Internal network with a forwarder | Apps must not reach real services. Phase 0 verifies this |
| 008 | One Rust package, not a workspace | One developer and one binary; modules give enough separation |
| 009 | YAML scenarios through `serde-saphyr` | [`serde_yaml` is marked deprecated](https://crates.io/crates/serde_yaml), and [`serde_yml` has a security advisory](https://rustsec.org/advisories/RUSTSEC-2025-0068) |
| 010 | No automatic change of core language | Delays trigger root-cause analysis; a change needs architectural review |

## 10. System architecture

> **Amended** by [correction](plan-corrections.md) F: PostgreSQL joins only the isolated network, behind its own forwarder.

```mermaid
flowchart LR
  U[skew CLI] --> L[Scenario loader]
  L --> G[Schedule generator<br/>pure]
  G --> X[Explorer]
  X --> R[Runner]
  R --> D[Docker and database layer]
  R --> T[(Trace files)]
  T --> C[Comparator<br/>pure]
  C --> A[Attribution]
  A -->|controlled reruns| R
  C --> M[Minimizer]
  M -->|smaller scenarios| R
  A --> P[Reporter]
  M --> P
```

```mermaid
flowchart TB
  subgraph host["WSL2 Ubuntu"]
    S[skew process]
  end
  subgraph edge["Edge network, published on 127.0.0.1"]
    F1[forwarder v1]
    F2[forwarder v2]
    PG[(PostgreSQL)]
  end
  subgraph inner["Internal network, no internet"]
    A1[app v1]
    A2[app v2]
  end
  S -->|HTTP| F1 --> A1
  S -->|HTTP| F2 --> A2
  S -->|SQL| PG
  A1 --> PG
  A2 --> PG
```

PostgreSQL joins both networks. App containers join only the internal one.

```mermaid
sequenceDiagram
  participant S as Skew
  participant P as PostgreSQL
  participant A as App v1
  participant B as App v2
  S->>P: clone database from the v1 template
  S->>A: start and wait until ready
  S->>A: setup operations
  S->>P: expand
  S->>B: start and wait until ready
  S->>P: backfill
  S->>A: update address
  S->>B: read address
  S->>A: stop
  S->>B: final probes
  S->>P: remove database, then containers
```

## 11. Technology stack

> **Amended** by [correction](plan-corrections.md) G and H: PostgreSQL 18.7 and `socat` are pinned by digest, and Rust is 1.101.0.

Versions were looked up on 23 December 2026. Phase 0 confirms them and pins exact versions in `Cargo.lock`.

| Need | Choice | Version seen | Why |
|---|---|---|---|
| Language | Rust, edition 2024 | 1.100.1 | ADR 002 |
| Database | PostgreSQL official image | 18 | [Current major version](https://www.postgresql.org/docs/current/manage-ag-templatedbs.html) |
| Serialization | `serde`, `serde_json` with `arbitrary_precision` | 1.0.230, 1.0.157 | Large numbers must not be rounded |
| YAML | `serde-saphyr` | 3.1.0 | Maintained; used in one file only |
| Command line | `clap` | 4.6.10 | Standard |
| HTTP | `ureq`, default features off | 3.6.0 | Blocking and small; local plain HTTP only |
| PostgreSQL client | `postgres` | 0.19.15 | Blocking |
| Hashing | `sha2` | 0.11.3 | Provenance |
| Errors | `thiserror`; `anyhow` in the binary only | 2.0.24, 1.0.105 | Typed errors matter for classification |
| Interrupts | `ctrlc` | 3.5.4 | Cleanup on Ctrl+C |
| Random | `rand`, `rand_chacha` | 0.10.5, 0.10.1 | Seeded, reproducible |
| Patterns | `regex` | 1.13.2 | Format rules, redaction |
| Dates | `jiff` | check in P5 | Timestamp rules only |
| Tests | `proptest`, `tempfile`, `assert_cmd` | 1.12.0, 3.27.0, 2.2.2 | Properties, files, CLI |
| Forwarder | `alpine/socat`, pinned by digest | choose in P0 | Resolves the app on each connection |

**We write:** schedule generator, exploration order, trace model, comparator, identity matching, attribution, delta debugging, failure identity, path language, run journal.

**Libraries handle:** parsing, HTTP, the PostgreSQL protocol, hashing, terminal arguments.

## 12. Execution semantics

### 12.1 Definitions

- **Operation:** a named HTTP request with optional captures. Its ID never changes.
- **Transition:** a named deployment step: `migrate`, `start` or `stop`.
- **Scenario:** setup `S`, explored operations `o1 … on`, probes `Q`, transitions with ordering constraints, and rollout outcomes.
- **Run plan:** a starting schema, a starting version and a list of steps. A step is an operation on a version, or a transition.
- **Schedule:** the run plan's explored part. Setup and probes are pinned.
- **Trace:** the ordered observations from one run plan.

Schedules, references and controls are all run plans. **One executor runs them all**, so references can't quietly follow a different path.

### 12.2 State and legality

State is `(database, running versions, completed transitions, bindings)`.

- V1 starts running. `start` adds a version and `stop` removes it.
- A transition is enabled when everything in its `after` list is complete. By default each transition follows the previous one.
- An operation may be served by a version only if that version is running and supports it.
- Explored operations keep their order.
- Each step completes before the next begins.
- `stop` may not remove the last running version.
- Every transition of the chosen outcome happens in every schedule.

### 12.3 Outcomes

- **complete:** transitions as declared.
- **abort:** `stop v1` is replaced by `stop v2`. The schema stays as it is.

### 12.4 Phases behind the regression counts

With transitions `expand`, `start_v2`, `backfill`, `stop_v1`, in that order and with no extra steps:

| Phase | Begins after | Versions available |
|---|---|---|
| P0 | start | V1 |
| P1 | expand | V1 |
| P2 | start_v2 | V1, V2 |
| P3 | backfill | V1, V2 |
| P4 | stop_v1 | V2 |

For one outcome, `S(n) = Σ(k=0..n) (k+1) · 2^k · C(n−k+2, 2)`, where `k` is the number of operations in P2 and P3.

| n | 0 | 1 | 2 | 3 | 4 | 5 | 6 | 8 |
|---|---|---|---|---|---|---|---|---|
| S(n) | 1 | 7 | 30 | 102 | **303** | 825 | 2,116 | 12,381 |

The generator must not use this formula. It is only a test.

**Correction found during plan review.** The design said that exploring both outcomes for `n = 4` gives 405 distinct schedules. That ignored final probes. The remaining version serves the probes, so the two outcomes differ even when no explored operation follows the last transition. **With probes the total is 606.** The 303-schedule reference workload uses the `complete` outcome only and is unaffected.

### 12.5 Final probes

- They run after the last transition, in fixed order, on the remaining version.
- Every reference runs the same probes at the end, on its own version.
- A probe must be observational. `GET` and `HEAD` are accepted by default. Any other method needs `observational: true` and a reason.
- **Probe audit.** During reference runs, Skew compares a fingerprint of all tables before and after each probe. If a probe changes state, the scenario is rejected, unless the probe declares `mutates: acknowledged` with a reason.
- An acknowledged probe still runs in the same position everywhere, and the report names it. Later probes are marked as dependent on it.
- An error status is an observation. A transport failure makes the run invalid.
- A probe never moves among transitions. Minimization may remove it, unless it holds the failing observation.

### 12.6 What a run can conclude

| Event | Meaning |
|---|---|
| Any HTTP response, including 5xx | Observation |
| The app container exits by itself during a request, not from memory limits or signal 9 | Observation: `app_crashed` |
| Request timeout | Run invalid, inconclusive (exit code 2) |
| Container killed for memory or by signal 9, forwarder failure, Docker or database failure | Run invalid, harness failure (exit code 4) |
| Migration command fails or times out | Run invalid, harness failure, unless the same command also fails in `R2-migrated`; then the scenario is rejected as unusable |
| A required captured value is missing | The operation that failed to supply it is judged; dependent operations are `not_executed` |

## 13. References and comparison

### 13.1 Run plans

| Name | Starting schema | Steps | Isolates |
|---|---|---|---|
| `R1` | fresh V1 | everything on V1 | Old behaviour |
| `R2` | fresh V2 | everything on V2 | New behaviour |
| `R2-migrated` | fresh V1 | setup on V1, all transitions, the rest on V2 | Migration and backfill |
| `R1-expanded` | fresh V1 | setup on V1, only the `migrate` transitions that don't depend on `stop v1`, the rest on V1 | V1's tolerance of the new schema |
| `no-transition` | fresh V1 | the schedule path with no transitions | Harness and stability check |

`R1` and `R2` each run three times by default.

### 13.2 Validity limits

- **R2 shares the schema definition with the migration.** Its data is independent, but a wrong constraint or default in the schema exists in both. Such a defect is visible only if rows are created differently in the rollout.
- An operation supported by one version is compared only with that version's reference, and only when that version serves it.
- After an abort, data that only V2 could write has no valid V1 reference. The result is inconclusive unless a shared operation or invariant covers it.
- A bug shared by both versions isn't detectable by comparison.
- If a scenario imports data instead of creating it, findings that rely on R2 are marked weaker.

### 13.3 Strict defaults

Compared: status, JSON structure, types, values and list order. Response headers are excluded unless selected. Numbers must match as written, so `1` and `1.0` differ until a `same_number` rule is declared. Non-JSON bodies compare as text or by hash.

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

### 13.5 Identity matching

For each comparison, keep two maps per namespace, left to right and right to left. Relating `a` with `b` succeeds if both are new or already map to each other. Otherwise it is an `identity` difference. Matches created by a capture are strong. Matches first seen in a response are marked weaker.

If an unordered list has several unmatched identities on each side, the match is ambiguous and the path is inconclusive. Skew doesn't guess.

### 13.6 Decision for one operation and path

```text
judge(m, r1, r2, serving):
  if path is unstable in a needed reference:        INCONCLUSIVE
  if only `serving` supports the operation:
      compare m with that reference only
  if r1 equals r2:
      m equals r1  -> no finding
      otherwise    -> BEHAVIORAL_DIVERGENCE, pattern = refs_agree
  otherwise (references differ):
      a declared `expected` rule covers it:
          relation holds -> EXPECTED_DIFFERENCE
          otherwise      -> BEHAVIORAL_DIVERGENCE, pattern = broke_expected
      m equals serving reference -> VERSION_DIFFERENCE
      m equals the other one     -> BEHAVIORAL_DIVERGENCE, pattern = matches_other
      m equals neither           -> BEHAVIORAL_DIVERGENCE, pattern = matches_neither
```

The last two patterns are weaker evidence, because earlier legitimate differences can combine. After the first divergence in a run, later ones are marked `downstream`.

**Prefix check.** Any operation before the first transition must match R1. If it doesn't, the run is invalid and diagnosis starts.

## 14. Schedule generation

```text
walk(i, done, running, steps):
  if i == n and done contains every transition:
      emit steps
  for t in transitions, if t not in done and t.after ⊆ done and legal(t, running):
      walk(i, done + t, apply(t, running), steps + t)
  if i < n:
      for v in running, if o[i] supports v:
          walk(i + 1, done, running, steps + (o[i], v))
```

It emits each step sequence once, because each branch adds a different step. Memory use is proportional to schedule length, so results can be streamed.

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

### 14.3 Text form

`!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1`

`!name` is a transition. `operation@version` is an operation. The same form is used on the command line, in reports and in replay files.

## 15. Replay and minimization

### 15.1 Replay

A replay file holds the format version, scenario, image digests, run plans, rules, tool version, seeds, observations and the finding's identity. `skew replay <file>` checks that the images match, reruns the references and the schedule, and reports `reproduced`, `not_reproduced` or `inconclusive`.

### 15.2 Failure identity

```text
operation ID
observable path, with list positions replaced by matched identities or [*]
violated relationship
reference pattern
difference kind: status | missing | extra | type | value | order | identity | crash
serving version
value origin, when known: the operation whose input literal was returned
```

It excludes raw values, the full schedule and suspected factors. A candidate that fails with another identity is saved separately and isn't a reduction of this finding.

Value origin uses exact matches of input strings of at least four characters. Skew warns when a literal is repeated, because its origin is then unknown.

### 15.3 Reduction

```text
reduce(F):
  confirm F three times, or stop
  items = setup + explored + probes, except the failing operation
  ddmin over items:
      removing an item also removes operations that use its captures
      if that would remove the failing operation, the candidate is not allowed
      keep the remaining steps in their original order   (projected schedule)
      rerun references for the changed workload
      outcome = same identity | different | clean | inconclusive
      accept only "same identity"
  simplify the schedule: fewer version switches, then fewer mixed-phase operations
  final pass: test every single-item removal
```

| Claim | Condition |
|---|---|
| `reduced` | Smaller and same identity |
| `verified_1_minimal` | The final pass ran every allowed single-item removal, each result was conclusive, and none kept the identity |
| `globally_minimal` | Never reported in this plan |

Interruption, an exhausted budget or an inconclusive candidate limits the claim to `reduced`. The report states that 1-minimality applies to the projected schedule only.

Background: [Zeller and Hildebrandt, Simplifying and Isolating Failure-Inducing Input](https://www.st.cs.uni-saarland.de/papers/tse2002/tse2002.pdf).

## 16. Classification and attribution

### 16.1 Result classes

| Class | Meaning |
|---|---|
| `INVARIANT_VIOLATION` | A declared invariant failed |
| `BEHAVIORAL_DIVERGENCE` | Unexplained difference. Evidence, not proof of a bug |
| `VERSION_DIFFERENCE` | The versions differ and nobody declared it |
| `EXPECTED_DIFFERENCE` | Declared and its relation holds |
| `INCONCLUSIVE` | No judgement possible, with a reason |
| `NO_VIOLATION_FOUND` | Nothing found within the stated coverage |

### 16.2 Exit codes

| Code | Meaning |
|---|---|
| 0 | No violation found and every planned schedule was valid |
| 1 | Divergence or invariant violation |
| 2 | Attention needed: inconclusive results or undeclared version differences |
| 3 | Invalid scenario or command |
| 4 | Harness failure |

When several apply, the order is 4, 3, 1, 2, 0. A budget-limited run may exit 0 but prints its coverage; `--require-complete` turns that into 2.

### 16.3 Attribution

```text
attribute(F, schedule s):
  rerun s three times; if F's identity doesn't repeat: INCONCLUSIVE
  for each intervention on s (one change only):
      flip the version of one operation
      move one transition to another legal position, nearest first
      replace abort with complete
      run three times
      if all runs are valid and F's operation and path are clean:
          record the intervention as a NECESSARY FACTOR in this context
```

A path is clean only if it shows **no** divergence. A changed identity isn't enough, because flipping the reader's version changes the identity by definition.

| Label | Required evidence |
|---|---|
| Version incompatibility | R1 and R2 differ, or `R1-expanded` differs from R1, with stable repeats |
| Migration or backfill | `R2-migrated` differs from R2, or moving that transition alone removes the divergence |
| Mixed-version coexistence | Both one-version runs at the same placement are clean, and one version flip removes the divergence |
| Rollback | The same history with `complete` is clean, and V1 is a valid reference |
| Instability | Identical runs disagree |
| Harness malfunction | A self-test fails, or the built-in stable fixture fails the same way |

Labels may overlap. Reports use this wording: "In this scenario and schedule, changing X removed the divergence in 3 of 3 runs." They never claim a universal cause.

### 16.4 When the prefix or no-transition check fails

1. Stop exploring and mark the experiment invalid.
2. Repeat both runs five times.
3. If R1 disagrees with itself: instability.
4. If each is stable but they differ, run the built-in stable fixture. If it fails: suspected harness malfunction. If it passes: undetermined.
5. Keep all traces. The result is `INCONCLUSIVE`.

### 16.5 Invariants

An invariant is a read-only SQL query that returns the offending rows. It has a `valid_from` transition and runs at the end by default, or after every step if requested. It also runs on the references. A failure there is reported as a violation that needs no rollout.

## 17. Scenario format

```yaml
skew: 1
name: address-jsonb
compose: compose.yaml

versions:
  v1: { service: app_v1, port: 8080, ready: { path: /health, status: 200 } }
  v2: { service: app_v2, port: 8080, ready: { path: /health, status: 200 } }

schema:
  v1: { service: app_v1, command: ["python", "migrate.py", "fresh"] }
  v2: { service: app_v2, command: ["python", "migrate.py", "fresh"] }

rollout:
  outcomes: [complete, abort]
  transitions:
    - { id: expand,   kind: migrate, service: app_v2, command: ["python", "migrate.py", "expand"] }
    - { id: start_v2, kind: start,   version: v2 }
    - { id: backfill, kind: migrate, service: app_v2, command: ["python", "migrate.py", "backfill"] }
    - { id: stop_v1,  kind: stop,    version: v1 }

setup:
  - id: create-customer
    request: { method: POST, path: /customers, json: { name: "Ada Q7", address: "11 Setup Street" } }
    capture: { customer: { path: $.id, identity: customer } }

operations:
  - id: update-address
    request: { method: PUT, path: "/customers/{customer}/address", json: { address: "22 Updated Road" } }
  - id: read-address
    request: { method: GET, path: "/customers/{customer}" }

probes:
  - id: final-read
    request: { method: GET, path: "/customers/{customer}" }

compare:
  rules:
    - { op: "*", path: $.updated_at, timestamp: { not_before: run_start } }

invariants:
  - { id: one-address, sql: "SELECT id FROM customers WHERE address IS NULL", valid_from: start }

limits: { request_ms: 5000, ready_ms: 30000, migrate_ms: 60000, memory_mb: 512, cpus: 1 }
```

- Unknown fields are errors.
- `variants: {v2: {...}}` on an operation gives a version its own equivalent request.
- `only: [v2]` marks an operation supported by one version.
- Paths support `$`, `.name`, `[0]` and `[*]` only.
- Commands are lists, never shell strings.
- Apps must not run migrations when they start.
- Skew sets `DATABASE_URL`. A scenario that sets it is rejected.

## 18. Core types and interfaces

Names here are fixed. Tasks refer to them.

```rust
// src/scenario/mod.rs
pub struct OpId(pub String);
pub struct TransitionId(pub String);
pub enum Version { V1, V2 }
pub enum Outcome { Complete, Abort }
pub enum TransitionKind { Migrate(CommandSpec), Start(Version), Stop(Version) }
pub struct Transition { pub id: TransitionId, pub kind: TransitionKind, pub after: Vec<TransitionId> }
pub struct Scenario { /* fields as in section 17 */ }

// src/plan.rs
pub enum Step { Op { op: OpId, version: Version }, Transition(TransitionId) }
pub enum PlanKind { R1, R2, R2Migrated, R1Expanded, NoTransition, Schedule(Outcome) }
pub struct RunPlan { pub kind: PlanKind, pub schema: Version, pub initial: Version, pub steps: Vec<Step> }

// src/trace/mod.rs
pub enum Body { Empty, Json(serde_json::Value), Text(String), Opaque { sha256: String, len: u64 } }
pub enum OpOutcome { Response { status: u16, body: Body }, AppCrashed { exit_code: i64 }, NotExecuted { missing: String } }
pub struct Observation { pub op: OpId, pub version: Version, pub outcome: OpOutcome, pub elapsed_ms: u64 }
pub enum RunStatus { Valid, Invalid(InvalidReason) }
pub struct Trace { pub plan: RunPlan, pub status: RunStatus, pub observations: Vec<Observation>, pub timings: Timings }

// src/compare/mod.rs
pub enum DiffKind { Status, Missing, Extra, Type, Value, Order, Identity, Crash }
pub struct Difference { pub path: JsonPath, pub kind: DiffKind, pub left: Option<Value>, pub right: Option<Value> }
pub enum RefPattern { RefsAgree, BrokeExpected, MatchesOther, MatchesNeither, SingleReference }
pub enum Class { InvariantViolation, BehavioralDivergence, VersionDifference, ExpectedDifference, Inconclusive }
pub struct Finding { pub class: Class, pub signature: Signature, pub downstream: bool, pub factors: Vec<Factor> }
```

| Module | Main function | Pure |
|---|---|---|
| `scenario` | `load(path: &Path) -> Result<Scenario, ScenarioError>` | after reading |
| `schedule` | `schedules(&Scenario, Outcome) -> impl Iterator<Item = RunPlan>` | yes |
| `run` | `execute(&mut Session, &Scenario, &RunPlan) -> Trace` | no |
| `compare` | `diff(&OpOutcome, &OpOutcome, &mut Context) -> Vec<Difference>` | yes |
| `compare` | `judge(&Trace, &References, &Scenario) -> Judgement` | yes |
| `attribute` | `attribute(&mut dyn Execute, &Finding, &RunPlan) -> Vec<Factor>` | uses the runner |
| `minimize` | `reduce(&mut dyn Execute, &Scenario, &Finding) -> Reduction` | uses the runner |

`Execute` is a one-method trait, `fn execute(&mut self, &Scenario, &RunPlan) -> Trace`. It exists so attribution and minimization can be tested without Docker. It is the only trait introduced for testing.

`execute` returns a `Trace`, never an error, so a failure can't be lost: it becomes `RunStatus::Invalid`.

## 19. Repository structure

```text
skew/
  Cargo.toml  Cargo.lock  rust-toolchain.toml  README.md  CLAUDE.md
  src/
    main.rs  lib.rs  cli.rs  plan.rs  explore.rs  attribute.rs  invariant.rs  signature.rs  replay.rs
    scenario/   mod.rs load.rs validate.rs
    schedule/   mod.rs generate.rs order.rs fixed.rs text.rs
    run/        mod.rs process.rs compose.rs session.rs database.rs http.rs journal.rs clean.rs
    trace/      mod.rs store.rs redact.rs
    compare/    mod.rs path.rs diff.rs identity.rs rules.rs judge.rs
    minimize/   mod.rs ddmin.rs
    report/     mod.rs terminal.rs json.rs
  tests/        docker_*.rs  cli_*.rs
  fixtures/     apps/  dev/  controls/  historical/
  bench/        protocol/  baselines/  results/  analysis/
  docs/         adr/  progress.md  test-integrity.md  benchmark-method.md
                evidence/  limitations.md  defects.md  learning/
  scripts/      check-env.sh  verify.sh
  .claude/      settings.json  skills/
  .github/workflows/ci.yml
```

Sealed fixtures live in a separate private repository, `skew-sealed`. It is never cloned into this workspace before P10.

## 20. Isolation and safety

> **Amended** by [correction](plan-corrections.md) A, B and F: no network fallback, effective database privileges, and the new network layout.

### 20.1 Ownership

- Each run has a random 128-bit token and a short run ID.
- Every container, network and volume has labels `dev.skew.owner=skew` and `dev.skew.run=<run ID>`, and the name prefix `skew-<run ID>-`.
- Every database is named `skew_<run ID>_<number>` and carries the token as a database comment.
- **Journal first:** an `intent` line is written and flushed before a resource is created, then a `created` line, then a `removed` line.

### 20.2 Removing something

Skew removes a resource only when the journal lists it, its labels match the run and its name has the prefix. For a database, the container must also be the run's own and the comment must hold the token. A database with a missing comment is removed only as part of deleting its whole container. Any mismatch stops cleanup and is reported. **Global prune commands are never used.**

### 20.3 Interruption

The first Ctrl+C finishes the current step and cleans up. The second exits at once, and the journal keeps the record. `skew clean` lists leftovers. `skew clean --apply` removes them. A run holds a file lock on its journal, so a running run is never cleaned.

### 20.4 Compose files

`docker compose config` resolves the file with an empty environment apart from what Docker needs. Skew then copies only an **allowlist** of service fields into its own generated file: image, command, entrypoint, environment, working directory, user, tmpfs, read-only. Anything else that affects the host is an error: privileged mode, added capabilities, host namespaces, devices, bind mounts, the Docker socket, external networks or volumes, ports and fixed container names.

**Building an image runs its Dockerfile.** Skew can't make an untrusted scenario safe. The README must say so.

### 20.5 Database

- A random password for each session.
- The app role owns its database and isn't a superuser.
- Invariants use a read-only role with a statement timeout.
- Published ports bind to 127.0.0.1.
- Templates are cloned with [`CREATE DATABASE … TEMPLATE`](https://www.postgresql.org/docs/current/manage-ag-templatedbs.html), which needs no other sessions connected to the template.

### 20.6 Traces

- Only allowlisted headers are recorded.
- `Authorization`, `Cookie`, `Set-Cookie` and captures marked `secret` are replaced before writing.
- Field names matching password, secret, token or key are redacted, with a count in the report. If such a field differs, only the fact is reported.
- Run folders use mode 0700 and files 0600.
- `.skew/` is ignored by Git.

### 20.7 Limits

Memory, CPU, process count, response size (1 MiB by default) and total trace size (1 GiB) are bounded. Every external action has a timeout, and there is a limit for the whole run.

## 21. Testing strategy

| Level | Needs Docker | Purpose |
|---|---|---|
| Unit | no | Each rule and state change |
| Property | no | Generator against brute force; comparator laws |
| Fake runner | no | Attribution and minimization on scripted behaviour |
| Docker | yes | Lifecycle, isolation, databases |
| Fault injection | yes | Failures never become passes |
| End to end | yes | Known faulty and corrected fixtures |
| Self-check | yes | `skew self-test` on the stable fixture |

Commands:

- `cargo test` runs everything that needs no Docker.
- `cargo test --features docker-tests -- --test-threads=1` adds the Docker tests.
- `scripts/verify.sh` runs formatting, Clippy with warnings as errors, and both test commands.

**Comparator laws to test as properties**

1. Any outcome equals itself.
2. Difference is symmetric in kind, with `missing` and `extra` swapped.
3. Renaming identities one-to-one everywhere creates no difference under an `identity` rule.
4. Merging two identities into one always creates a difference.
5. Adding a rule never creates a new unexplained difference at another path.

**Test integrity.** A failing test may be changed only if the test is wrong. The change needs its own commit and an entry in `docs/test-integrity.md` with the reason and the owner's approval. Ignored tests count as failures at gates.

**Status words**

| Word | Meaning |
|---|---|
| Implemented | Code exists |
| Executed | It ran at least once |
| Verified | Named tests passed and evidence is saved |
| Partially verified | Some named tests passed; the rest are listed |
| Unverified | Anything else |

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

---

# Part II. Evaluation and checkpoints

## 23. Checkpoints

### 23.1 Checkpoint A: feasibility (end of P2)

Every item must be demonstrated on the owner's computer, with evidence saved in `docs/evidence/checkpoint-a/`.

| # | Requirement |
|---|---|
| A1 | Real PostgreSQL, created and removed by Skew |
| A2 | Two runnable HTTP app versions |
| A3 | R1 and R2 built independently |
| A4 | One genuine migration with a backfill |
| A5 | One faulty upgrade and its corrected twin |
| A6 | The defect is detected by comparison, with no invariant and no defect-specific rule |
| A7 | 20 runs of each: the faulty one always detected with the same signature, the corrected one always clean, none inconclusive |
| A8 | Clean state proved: running schedules in a different order gives the same results |
| A9 | The original finding is reproduced from saved input |
| A10 | Every fault-injection test reports a failure, never a pass |
| A11 | End-to-end cost measured, split by stage |

Zero failures in 20 runs supports only a failure rate below about 14% (one-sided 95% bound).

**If it fails:** stop feature work, write a root-cause analysis using the owner's categories (Rust learning, Docker lifecycle, PostgreSQL, readiness, scenario integration, architecture, environment), and agree a correction. If A isn't met within two extra weeks, hold an architecture review. The language doesn't change automatically.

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

> **Amended** by [correction](plan-corrections.md) C: threshold 1 blocks every GO while it fails.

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

### 23.6 Preliminary measurements

> **Amended** by [correction](plan-corrections.md) G: measured on the owner's computer, cloning and dropping are much slower.

From one Linux cloud machine with PostgreSQL 16, medians, minus about 40 ms of client startup. **They don't describe the owner's computer.**

| Step | 10,000 rows per table | 1 million rows per table |
|---|---|---|
| Clone database | about 25 ms | about 175 ms |
| Migrate and backfill | about 60 ms | about 5.8 s |
| Drop database | about 10 ms | about 40 ms |

A minimal container took 190 ms to start and 166 ms to remove. Three seconds for an app restart is an assumption.

---

# Part III. Implementation phases

## 24. How to use this part

> **Amended** by [correction](plan-corrections.md) E: active time and machine time are recorded separately.

**Task cycle.** Every code task follows the same steps, so they aren't repeated:

1. Write the named tests.
2. Run them and confirm they fail for the expected reason.
3. Write the smallest code that passes.
4. Run the task's command, then `scripts/verify.sh`.
5. Commit with the task ID, for example `P1-T3: record intent before creating resources`.
6. Update `docs/progress.md`.

**Task status:** `todo`, `in_progress`, `done` or `blocked`. A task is `done` only when its evidence exists.

**Environment for every phase:** Ubuntu on WSL2, files inside the WSL2 filesystem, Docker Desktop running, repository on a phase branch such as `phase/p1-harness`.

**Hours** cover learning, coding, testing and review by the owner working with Claude Code. Unattended machine time isn't included.

**Every phase ends the same way:** all acceptance criteria are met, `scripts/verify.sh` passes, evidence is saved in `docs/evidence/<phase>/`, the owner can answer the "defend" questions, and the owner approves the next phase in writing.

### Phase map

```mermaid
flowchart LR
  P0 --> P1 --> P2 --> A{Checkpoint A}
  A --> P3 --> P4 --> P6
  P3 --> P5 --> P6
  P6 --> P7 --> P10
  P6 --> P8 --> P10
  P7 -->|"T1 base apps, T4"| P8
  P3 --> P9a[P9-T1, T3<br/>search and sampling] --> P9
  P6 --> P9 --> P10
  P10 --> B{Checkpoint B}
  B -->|GO| P11 --> P12 --> P13 --> P14 --> P15 --> P16
```

| Phase | Name | Tasks | Hours | Running total | Week at 15 h |
|---|---|---|---|---|---|
| P0 | Environment verification and project setup | 5 | 8 | 8 | 1 |
| P1 | Harness foundation | 8 | 26 | 34 | 3 |
| P2 | Vertical slice and Checkpoint A → **Checkpoint A** | 8 | 24 | 58 | 4 |
| P3 | Freeze the evaluation protocol | 2 | 4 | 62 | 5 |
| P4 | Schedule generator | 4 | 10 | 72 | 5 |
| P5 | Comparison engine | 7 | 18 | 90 | 6 |
| P6 | Exploration, attribution and reporting | 6 | 18 | 108 | 8 |
| P7 | Performance on the target computer | 4 | 11 | 119 | 8 |
| P8 | Benchmark fixtures | 4 | 22 | 141 | 10 |
| P9 | External evidence | 5 | 41 | 182 | 13 |
| P10 | Checkpoint B → **Checkpoint B** | 3 | 8 | 190 | 13 |
| P11 | Counterexample minimization | 4 | 20 | 210 | 14 |
| P12 | CI integration and usability | 4 | 20 | 230 | 16 |
| P13 | MVP release → **MVP** | 3 | 14 | 244 | 17 |
| P14 | Held-out evaluation | 4 | 30 | 274 | 19 |
| P15 | Sound schedule reduction | 3 | 18 | 292 | 20 |
| P16 | Flagship release → **Flagship** | 3 | 20 | 312 | 21 |
| | **Total** | **77** | **312** | | |

P4 and P5 don't depend on each other. P9-T1 and P9-T3 need no code and can start after P3. Everything else follows the arrows.

---

## P0. Environment verification and project setup

**Hours:** 8. **Order:** T1 first. Then T2 and T5 are independent. T3 and T4 follow T2 and are independent of each other.

**Objective.** Prove the owner's computer can run this design, and set the project rules before any product code.

**Why first.** Network isolation and port forwarding on Docker Desktop are assumptions. If they fail, the runner's design changes.

**Depends on:** plan approval.

**Learn first:** Linux processes and exit codes; container, image and network; bridge and internal networks; PostgreSQL roles and templates. Read [Docker port publishing](https://docs.docker.com/engine/network/port-publishing/), [WSL2 best practices](https://docs.docker.com/desktop/features/wsl/best-practices/), [template databases](https://www.postgresql.org/docs/current/manage-ag-templatedbs.html).

**Files:** `scripts/check-env.sh`, `scripts/verify.sh`, `CLAUDE.md`, `README.md`, `.gitignore`, `.claude/`, `docs/**`, `.github/workflows/ci.yml`.

### P0-T1 · Check the environment · 1.5 h · after none

> **Amended** by [correction](plan-corrections.md) D and H: mandatory and recommended checks differ, and a C linker is mandatory.

- [ ] Write `scripts/check-env.sh`. It only reads, and prints `PASS`, `FAIL` or `WARN` with the found version for: running inside WSL2; repository not under `/mnt/`; `git`, `docker`, `docker compose`, `rustc`, `cargo`, `python3`, `node`, `claude`; Docker daemon reachable; Docker Desktop's WSL integration on; at least 8 GB memory and 20 GB disk free in WSL2.
- [ ] Run it. **Expected:** a complete table, and exit code 1 if anything required is missing.
- [ ] Save the output as `docs/evidence/p0/environment.txt`.
- **Negative case:** with Docker Desktop stopped, it must print a clear failure and not hang (5-second limit per check).

### P0-T2 · Install what is missing · 1 h · after P0-T1

- [ ] For each failure, show the owner the official install command and **ask before running it.** Install Rust with `rustup`, including `rustfmt` and `clippy`.
- [ ] Rerun the check. **Expected:** exit code 0.

### P0-T3 · Test network isolation · 2 h · after P0-T2

> **Amended** by [correction](plan-corrections.md) A and F: the fallback is withdrawn, and check 6 uses the new layout.

Uses labelled throwaway containers only. Record each result.

| # | Check | Needed result |
|---|---|---|
| 1 | A container on an internal network connects to an outside address | Fails |
| 2 | The same container resolves an outside name | Fails, or resolves but can't connect |
| 3 | Two containers on it reach each other by name | Works |
| 4 | WSL2 reaches the app through a forwarder on both networks, published on `127.0.0.1` | Works |
| 5 | The forwarder still works after the app container is replaced | Works |
| 6 | An app with only the internal network reaches PostgreSQL, which has both | Works |
| 7 | Another device on the local network reaches the published port | Fails |
| 8 | The app reaches the Windows host through `host.docker.internal` | Fails |

- [ ] Write the result as ADR 007.
- **Fallback:** if 4, 5 or 6 fails, try one alternative (a small HTTP proxy as forwarder). If that fails, use a normal network, print `EGRESS NOT BLOCKED` on every run, and record the limitation. If 1 or 8 can't be met, the owner must accept the risk in writing.

### P0-T4 · Test the database lifecycle · 1.5 h · after P0-T2

> **Amended** by [correction](plan-corrections.md) B: privileges granted to PUBLIC count.

- [ ] By hand with `psql`, confirm: cloning from a template works; it fails while a session is connected to the template; the clone keeps object ownership; **the database comment isn't copied to the clone**; the app role can't read another database's data after `REVOKE CONNECT`; the app role can't run `COPY … PROGRAM`.
- [ ] Time 20 clones and drops, and save them as preliminary figures.

### P0-T5 · Create governance files · 2 h · after P0-T1

- [ ] Create the files in sections 25 to 27 with the contents given there. Copy this plan to `docs/SKEW_IMPLEMENTATION_PLAN.md`.
- [ ] Write ADRs 001 to 010 from section 9, one page each: context, decision, alternatives, consequences.
- [ ] Check the `.claude/settings.json` rules against the current Claude Code documentation, and test that a denied command is refused.
- [ ] CI runs formatting, Clippy and non-Docker tests on Ubuntu. It passes trivially until P1.

**Failure handling:** a failed check blocks only the tasks that depend on it.
**Acceptance:** `check-env.sh` exits 0; all eight network checks have recorded results and a decision; lifecycle facts are confirmed; governance files exist.
**Exit gate:** the owner approves ADR 007 and starts P1.
**Evidence:** `environment.txt`, `network.md`, `database.md`.
**Risks:** Docker Desktop networking differs from native Linux (see fallback); low memory (set WSL2 limits, lower app memory).
**Excluded:** any Rust product code.
**Defend:** Why must Skew create its own database? What does an internal network block, and what doesn't it block? Why is a database comment a weak marker by itself?

---

## P1. Harness foundation

**Hours:** 26. **Order:** T1 and T2 are independent. T3 and T4 follow T1 and are independent. Then T5, T6, T7, T8 in order.

**Objective.** Start, run and remove isolated apps and databases safely.

**Why.** Every later result depends on clean state and honest failure reporting.

**Depends on:** P0.

**Learn first:** ownership and borrowing, `Result`, enums and matching, modules ([The Rust Book](https://doc.rust-lang.org/book/), chapters 4 to 11); child processes and signals; write-ahead records.

**Files:** `Cargo.toml`, `src/{main,lib,cli,plan}.rs`, `src/scenario/*`, `src/run/{process,compose,session,database,journal,clean}.rs`, `fixtures/apps/stable/`, `fixtures/dev/address/`.

### P1-T1 · Package and process runner · 3 h · after P0-T2, P0-T5

**Interface:** `run/process.rs`

```rust
pub struct CommandSpec { pub program: String, pub args: Vec<String>, pub env: BTreeMap<String, String> }
pub struct Output { pub code: Option<i32>, pub stdout: String, pub stderr: String, pub elapsed: Duration }
pub enum ProcessError { NotFound(String), TimedOut { after: Duration }, Io(std::io::Error) }
pub fn run(spec: &CommandSpec, timeout: Duration) -> Result<Output, ProcessError>;
```

- [ ] Tests: `exit_code_is_returned` (`sh -c "exit 7"` gives `Some(7)`); `timeout_kills_child` (`sleep 30` with 200 ms gives `TimedOut` within 2 s, and the process is gone); `large_output_does_not_deadlock` (5 MB on both streams); `parent_environment_is_not_inherited`; `missing_program_is_not_found`; `shell_characters_are_literal` (argument `$(id)` arrives unchanged).
- [ ] Build: read both streams on threads; check for exit every 10 ms; start the child in its own process group and kill the group.
- [ ] Verify: `cargo test process`.

### P1-T2 · Fixture apps · 3 h · after P0-T5

- [ ] `fixtures/apps/stable`: Python app with one table and three deterministic operations. V1 and V2 are the same code. This is the built-in self-test fixture.
- [ ] `fixtures/dev/address`: V1 and V2 from section 3. V2 writes both columns and reads JSONB. **Faulty:** V1 updates only text. **Corrected:** `expand` also adds a trigger that copies V1's text changes into the JSONB column.
- [ ] Both versions return `{"id", "name", "address"}`, so the pure references agree.
- [ ] Before any Skew run, commit `expected.md` for each: what a user should see after each step, and why.
- [ ] Verify each version alone with `curl` against a throwaway stack.
- Images pin base images by digest, run as a non-root user and don't migrate on startup.

### P1-T3 · Scenario loader · 3 h · after P1-T1

**Interface:** `load(path: &Path) -> Result<Scenario, ScenarioError>`, types from section 18.

- [ ] Tests: the section 17 example loads. Each of these fails with an error naming the field: unknown field, duplicate operation ID, unknown version, `after` naming a missing transition, a cycle in `after`, unknown capture in a path, capture used before it is made, command given as a string, `DATABASE_URL` set by the scenario, non-observational probe without a reason, `stop` that removes the last version, path leaving the scenario folder, file over 1 MiB.
- [ ] Test: `loading_creates_no_resources`, using a fake `docker` on `PATH` that records calls and must record none.
- [ ] Test: a scenario under `/mnt/` prints a warning and still loads.
- [ ] Verify: `cargo test scenario`.

### P1-T4 · Run journal and ownership · 3 h · after P1-T1

**Interface:** `run/journal.rs`

```rust
pub enum Resource { Container(String), Network(String), Volume(String), Database { container: String, name: String } }
impl Journal {
    pub fn create(dir: &Path) -> Result<Journal, JournalError>;           // takes the file lock
    pub fn intend(&mut self, r: &Resource) -> Result<(), JournalError>;   // flushed to disk before returning
    pub fn created(&mut self, r: &Resource) -> Result<(), JournalError>;
    pub fn removed(&mut self, r: &Resource) -> Result<(), JournalError>;
    pub fn outstanding(path: &Path) -> Result<Vec<Resource>, JournalError>;
}
```

- [ ] Tests: `intent_without_created_is_outstanding`; `removed_is_not_outstanding`; `truncated_last_line_is_tolerated`; `corrupt_middle_line_is_an_error`; `second_lock_is_refused`; `files_have_mode_0600`.
- [ ] Verify: `cargo test journal`.

### P1-T5 · Compose allowlist · 3 h · after P1-T3

> **Amended** by [correction](plan-corrections.md) F: the generated file must use the new network layout.

**Interface:** `run/compose.rs`: `resolve(&Scenario) -> Result<Resolved, ComposeError>`, `generate(&Resolved, &RunIdentity) -> serde_json::Value`.

JSON is valid YAML, so the generated file is JSON.

- [ ] Tests, using saved `docker compose config` output: a simple service passes; every forbidden item in section 20.4 fails with its name, one test each; an unknown field that isn't on the allowlist fails.
- [ ] Test: the generated file has labels, name prefix, internal network, memory, CPU and process limits, and `no-new-privileges`, and publishes no app port.
- [ ] Test: a host variable `SECRET_X` isn't present anywhere in the result.
- [ ] Verify: `cargo test compose`.

### P1-T6 · Session lifecycle · 5 h · after P0-T3, P1-T2, P1-T4, P1-T5

> **Amended** by [correction](plan-corrections.md) F: two forwarders, a check that isolation is in effect, and tests that it fails closed.

**Interface:** `run/session.rs`

```rust
impl Session {
    pub fn start(scenario: &Scenario, dir: &Path) -> Result<Session, HarnessError>;
    pub fn start_app(&mut self, v: Version, db: &DatabaseHandle) -> Result<(), HarnessError>; // waits until ready
    pub fn stop_app(&mut self, v: Version) -> Result<(), HarnessError>;
    pub fn app_state(&self, v: Version) -> Result<AppState, HarnessError>; // Running | Exited { code, oom }
    pub fn run_command(&mut self, service: &str, cmd: &[String], db: &DatabaseHandle) -> Result<Output, HarnessError>;
    pub fn base_url(&self, v: Version) -> Url;
    pub fn finish(self) -> Result<(), HarnessError>;
}
```

`start` builds images, creates networks, starts PostgreSQL and the forwarders. Apps are created again for every schedule, never restarted in place. `Drop` attempts cleanup, but errors are only visible through `finish`.

- [ ] Docker tests: `app_becomes_ready`; `app_without_ready_endpoint_times_out`; `restarted_app_has_fresh_memory` (a counter held in memory returns to zero); `app_cannot_reach_internet`; `finish_leaves_no_labelled_resource`; `command_timeout_removes_its_container`; `unrelated_container_survives` (a container without the label is untouched); `two_sessions_at_once_do_not_interact`.
- [ ] Verify: `cargo test --features docker-tests session -- --test-threads=1`.

### P1-T7 · Databases · 4 h · after P0-T4, P1-T6

> **Amended** by [correction](plan-corrections.md) B and G: revoke from PUBLIC on every clone, and allow more than 5 s for a clone.

**Interface:** `run/database.rs`

```rust
impl Databases {
    pub fn build_template(&mut self, s: &mut Session, v: Version) -> Result<Template, HarnessError>;
    pub fn clone_from(&mut self, t: &Template) -> Result<DatabaseHandle, HarnessError>;
    pub fn fingerprint(&mut self, db: &DatabaseHandle) -> Result<Fingerprint, HarnessError>;
    pub fn drop(&mut self, db: DatabaseHandle) -> Result<(), HarnessError>;
}
```

`fingerprint` hashes each user table's rows in sorted text form.

- [ ] Docker tests: `clone_is_empty_v1_schema`; `clones_are_independent`; `sequences_restart_in_each_clone`; `drop_refuses_wrong_token`; `drop_refuses_unowned_name`; `app_role_is_not_superuser`; `fingerprint_changes_on_update` and `fingerprint_ignores_physical_row_order`; `template_with_open_session_reports_clear_error`.
- [ ] Verify: `cargo test --features docker-tests database -- --test-threads=1`.

### P1-T8 · Cleanup command · 2 h · after P1-T7

- [ ] `skew clean` lists leftovers from journals. `--apply` removes them by the rules in 20.2.
- [ ] Docker tests: kill Skew with SIGKILL during a session, then `clean --apply` removes everything it made; it skips a run whose lock is held; it stops on a resource whose label doesn't match; running it twice is safe.
- [ ] Test: no source file contains `prune`.

**Expected result:** a session starts, runs an app on a cloned database and leaves nothing behind.
**Failure handling:** every fault becomes a `HarnessError` naming the stage and resource.
**Acceptance:** all tests pass; 20 sessions in a row leave no resources; an interrupted session is recoverable.
**Exit gate:** the standard phase ending.
**Evidence:** test log, resource listing before and after 20 sessions.
**Risks and fallback:** slow `docker compose` (measure, then call `docker run` directly behind the same interface); ports not visible in WSL2 (P0-T3 decides); Rust learning curve (P1-T1 and P1-T4 are small on purpose).
**Excluded:** schedules, comparison, findings, parallel workers, support services.
**Defend:** Why write intent before creating a resource? What happens at each possible crash point? Why recreate the container instead of restarting it? How do you stop a child process that has its own children?

---

## P2. Vertical slice and Checkpoint A

**Hours:** 24. **Order:** T1, T2, T3 in order. T4 is independent. T5 needs only T1. Then T6, T7, T8 in order.

**Objective.** Detect the address defect automatically, and not flag its corrected twin.

**Why.** This is the smallest complete test of the comparison idea.

**Depends on:** P1.

**Learn first:** JSON as a tree; HTTP semantics and timeouts; differential testing (McKeeman, "Differential Testing for Software"); what an oracle is.

**Files:** `src/{plan,replay,signature}.rs`, `src/run/{mod,http}.rs`, `src/trace/*`, `src/compare/{mod,path,diff,judge}.rs`, `src/schedule/text.rs`, `src/report/terminal.rs`, `tests/docker_slice.rs`, `tests/docker_faults.rs`.

### P2-T1 · Trace store and redaction · 3 h · after P1-T4

- [ ] Types from section 18; one JSON file per run plan, written to a temporary file and renamed.
- [ ] Tests: `trace_round_trips`; `large_integers_survive` (9007199254740993); `authorization_is_never_written`; `secret_capture_is_never_written`, including inside later request paths and bodies; `format_version_mismatch_is_refused`; `trace_size_limit_invalidates_run`.
- [ ] Verify: `cargo test trace`.

### P2-T2 · HTTP execution and captures · 3 h · after P2-T1, P1-T6

**Interface:** `perform(op: &Operation, v: Version, base: &Url, bindings: &mut Bindings, limits: &Limits) -> Result<OpOutcome, HttpFailure>`

- [ ] Tests against a local test server: 200, 404 and 500 are all observations; redirects aren't followed; timeout gives `HttpFailure::Timeout`; connection refused gives `HttpFailure::Transport`; a body over the limit gives `HttpFailure::TooLarge`; an HTML page, invalid JSON labelled as JSON and an empty 204 become `Text`, `Text` and `Empty`; a capture is substituted and URL-encoded in paths; a missing capture is reported by name; requests are **never retried**, since a retry could repeat a write.
- [ ] Verify: `cargo test http`.

### P2-T3 · Run plan executor · 4 h · after P2-T2, P1-T7

**Interface:** `execute(&mut Session, &Scenario, &RunPlan) -> Trace`; builders `r1`, `r2`, `r2_migrated`, `r1_expanded`, `no_transition` in `plan.rs`.

```text
execute(plan):
  db = clone template of plan.schema
  start plan.initial on db
  for step in plan.steps:
      Op:         perform; on transport failure, check the container:
                    exited by itself, not from memory -> AppCrashed
                    anything else                     -> Invalid
      Transition: migrate, start or stop; failure     -> Invalid
  always: stop apps, drop database; a cleanup failure  -> Invalid
```

- [ ] Unit tests for the builders: exact steps for the address scenario; `r2` never contains a transition; `r1_expanded` leaves out migrations that depend on `stop_v1`.
- [ ] Docker tests: `r1_and_r2_agree_on_address_fixture`; `execute_leaves_no_app_running`; `app_that_migrates_on_startup_is_rejected` (schema compared before and after readiness); `same_plan_twice_gives_same_observations`; `order_of_plans_does_not_matter`.
- [ ] Verify: `cargo test --features docker-tests execute -- --test-threads=1`.

### P2-T4 · Schedule text form · 1 h · after P1-T3

- [ ] `parse(&str, &Scenario) -> Result<Vec<Step>, ScheduleTextError>` and `print(&[Step]) -> String`.
- [ ] Tests: the example in 14.3 round-trips; unknown name, missing operation, wrong operation order, version not running, and missing transition each give a specific error.

### P2-T5 · Strict comparison and judgement · 4 h · after P2-T1

A first version without rules. P5 extends these same functions.

- [ ] Tests for `diff`: equal objects with different key order; changed value with its path; missing and extra fields; `1` against `"1"` is `Type`; `1` against `1.0` is `Value`; list order matters; nested paths; status difference; crash difference.
- [ ] Tests for `judge`: one test for each branch of 13.6 except `expected`; an invalid trace gives `Inconclusive` and **never** no finding; an invalid reference makes everything `Inconclusive`; the prefix check fails when an operation before the first transition differs from R1.
- [ ] Verify: `cargo test compare`.

### P2-T6 · `skew check` and `skew replay`, first version · 2 h · after P2-T3, P2-T4, P2-T5

- [ ] `skew check <scenario> --schedule "<text>"` runs R1 and R2 three times, `R2-migrated`, the no-transition check and the schedule, then prints class, operation, path, expected and actual values, and run validity. Exit codes follow 16.2.
- [ ] It saves a replay file. `skew replay <file>` reruns it and reports the result.
- [ ] CLI tests: codes 0, 1, 3 and 4 are each produced by a suitable case.

### P2-T7 · Fault injection · 4 h · after P2-T6

Each test requires exit code 2, 3 or 4 as listed, and that the output never contains `NO_VIOLATION_FOUND`.

| Fault | Code |
|---|---|
| App container killed from outside with SIGKILL during a request | 4 |
| App exceeds its memory limit | 4 |
| PostgreSQL stopped during a schedule | 4 |
| Docker unavailable at the start | 4 |
| Forwarder stopped | 4 |
| Request timeout | 2 |
| Readiness never reached | 4 |
| Migration exits with 1, also in `R2-migrated` | 3 |
| Migration hangs | 4 |
| Trace folder not writable | 4 |
| Reference run fails, schedule succeeds | 4 |
| Cleanup fails after a clean result | 4 |

An outside kill looks like a crash. Skew treats exit by signal 9 as a harness problem, because it can't tell who sent it. ADR 011 records this.

### P2-T8 · Checkpoint A · 3 h · after P2-T7

- [ ] Run the faulty and corrected fixtures 20 times each, then a mixed order of both.
- [ ] Record stage timings: cold start, warm start, readiness, template, clone, migration, requests, comparison, cleanup. At least 30 samples each for start, clone and cleanup. Report median and 95th percentile.
- [ ] Fill in `docs/evidence/checkpoint-a/report.md`: A1 to A11, each with a command, a result and a file.

**Expected result:** the faulty fixture reports one `BEHAVIORAL_DIVERGENCE` at `read-address`, `$.address`, pattern `refs_agree`. The corrected one reports nothing.
**Acceptance:** section 23.1.
**Exit gate: Checkpoint A.** No later phase starts without the owner's written decision.
**Evidence:** `docs/evidence/checkpoint-a/`.
**Risks and fallback:** hidden differences between runs (find the source; never hide it with a rule); slow restarts (measure now, improve in P7).
**Excluded:** schedule generation, rules, invariants, attribution, minimizer, other fixtures.
**Defend:** Why isn't R1 or R2 a perfect oracle? Why is a 500 response an observation, but a timeout isn't a pass? Why use one executor for references and schedules? What do 20 clean runs prove?

---

## P3. Freeze the evaluation protocol

**Hours:** 4. **Order:** T1, then T2.

**Objective.** Fix how Skew will be judged before tuning it.

**Why.** Rules chosen after seeing results can be bent, even by accident.

**Depends on:** Checkpoint A.

**Learn first:** holdout sets; preregistration; selection bias; confidence intervals for small samples.

**Files:** `bench/protocol/protocol.md`, `selection.md`, `fixture-template.md`, `exposure-log.md`; `docs/benchmark-method.md`.

### P3-T1 · Write and freeze the protocol · 3 h · after P2-T8

- [ ] Copy sections 22 and 23 into the protocol as numbered rules. Include the mechanism mix, seven fixed scenarios, exploration order with tie-break, budgets, seeds 1 to 20, scoring formula, coverage rule, reference workload and baseline time limit.
- [ ] Fix the real-migration selection rule: apps with PostgreSQL, an HTTP API, a Compose setup, versions still obtainable and scriptable login; sampling frame, random seed, definition of "relevant", and how the pilot and held-out sets are drawn.
- [ ] Tag the commit `protocol-v1`. Later changes need a new version, a reason, and a statement of which results had already been seen.
- [ ] Add the CI check that no fixture name appears in `src/`.

### P3-T2 · Fixture template and sealed repository · 1 h · after P3-T1

- [ ] Write a one-page template: API description, mechanism, expected behaviour for the faulty and corrected versions, allowed rules, provenance label.
- [ ] The owner creates the private `skew-sealed` repository. Confirm that the Claude Code deny rule blocks its path.

**Negative check:** a pull request that adds a fixture name to `src/` must fail CI.
**Acceptance:** the protocol has no "to be decided" entries, and the tag exists.
**Exit gate:** the owner approves `protocol-v1`.
**Evidence:** tag, CI log of the failing negative check.
**Risks and fallback:** a rule proves unworkable (publish `protocol-v2` with the reason, before opening sealed cases).
**Excluded:** writing fixtures, any engine code.
**Defend:** What is benchmark leakage? Why must budgets be combined by a rule fixed in advance? Why is this not independent validation?

---

## P4. Schedule generator

**Hours:** 10. **Order:** T1 first. T2 and T3 are independent. T4 follows T3.

**Objective.** Generate every legal schedule exactly once, in reproducible orders.

**Depends on:** P3. Independent of P5.

**Learn first:** depth-first search; combinations; partial orders; pairwise interaction testing; property-based testing.

**Files:** `src/schedule/{mod,generate,order,fixed}.rs`, `tests/schedule_oracle.rs`.

### P4-T1 · Generator · 4 h · after P3-T1

**Interface:** `schedules(&Scenario, Outcome) -> impl Iterator<Item = RunPlan>`; algorithm in section 14.

- [ ] Tests: `n = 0` gives 1; `n = 1` gives the exact seven schedules, listed in the test; `only: [v2]` operations never run before `start_v2`; a scenario with no legal schedule is an error that says why; `after` lists allowing two orders give both; a batched backfill adds a phase; abort leaves V1 serving the probes; setup and probes never move.
- [ ] Properties: every result is legal under a separately written checker; no duplicates; operation order is kept; two runs give the same list.
- [ ] Verify: `cargo test schedule`.

### P4-T2 · Independent verification · 2 h · after P4-T1

- [ ] In `tests/schedule_oracle.rs`, write a brute-force checker that shares **no code** with the generator: build every interleaving and every version assignment, then filter. Compare the sets, not only the counts, for `n ≤ 4`, both outcomes, and three other transition sets, including one with a partial order.
- [ ] Regression counts for `complete`: 1, 7, 30, 102, 303, 825, 2,116, and 12,381 for `n = 8`. For both outcomes with probes, `n = 4` gives 606.
- [ ] Test the formula against the oracle in test code only.

### P4-T3 · Orders and fixed scenarios · 3 h · after P4-T1

**Interface:** `order(Vec<RunPlan>, &Order) -> Vec<RunPlan>`, with `Order::{Exhaustive, Systematic, Random { seed }}`; `fixed(&Scenario) -> Vec<RunPlan>`.

- [ ] Tests: every order is a permutation of the input; the same seed gives the same order; the first ten positions for seed 1 are fixed in a test, so a library change is noticed; `systematic` covers at least as many interaction features as generation order at every prefix for `n = 3`; the seven fixed scenarios for `n = 4` match text written in the test; above 5,000 the sample is seeded and reported.

### P4-T4 · `skew plan` · 1 h · after P4-T3

- [ ] Prints counts by outcome, estimated time from measured costs and the first schedules. `--all` prints every one. It starts nothing.

**Expected result:** `skew plan fixtures/dev/address` prints correct counts without Docker running.
**Failure handling:** impossible scenarios end with code 3 and the constraint responsible.
**Acceptance:** set equality with the oracle; all counts match.
**Exit gate:** the standard phase ending.
**Evidence:** test log, count table.
**Risks and fallback:** slow greedy order (the 5,000 limit; report the time).
**Excluded:** skipping equivalent schedules, automatic operation generation.
**Defend:** Derive S(n) on a whiteboard. Why must the oracle share no code? What does interaction coverage promise, and what doesn't it? Why sample without replacement?

---

## P5. Comparison engine

**Hours:** 18. **Order:** T1 to T5 in order. T6 and T7 are independent.

**Objective.** Reduce false alarms without hiding real defects.

**Depends on:** P3. Independent of P4.

**Learn first:** equivalence relations; bijections; canonical forms; precision and recall; metamorphic testing.

**Files:** `src/compare/*`, `src/signature.rs`, `src/scenario/validate.rs`.

### P5-T1 · Paths and views · 3 h · after P3-T1

- [ ] `JsonPath` with `$`, `.name`, `[0]`, `[*]`. A `view` maps version-specific paths to common names before comparison.
- [ ] Tests: parse and print round-trip; invalid syntax gives a position; a view that maps two sources to one name is an error; an unmapped field is **still compared**; a view path that matches nothing produces a warning.

### P5-T2 · Identity matching · 3 h · after P5-T1

- [ ] Implement section 13.5. Maps belong to one comparison and never carry over.
- [ ] Tests: consistent renaming passes; one left value to two right values fails; two left values to one right value fails; separate namespaces don't interact; two unmatched pairs in an unordered list give `Inconclusive`; an ID with no rule is compared strictly.
- [ ] Properties 3 and 4 from section 21.

### P5-T3 · Rules · 4 h · after P5-T2

- [ ] Implement 13.4. Confirm the current `jiff` version before adding it.
- [ ] For each rule: one test that accepts a legitimate difference and one that still reports a real defect. Examples: an unordered list with one element missing; a timestamp earlier than `not_before`; a different value under `same_number`.
- [ ] Tests: a timestamp without a time zone fails its rule with a clear message; two rules for one path is an error; `ignore` without a reason is an error; an unused rule warns; each hidden strict difference is counted.

### P5-T4 · Stability · 2 h · after P5-T3

- [ ] Compare repeated references. Paths that differ after rules become unstable.
- [ ] Tests: a random field without a rule is `Inconclusive` while its neighbours are still judged; a field unstable only in R2 affects only decisions that need R2; a status that varies makes the whole operation inconclusive.

### P5-T5 · Judgement with expected differences · 3 h · after P5-T4

- [ ] Complete 13.6, including `expected`, single-version operations, `downstream`, and grouping of the same `VERSION_DIFFERENCE` across schedules.
- [ ] Table-driven test covering every combination of: references equal or not, mixed result equal to R1, R2 or neither, serving version, rule present or not, and path stable or not.
- [ ] Test: an expected difference whose relation fails is reported as a divergence.

### P5-T6 · Failure identity · 2 h · after P5-T5

- [ ] `Signature` as in 15.2, plus value origin and the repeated-literal warning.
- [ ] Tests: list position doesn't change identity; raw values don't change it; serving version, kind and pattern do; the address defect's origin is `create-customer`.

### P5-T7 · Rule report and suggestions · 1 h · after P5-T5

- [ ] Report each rule with its reason and count. For unstable paths, print a suggested rule as text only.
- [ ] Test: suggestions never change a result.

**Expected result:** saved traces from P2 give the same findings as before.
**Failure handling:** a comparator panic is caught and becomes a harness failure (code 4).
**Acceptance:** all five comparator laws hold; every rule has both kinds of test.
**Exit gate:** the standard phase ending.
**Evidence:** test log, mutation notes: break each rule by hand once and record that a test fails.
**Risks and fallback:** rule language grows (a new kind of rule needs an ADR).
**Excluded:** learned rules, tolerances for numbers, response header comparison beyond selected names.
**Defend:** Why match IDs instead of deleting them? Give a bug that `ignore` would hide. Why can a value that matches neither reference still be legitimate? Why does an unstable field not become a pass?

---

## P6. Exploration, attribution and reporting

**Hours:** 18. **Order:** T1 first. T2, T3, T4 and T5 are independent. T6 is last.

**Objective.** Run many schedules, count honestly and explain findings by experiment.

**Depends on:** P4 and P5.

**Learn first:** controlled experiments; necessary and sufficient conditions; state-space exploration.

**Files:** `src/{explore,attribute,invariant,replay}.rs`, `src/report/*`.

### P6-T1 · Exhaustive explorer · 3 h · after P4-T3, P5-T5

**Interface:** `explore(&mut dyn Execute, &Scenario, &ExploreOptions) -> Exploration`, with budget by count or time.

- [ ] Fake-runner tests: every schedule runs once; a budget stops with exact coverage; an invalid run is counted and exploration continues; three harness failures in a row stop it; each finding is confirmed by three reruns; an unconfirmed finding becomes `Inconclusive`; an interruption keeps completed results.
- [ ] Test: with any invalid run, the summary isn't an unqualified `NO_VIOLATION_FOUND`.

### P6-T2 · Prefix and no-transition diagnosis · 2 h · after P6-T1

- [ ] Implement 16.4. Fake-runner tests for its three outcomes: instability, suspected harness malfunction, undetermined.

### P6-T3 · Probes · 3 h · after P6-T1

- [ ] Implement 12.5 with `fingerprint`.
- [ ] Fixture: a stable-app variant whose `GET` increases a view counter.
- [ ] Tests: undeclared change is rejected with code 3; an acknowledged one runs and is named in the report; `POST` without `observational` is rejected; a 500 from a probe is an observation; the probe uses V2 after `complete` and V1 after `abort`.

### P6-T4 · Attribution · 4 h · after P6-T1

- [ ] Implement 16.3. Reuse results already explored, but always confirm with three new runs.
- [ ] Fake-runner tests: a failure that needs both the writer's version and the backfill position reports **both**; an intervention that only changes the identity isn't a factor; an invalid intervention run is "not tested", never "not necessary"; no necessary factor found keeps "suspected".
- [ ] Docker test: the address fixture reports the version of `update-address` and the position of `backfill` among its factors.

### P6-T5 · Invariants · 2 h · after P6-T1

- [ ] Implement 16.5.
- [ ] Tests: a write inside an invariant fails; a slow query times out and is `Inconclusive`; an SQL error is `Inconclusive`, not a pass; a violation in R1 is marked as needing no rollout; `valid_from` is respected.

### P6-T6 · Reports and replay · 4 h · after P6-T4, P6-T5

- [ ] Terminal and JSON reports with every item from 23.5, rules used, evidence strength and the standard wording of 16.3. JSON has a format version.
- [ ] Extend replay to full findings, and check image digests.
- [ ] Database differences are captured on a rerun of the failing schedule.
- [ ] Tests: the JSON contains no secret from the fixture; a changed image gives `inconclusive`, not `not_reproduced`; exit code order follows 16.2; the word "proved" never appears for a divergence.

**Expected result:** `skew check fixtures/dev/address` explores all schedules, groups the same failure once and names the necessary factors.
**Failure handling:** partial results are always saved and marked partial.
**Acceptance:** the exhaustive run on faulty and corrected `address` matches `expected.md`; every report field is present.
**Exit gate:** the standard phase ending.
**Evidence:** both reports, replay log.
**Risks and fallback:** attribution costs too many runs (limit interventions, report the rest as not tested).
**Excluded:** minimization, parallel runs, schedule skipping.
**Defend:** Why several factors instead of one cause? Why is a changed identity not enough? What does "necessary in this context" exclude?

---

## P7. Performance on the target computer

**Hours:** 11. **Order:** T1, T2, T3 in order. T4 is independent.

**Objective.** Learn whether the 15-minute target is realistic, without weakening correctness.

**Depends on:** P6.

**Learn first:** latency and throughput; medians and percentiles; Amdahl's law; container cold and warm starts.

**Files:** `src/run/session.rs`, `src/explore.rs`, `bench/analysis/timing.py`, `fixtures/apps/{customers,orders}`.

### P7-T1 · Reference workload · 3 h · after P6-T6

- [ ] Build the `customers` (Python) and `orders` (Node.js) reference scenarios exactly as in 23.5.
- [ ] Save timings per stage for one worker, all 303 schedules. Report diagnostic overhead separately.

### P7-T2 · Isolated workers · 3 h · after P7-T1

> **Amended** by [correction](plan-corrections.md) F and G: each worker needs two kinds of forwarder, and memory limits the number of workers.

- [ ] `--workers N`: each worker has its own PostgreSQL, networks, forwarders and apps. Nothing is shared except read-only images. Results are combined in schedule order.
- [ ] Docker tests: one and three workers give identical findings; one worker's failure doesn't affect the others; cleanup covers all workers; the default is limited by available memory.

### P7-T3 · Measure and freeze · 2 h · after P7-T2

- [ ] Measure 1, 2 and 3 workers, five times each, for both apps, plus the 6-operation workload with a 15-minute budget.
- [ ] Freeze the worker count for Checkpoint B.

### P7-T4 · Support services and login · 3 h · after P6-T6

Needed by real apps, and built now so that the engine can be frozen before evaluation.

- [ ] `support_services` lists extra services, such as a cache. They pass the same Compose allowlist and are created again for every schedule.
- [ ] Captures from response headers, including cookies, treated as secrets by default.
- [ ] Docker tests: a cache is empty in each schedule; a support service that never becomes ready is a harness failure; a session cookie works in later requests and never appears in the trace.

**Negative case:** with too little memory, the run must report `Inconclusive` results and never lose schedules silently.
**Acceptance:** identical results for any worker count; complete timing table. **Meeting 15 minutes isn't an acceptance condition here**; it is judged at Checkpoint B.
**Exit gate:** the standard phase ending.
**Evidence:** raw timings, hardware record, summary.
**Risks and fallback:** memory pressure (fewer workers); target out of reach (report it; investigate only resets that can be checked against the clean baseline).
**Excluded:** keeping apps running between schedules, snapshots after setup, skipping schedules.
**Defend:** Where does the time go? Why not reuse a running app? How do you know that parallel runs don't affect each other?

---

## P8. Benchmark fixtures

**Hours:** 22. **Order:** T1 first. T2 and T3 are independent. T4 is independent of all three and uses a separate session.

**Objective.** Build fair evidence, including cases where Skew should stay quiet.

**Depends on:** P6 for running; P7-T1 for the base apps; P3 for rules.

**Learn first:** expand and contract migrations; dual writes; false positives; experimental controls.

**Files:** `fixtures/dev/*`, `fixtures/controls/*`, `bench/run_fixtures.py`.

Fixtures reuse the `customers` and `orders` apps with small patches. Most use three operations, which gives 204 schedules over both outcomes.

### P8-T1 · Fixture runner · 2 h · after P6-T6

- [ ] `bench/run_fixtures.py` runs a set, checks each `expected.md` hash was committed before the first run, and stores raw reports under `bench/results/<date>-<commit>/`. It never overwrites a result.
- [ ] Test: a changed `expected.md` is refused.

### P8-T2 · Development defects · 8 h · after P8-T1, P7-T1

`address` exists. Add five, each with a corrected twin and an `expected.md` committed first:

| Fixture | Defect |
|---|---|
| `partial-dual-write` | V2 writes only the new column, so V1 shows an old value |
| `name-split` | The backfill splits names at the first space and loses a middle name |
| `status-default` | The new column's default doesn't mean the same as V1's missing value |
| `late-backfill` | An unconditional backfill overwrites values V2 wrote before it ran |
| `price-units` | V2 stores cents while V1 reads units |

- [ ] First check that each version passes its own tests. A defect visible in a pure version isn't a rollout defect.

### P8-T3 · Legitimate changes · 6 h · after P8-T1, P7-T1

Twelve controls: random UUIDs; timestamps; an unordered list; a new response field; a renamed field with a view; decimal notation; number to string ID with a view; declared rounding change; random token; a batched backfill done correctly; an additive nullable column; and a list with no defined order.

- [ ] The last has unavoidable nondeterminism. Its expected result is `INCONCLUSIVE`, not clean, so it counts as an uncounted control under the coverage rule.
- [ ] Record every rule each control needs and why.

### P8-T4 · Sealed defects · 6 h · after P3-T2, P7-T1

- [ ] In a **separate session** in `skew-sealed`, with only the template, the mechanism mix and the two base apps, write six defects and corrected twins. That session must not read `src/` or run Skew.
- [ ] Check them by running each version's own tests and the documented steps with `curl`.
- [ ] Commit only the hashes to the main repository, and log who saw them.

**Expected result:** development results are recorded, including misses.
**Failure handling:** if a fixture turns out wrong, fix it in a new version and keep the old result.
**Acceptance:** 6 development pairs, 12 controls and 6 sealed hashes; no defect-specific rule.
**Exit gate:** `src/` is frozen with tag `engine-b1`. After this, only harness faults may be fixed before P10, each logged with its effect on earlier results.
**Evidence:** results folder, exposure log.
**Risks and fallback:** fixtures too easy (the fixed scenarios will show it); time overrun (reduce polish, never the number of controls).
**Excluded:** opening sealed cases, tuning for one fixture.
**Defend:** Why does each defect need a corrected twin? How could you accidentally train on the sealed set? Why is a planted bug weaker evidence than a historical one?

---

## P9. External evidence

**Hours:** 41. **Order:** T1 then T2. T3 then T5. T4 is independent.

**Objective.** Test Skew against documented defects, other tools and real apps.

**Depends on:** P3 for T1 and T3; P6 for the rest.

**Learn first:** reading incident reports; Alembic, Django and Prisma migrations; fair tool comparison.

**Files:** `fixtures/historical/*`, `bench/baselines/*`, `bench/protocol/sample.csv`.

### P9-T1 · Historical search · 4 h · after P3-T1

- [ ] Log every query, source and candidate with a reason for acceptance or rejection. If fewer than three suitable cases are found, continue to at least 8 hours in total; the extra time is contingency.
- [ ] Starting candidates:
  - [GitLab service templates](https://gitlab.com/gitlab-com/gl-infra/infrastructure/-/issues/9176): well documented. A trigger copied `template` to `instance` while different versions cleared different columns.
  - [GitLab Markdown cache](https://docs.gitlab.com/development/multi_version_compatibility): needs study.
  - [pyn startup backfill](https://github.com/avalon-initiative/pyn/issues/2505) and [Hologram backfill](https://github.com/bartblast/hologram/issues/2022): **titles only have been seen.** Hologram may need concurrency, which is out of scope.

### P9-T2 · Historical reproductions · 6 h · after P9-T1, P6-T6

- [ ] For each accepted case, write the source, the claimed cause, what was simplified and the provenance label. Commit `expected.md` first.
- [ ] Reproduce the documented wrong result by hand. **Skew's first run on these cases happens in P10**, so they can't influence the engine. Only check that the scenario file loads and R1 and R2 complete.

### P9-T3 · Sample real migrations · 4 h · after P3-T1

- [ ] Take the [110 repositories](https://github.com/MrSatan/expand-contract-verify-replication), filter by the frozen rules, sample 30 migrations with the recorded seed, and classify each as relevant or not **before** any run.
- [ ] Draw the pilot of three, then set aside the held-out list without opening its code further.
- [ ] Report that this population is filtered and can't show how common the problem is in industry.

### P9-T4 · Baselines · 7 h · after P8-T2

- [ ] Confirm each tool's licence and install it in its own container.
- [ ] Write adapters for app tests, the static verifier and migration-safety-checker. Each returns `detected`, `not_detected`, `not_applicable` or `tool_error`, with setup time.
- [ ] Add fixed scenarios with general invariants, and with comparison, using Skew's own runner.
- [ ] Negative test: a tool crash is `tool_error`, never `not_detected`.
- [ ] Check each adapter on one example the tool is documented to catch.

### P9-T5 · Pilot apps · 20 h · after P9-T3, P7-T4

- [ ] Integrate three real migrations. **Stop each at 8 hours** and record time by cause: build, login, workload, rules.
- [ ] Run V1, V2 and the migration alone first. If a pure version fails its own workload, the app is unsuitable; draw the next one from the frozen list and log it.
- [ ] If a possible new defect appears, reproduce it by hand first. The owner decides whether to contact the maintainers.

**Expected result:** a table of cases with provenance, applicability and setup time.
**Failure handling:** a failed integration is a result, not something to drop.
**Acceptance:** the search log is complete; every suitable case is reproduced by hand; baselines pass their known example; three pilot attempts are recorded.
**Exit gate:** the standard phase ending.
**Evidence:** search log, sample file, integration time sheets.
**Risks and fallback:** too few historical cases (threshold 6 allows for it); the 20 hours assume that not every app uses its full 8 (worst case 24).
**Excluded:** claims about upstream projects, testing anyone's live service.
**Defend:** What makes a reproduction faithful? Why isn't "not applicable" a miss? What does a 30-migration sample tell you?

---

## P10. Checkpoint B

**Hours:** 8. **Order:** T1, T2, T3 in order.

**Objective.** Decide honestly whether to continue.

**Depends on:** P7, P8 and P9.

**Learn first:** ablation studies; medians and spread; how multiple comparisons mislead.

**Files:** `bench/analysis/*.py`, `docs/evidence/checkpoint-b/*`.

### P10-T1 · Open the sealed set and run everything · 3 h · after P7-T3, P8-T3, P8-T4, P9-T2, P9-T4, P9-T5

- [ ] Confirm the `engine-b1` tag, record hashes, log the exposure, then run all sets exhaustively once. Keep the raw first results.
- [ ] Rerun a random 10% of schedules to check that results are deterministic.
- [ ] Planned machine time: 36 planted and control fixtures with about 204 schedules each at 3.1 s is about 6.3 hours, plus historical cases. Run it overnight.

### P10-T2 · Analysis and ablation · 3 h · after P10-T1

- [ ] Write the analysis scripts against development data first, and commit them before the sealed results exist.
- [ ] Produce every table for sections 22.6 and 23, separated by provenance.
- [ ] Test: a hand-made results file with known answers gives the expected scores, including a tie, an undetected fixture and an inconclusive one.

### P10-T3 · Decision record · 2 h · after P10-T2

- [ ] Fill in thresholds 1 to 8 with value, interval, evidence and pass or fail. Apply 23.3 mechanically.
- [ ] List what Skew missed, every deviation from the protocol, and the internal-holdout limitation.
- [ ] The owner signs the decision.

**Expected result:** GO, PROVISIONAL GO, PIVOT or STOP. All four are acceptable outcomes of this phase.
**Failure handling:** if a harness fault affects results, fix it, rerun everything affected and publish both sets.
**Acceptance:** another person could recompute every number from the saved files with one command.
**Exit gate: Checkpoint B.** Nothing after this point starts without the owner's signed decision.
**Evidence:** `docs/evidence/checkpoint-b/`.
**Risks and fallback:** temptation to adjust rules (the protocol is frozen; changes are recorded as deviations).
**Excluded:** new features, comparator changes.
**Defend:** Which component earned its place? What would have changed your mind? What can't 12 planted defects show?

---

## Phases after Checkpoint B

These are **conditional**. Tasks are described at interface level and must be re-planned with the writing-plans skill after the decision. Hours are rough.

## P11. Counterexample minimization

**Hours:** 20. **Order:** tasks run in the order shown by their `after` fields.

**Objective.** Turn a long failing scenario into a short one that still fails the same way.

**Depends on:** GO, or PROVISIONAL GO. **Decided by B:** if exploration is dropped, schedule simplification is dropped too.

**Learn first:** delta debugging; monotonicity and why it can fail; caching. **Environment:** as before. **Files:** `src/minimize/*`.

- [ ] **P11-T1 · Pure ddmin · 5 h · after P10-T3.** `ddmin<T>(items, test) -> Reduction`, with outcomes same, different, clean and inconclusive. Tests: known minimal sets, non-monotonic cases, inconclusive results, budget limit, and a 1-minimal check by brute force for up to 8 items.
- [ ] **P11-T2 · Scenario reduction · 7 h · after P11-T1.** Dependency closure, projected schedule, new references for each workload, cache by workload hash. Tests: a dependent operation is removed with its source; the failing operation is never removed; a different identity is saved separately.
- [ ] **P11-T3 · Schedule simplification and claims · 4 h · after P11-T2.** Tests: every condition that must limit the claim to `reduced`.
- [ ] **P11-T4 · Evaluation · 4 h · after P11-T3.** Size before and after, runs used, reproduction rate over all known findings.

**Expected result:** the address failure reduces to create, update and read.
**Verify:** `cargo test minimize`, then `skew minimize <replay file>`.
**Acceptance:** every reduced case reproduces in 5 of 5 replays; no `verified_1_minimal` claim without a complete final pass.
**Exit gate:** the standard phase ending. **Evidence:** reduction table.
**Risks and fallback:** cost (limit runs, report `reduced`).
**Excluded:** global minimality, changing input values.
**Defend:** Explain ddmin on a whiteboard. Why can removing one item create a different bug? What does 1-minimal not mean?

## P12. CI integration and usability

**Hours:** 20. **Order:** tasks run in the order shown by their `after` fields.

**Objective.** Make Skew practical in a pull request. **Depends on:** P11. **Decided by B:** default budget and order.

**Learn first:** CI permissions, caching, exit codes. **Files:** `src/cli.rs`, `src/report/*`, `action/`, `docs/guide/`.

- [ ] **P12-T1 · `skew init` and error messages · 6 h · after P11-T4.** Creates a commented scenario. Test: every validation error names a field and a fix.
- [ ] **P12-T2 · GitHub Action · 5 h · after P12-T1.** Runs with read-only permissions and uploads redacted traces. Negative test: a harness failure fails the job, with a different message from a finding.
- [ ] **P12-T3 · `skew self-test` and `skew doctor` · 3 h · after P12-T1.** Runs the stable fixture and the environment checks.
- [ ] **P12-T4 · User guide · 6 h · after P12-T2, P12-T3.** Quick start, how to choose operations and probes, rules and their risks, what results mean.

**Expected result:** someone new detects the address defect in under 30 minutes using only the guide.
**Verify:** follow the guide on a clean WSL2 user account and in a clean CI job.
**Acceptance:** exit codes behave the same locally and in CI. **Evidence:** CI links, timed walkthrough.
**Exit gate:** the standard phase ending. **Risks and fallback:** CI machines are slow (smaller documented budget with visible coverage).
**Excluded:** other CI systems, dashboards.
**Defend:** Why does inconclusive have its own exit code? What could a malicious pull request do?

## P13. MVP release

**Hours:** 14. **Order:** tasks run in the order shown by their `after` fields.

**Objective.** Publish an honest first version. **Depends on:** P12. **Decided by B:** which claims are allowed.

**Learn first:** semantic versioning, licences, release builds. **Files:** `README.md`, `docs/limitations.md`, `CHANGELOG.md`, `LICENSE`.

- [ ] **P13-T1 · Security and safety review · 5 h · after P12-T4.** Repeat every fault-injection and cleanup test, scan saved traces for secrets, and check dependencies for advisories.
- [ ] **P13-T2 · Documentation review · 4 h · after P13-T1.** Each claim in the README links to evidence. Repeat the prior-art search.
- [ ] **P13-T3 · Release · 5 h · after P13-T2.** Licence chosen by the owner, checksummed Linux binary, clean install test, tag `v0.1.0` after the owner approves.

**Expected result:** a tagged release that installs on a clean WSL2 system.
**Verify:** `scripts/verify.sh` on the tagged commit.
**Acceptance:** section 31, MVP. **Exit gate:** the owner's release approval. **Evidence:** release checklist.
**Risks and fallback:** a safety test fails (no release). **Excluded:** novelty claims not supported by the search.
**Defend:** What can Skew not detect? Why should someone trust its silence, and how far?

## P14. Held-out evaluation

**Hours:** 30. **Order:** tasks run in the order shown by their `after` fields.

**Objective.** Measure value on real migrations not used before. **Depends on:** P13. **Decided by B:** sample size, app types.

**Learn first:** evaluation design, responsible disclosure. **Files:** `bench/results/`, `docs/evaluation.md`.

- [ ] **P14-T1 · Freeze protocol v2 · 3 h · after P13-T3.** Size, rules, budgets and engine tag.
- [ ] **P14-T2 · Integrate held-out migrations · 20 h · after P14-T1.** Target four to six, each limited to 5 hours. Failures are reported.
- [ ] **P14-T3 · Run and analyse · 5 h · after P14-T2.** Same baselines and tables as Checkpoint B.
- [ ] **P14-T4 · Check possible defects · 2 h · after P14-T3.** Manual reproduction first. The owner decides on contact with maintainers.

**Expected result:** an honest table, even if it contains no new defects.
**Verify:** one command recomputes all tables. **Acceptance:** all attempts appear in the results.
**Exit gate:** the standard phase ending. **Evidence:** raw results and protocol tag.
**Risks and fallback:** integration takes too long (fewer apps, stated clearly). **Excluded:** tuning after opening the set.
**Defend:** How did you avoid choosing favourable apps? What can and can't you generalize?

## P15. Sound schedule reduction

**Hours:** 18. **Order:** tasks run in the order shown by their `after` fields.

**Objective.** Run fewer schedules without losing findings. **Depends on:** P14. **Decided by B:** skipped if exploration is dropped or cost is already acceptable.

**Learn first:** commutativity, partial-order reduction, soundness. **Files:** `src/schedule/reduce.rs`.

- [ ] **P15-T1 · Write the argument · 5 h · after P14-T4.** An ADR stating when two neighbouring steps can be swapped, and every assumption about hidden state, clocks, sequences and locks.
- [ ] **P15-T2 · Implement, off by default · 8 h · after P15-T1.** The report shows "reduced under assumptions".
- [ ] **P15-T3 · Check against exhaustive runs · 5 h · after P15-T2.** Every fixture must give identical findings. Include a fixture that breaks each assumption, to show what is lost.

**Expected result:** fewer runs with the same findings, or a documented negative result.
**Verify:** compare both modes on every fixture. **Acceptance:** any lost finding keeps the feature experimental.
**Exit gate:** the standard phase ending. **Evidence:** comparison table.
**Risks and fallback:** no sound rule for black-box apps (publish that; keep exhaustive mode). **Excluded:** heuristic skipping presented as sound.
**Defend:** What does soundness mean here? Which assumption is most likely to be false?

## P16. Flagship release

**Hours:** 20. **Order:** tasks run in the order shown by their `after` fields.

**Objective.** Present the finished work so others can check it. **Depends on:** P15, or P14 if P15 is skipped.

**Learn first:** technical writing, reproducible research. **Files:** `docs/`, `README.md`.

- [ ] **P16-T1 · Technical report · 9 h · after P15-T3.** Problem, method, results, failures, limitations, related work.
- [ ] **P16-T2 · Reproduction package · 5 h · after P16-T1.** One command recreates the tables from saved data; a second reruns a small part.
- [ ] **P16-T3 · Release and interview preparation · 6 h · after P16-T2.** Tag `v1.0.0` after approval. Practise the whiteboard topics in section 28.

**Expected result:** an outside reader can check the main results.
**Verify:** run the package on a clean machine. **Acceptance:** section 31, flagship.
**Exit gate:** the owner's approval. **Evidence:** clean-machine log.
**Risks and fallback:** weak results (publish them as they are). **Excluded:** dashboard.
**Defend:** the whole design, in five minutes and in thirty.

---

# Part IV. Governance, learning, risks and delivery

## 25. CLAUDE.md

Proposed content:

```markdown
# Skew

Finds behaviour changes caused by rolling deployments. Plan: docs/SKEW_IMPLEMENTATION_PLAN.md.
Current phase and task status: docs/progress.md. Read both before working.

## Before you start
- Work only on the phase named "approved" in docs/progress.md. Never start the next one.
- Read the task, its interfaces and its tests. If the plan is wrong or unclear, stop and say so.

## Hard rules
1. Never claim that something ran, passed or was measured unless you ran it in this session or
   can point to saved evidence. Show the command and the relevant output.
2. Never weaken, skip, ignore or delete a test to get a pass. If the test itself is wrong,
   explain why, get approval, and record it in docs/test-integrity.md in its own commit.
3. Never add a way to connect to a database that Skew didn't create.
4. Never use Docker prune commands, or remove anything without the run's label and journal entry.
5. Never turn an error, timeout or missing result into a pass.
6. Never put a fixture name or fixture-specific behaviour in src/.
7. Never read or search for skew-sealed. Never edit saved results.
8. No new dependency, trait, crate or service without an ADR approved by the owner.
9. A departure from the plan needs an ADR first, not afterwards.
10. Say "divergence", not "bug", unless an invariant failed or a person confirmed it.

## Working method
- Test first. Smallest change that passes. One task per commit, with the task ID.
- Run scripts/verify.sh before saying a task is done.
- Use these words exactly: implemented, executed, verified, partially verified, unverified.
- List what is incomplete at the end of every session, even if nobody asks.
- Explain core algorithms to the owner before writing them, and ask them to restate the idea.

## Commands
cargo test
cargo test --features docker-tests -- --test-threads=1
scripts/verify.sh
```

## 26. Project documents

| File | Contents | Updated |
|---|---|---|
| `README.md` | What Skew does and doesn't do, quick start, status, safety warning about building images | Each gate |
| `docs/adr/NNN-title.md` | Context, decision, alternatives, consequences, status | Before a significant choice |
| `docs/progress.md` | Approved phase, table of task ID, status, commit, evidence and open problems | Each session |
| `docs/test-integrity.md` | Every changed or removed test: reason, approval, commit | When it happens |
| `docs/benchmark-method.md` | Link to the frozen protocol, plus deviations | P3 onward |
| `docs/evidence/<phase>/` | Commands, output, environment, commit, date | Each task that needs evidence |
| `docs/limitations.md` | What Skew can't detect or hasn't tested | Each phase |
| `docs/defects.md` | Problems in Skew: ID, effect on past results, status | When found |
| `docs/learning/<phase>.md` | The owner's own explanations | Each phase, written by the owner |

An evidence record names the claim, exact command, commit, environment, start time, raw output file and status word. **A summary without its raw output isn't evidence.**

A defect that could have affected saved results must list those results, and they must be rerun or marked unreliable.

## 27. Claude Code configuration

### Skills

Three project skills are worth having, because each protects a procedure that is easy to shorten:

| Skill | Use | Main steps |
|---|---|---|
| `skew-phase` | Start or finish a phase | Check approval and prerequisites; list tasks; at the end, run verification, collect evidence, ask the "defend" questions and stop |
| `skew-fixture` | Write a fixture | Use the template; commit expected behaviour first; check both pure versions; add a provenance label; refuse defect-specific rules |
| `skew-evidence` | Record a result | Capture command, commit, environment and raw output; assign a status word |

Skills for general Rust, Docker or testing advice aren't recommended. `CLAUDE.md` and the existing Superpowers skills cover those.

Useful Superpowers skills: `test-driven-development`, `systematic-debugging`, `verification-before-completion`, `requesting-code-review` and, after approval, `executing-plans` for one phase at a time.

### Settings

`.claude/settings.json` should deny reading `../skew-sealed/**`, Docker prune commands, forced pushes, and edits under `bench/results/`. P0-T5 checks the exact syntax against the current documentation. **These rules reduce accidents. They aren't a security boundary.**

## 28. Learning and ownership

### 28.1 Build ourselves or use a library

| Build and be able to explain | Use a library or tool |
|---|---|
| Schedule generator and its independent checker | YAML and JSON parsing |
| Interaction-coverage order | Random number source |
| Comparator, identity matching, judgement table | HTTP and PostgreSQL protocols |
| Attribution by controlled change | Docker |
| Delta debugging and failure identity | Hashing |
| Run journal and ownership checks | File locks, from Rust's standard library |

Claude Code may write code for the left column **only after** the owner has explained the algorithm in `docs/learning/`.

### 28.2 Learning path

| Phase | Whiteboard topic | Interview questions |
|---|---|---|
| P0 to P1 | Life of a run, and each crash point | How does Rust stop you using a removed session? What happens to resources after SIGKILL? |
| P2 | Three traces and one judgement | What is a test oracle? Why can't a passing test suite find this defect? |
| P3 | Data leakage | How do you stop yourself fooling yourself? |
| P4 | Deriving S(n) | What is the complexity? How would you test a generator without repeating its bug? |
| P5 | One-to-one identity matching | How do you compare results containing random IDs? What does your default hide? |
| P6 | Necessary factors | What is the difference between correlation and a controlled change? |
| P7 | Where 15 minutes goes | What limits speed-up? What does isolation cost? |
| P8 to P10 | Ablation table | What does 10 of 12 tell you? Why publish a negative result? |
| P11 | ddmin on eight items | Why 1-minimal and not minimal? |
| P15 | When two steps commute | How is this related to partial-order reduction? |

### 28.3 Primary reading

- [The Rust Book](https://doc.rust-lang.org/book/) and the [standard library documentation](https://doc.rust-lang.org/std/)
- PostgreSQL: [template databases](https://www.postgresql.org/docs/current/manage-ag-templatedbs.html), plus the manual's chapters on concurrency control, roles and `ALTER TABLE`
- Docker: [port publishing](https://docs.docker.com/engine/network/port-publishing/), [Compose networks](https://docs.docker.com/reference/compose-file/networks/), [WSL2 best practices](https://docs.docker.com/desktop/features/wsl/best-practices/)
- [GitLab on running several versions at once](https://docs.gitlab.com/development/multi_version_compatibility)
- [Study of upgrade failures](https://www.cs.purdue.edu/homes/yonglezh/pub/upgrade-sosp21.pdf), [UpFuzz](https://www.usenix.org/system/files/nsdi26-han.pdf), [Tedsuto](https://www.cs.umd.edu/~mwh/papers/tedsuto.pdf)
- [Delta debugging](https://www.st.cs.uni-saarland.de/papers/tse2002/tse2002.pdf)
- McKeeman, "Differential Testing for Software"; Flanagan and Godefroid, "Dynamic Partial-Order Reduction for Model Checking Software"

## 29. Risk register

> **Amended** by [correction](plan-corrections.md) A and G: R7 has no fallback, and R3 is more serious.

| # | Risk | Likelihood | Impact | Early sign | Response |
|---|---|---|---|---|---|
| R1 | Exploration adds little over fixed scenarios | High | High | FS4 to FS7 catch most development defects | Threshold 5; pivot to a simple tool |
| R2 | Real apps are slow or hard to integrate | High | High | First pilot app passes 8 hours | Time limit; record causes; reuse test suites |
| R3 | The 15-minute target can't be met | Medium | Medium | P2-T8 timings | Workers; honest coverage |
| R4 | Rules hide real defects, or strictness causes noise | Medium | High | Many rules per control | Paired rule tests; counts; thresholds 2 and 3 |
| R5 | Evidence is biased, because one person and one assistant write everything | High | High | Sealed cases look like development ones | Frozen protocol, separate session, historical cases, open limitation |
| R6 | Fewer than three historical cases | Medium | Medium | Search log | PROVISIONAL conditions |
| R7 | Network isolation doesn't work on Docker Desktop | Medium | Medium | P0-T3 | Fallback with warning |
| R8 | Hidden state makes results vary | Medium | High | Prefix check fails | Full restart; diagnosis in 16.4 |
| R9 | Rust learning slows progress | Medium | Medium | P1 passes 35 hours | Root-cause analysis, smaller tasks |
| R10 | Another tool adds the same feature | Medium | Medium | Repeated search | Cite it, compare, narrow the claim |
| R11 | Fast code writing outpaces understanding | Medium | High | The owner can't answer a "defend" question | The gate stays closed |

## 30. Timeline and effort

| Milestone | Hours | 18 h/week | 15 h/week | 12 h/week | Approved provisional |
|---|---|---|---|---|---|
| Checkpoint A | 58 | week 4 | **week 4** | week 5 | week 3 |
| Checkpoint B | 190 | week 11 | **week 13** | week 16 | week 9 |
| MVP | 244 | week 14 | **week 17** | week 21 | week 13 |
| Flagship | 312 | week 18 | **week 21** | week 26 | week 18 |

**The total is 312 hours, against the approved provisional 266.** The earlier figure underestimated safe container and database handling, fixtures, baselines and real-app integration. Checkpoint B moves from about week 9 to about week 13 at 15 hours a week.

- Hours exclude unattended machine time and a contingency. **Adding 20% gives about 375 hours, or 25 weeks at 15 hours a week.**
- If time is short, cut scope only in this order: P15, then held-out sample size, then P12 convenience features. Never cut controls, fault injection or the frozen protocol.

**Critical path**

P0-T1 → P0-T5 → P1-T1 → P1-T3 → P1-T5 → P1-T6 → P1-T7 → P2-T3 → P2-T6 → P2-T7 → P2-T8 → P3-T1 → P5-T1 → P5-T2 → P5-T3 → P5-T4 → P5-T5 → P6-T1 → P6-T4 → P6-T6 → P7-T4 → P9-T5 → P10-T1 → P10-T2 → P10-T3 → P11-T1 → P11-T2 → P11-T3 → P11-T4 → P12-T1 → P12-T2 → P12-T4 → P13-T1 → P13-T2 → P13-T3 → P14-T1 → P14-T2 → P14-T3 → P14-T4 → P15-T1 → P15-T2 → P15-T3 → P16-T1 → P16-T2 → P16-T3

This longest dependency chain is about 213.5 of 312 hours. Phase gates are strict, so for one developer the practical path is P0, P1, P2, **Checkpoint A**, P3, P4 and P5, P6, P7, P8, P9, P10, **Checkpoint B**, then P11 onward.

**Can run in parallel:** P4 with P5; P9-T1 and P9-T3 after P3; P1-T2 beside P1-T1; P8-T3 and P8-T4 beside P8-T2; P7-T4 beside P7-T2. With one developer this reduces waiting, not hours.

## 31. Release criteria

### MVP

- Checkpoint B recorded GO, or a PROVISIONAL GO whose conditions were later met.
- `check`, `plan`, `replay`, `minimize`, `clean`, `init`, `doctor` and `self-test` work as documented.
- All fault-injection and cleanup tests pass on the release commit.
- No known way for a failure to be reported as a pass.
- The address defect can be found from the guide in under 30 minutes.
- Limitations, safety warning and evidence links are published.

### Flagship

- All MVP criteria.
- Held-out evaluation published with every attempt.
- Reproduction package works on a clean machine.
- The search for prior art was repeated within the previous month.
- Search reduction is either proven safe on all fixtures or clearly experimental.
- A previously unknown defect confirmed by maintainers is a **stretch goal**, not a requirement.

### Evidence levels

| Level | Evidence | Phase |
|---|---|---|
| 1 | Planted defects detected | P2, P10 |
| 2 | Quiet on controls | P10 |
| 3 | Historical defects reproduced and detected | P10 |
| 4 | Added value on independently selected migrations | P14 |
| 5 | New defect confirmed by maintainers | Stretch |

## 32. Future extensions

Consider only after the flagship release, each with its own evidence: background workers and queues; reverse migrations; faster resets checked against the clean baseline; SQL tracing for diagnosis; statement-level interleaving, if a real failure needs it; generated operations from OpenAPI; MySQL; an interactive timeline.

## 33. Assumptions and unresolved uncertainties

### To be tested by experiment

| # | Assumption | Tested in |
|---|---|---|
| U1 | An internal network plus forwarder works on WSL2 and Docker Desktop and blocks outside access | P0-T3 |
| U2 | App restart takes about 3 seconds | P2-T8, P7 |
| U3 | 303 schedules fit in 15 minutes with parallel workers | P7-T3, P10 |
| U4 | Full restarts remove all state carried between runs | P2-T8 |
| U5 | Results are deterministic enough for offline scoring | P10-T1 |
| U6 | Exploration finds defects that strong fixed scenarios miss | P10 |
| U7 | Strict defaults with a few declared rules are workable on real apps | P9-T5 |
| U8 | The GitLab incident can be reproduced with sequential steps | P9-T2 |
| U9 | At least two more suitable historical cases exist | P9-T1 |
| U10 | Calling the `docker` command is fast enough | P1-T6, P2-T8 |
| U11 | Forwarder and Docker overhead don't change app behaviour | P2-T8 |

### Known limits of the approach

- Bugs present in both versions and visible in no reference are missed.
- Concurrency within or between requests isn't explored.
- Schema mistakes shared by the migration and the fresh V2 schema may be missed (13.2).
- Results cover only the declared operations.
- A divergence isn't proof of a defect.
- The sealed set is an internal holdout.

### Limits of this plan's research

- No competing tool has been run.
- The pyn and Hologram issues couldn't be opened. Only their titles were seen.
- Library versions come from crates.io on 23 December 2026.
- All timing figures so far come from a cloud machine.
- Hour estimates are judgement, not measurement.

## 34. Plan review record

The review compared this plan with the approved design, checked task dependencies by script and corrected these problems:

| # | Problem found | Correction |
|---|---|---|
| 1 | The design's count of 405 for both outcomes ignored final probes | 606 with probes (12.4) |
| 2 | `R1-expanded` would have run migrations that remove the old schema, breaking V1 for a legitimate reason | Only migrations that don't depend on stopping V1 (13.1) |
| 3 | "Suspected cause disappears" would always succeed when the reader's version is flipped, because serving version is part of the identity | A factor counts only if the operation and path are completely clean (16.3) |
| 4 | R2 is not fully independent: it shares the schema definition | Stated as a limit (13.2) |
| 5 | Random and exhaustive search are equal at full budget | Partial budgets with one fixed combined score (23.4) |
| 6 | Minimization and optimization were to be judged at Checkpoint B, before they exist | Moved to P11, P14 and P15 (22.6) |
| 7 | Engine features needed by pilot apps would have been added after the engine freeze | Moved to P7-T4 |
| 8 | Running Skew on historical cases early could have tuned the engine to them | First run is in P10 |
| 9 | The protocol came after the engine it judges | Frozen in P3 |
| 10 | Killing an app from outside looked like an app crash | Signal 9 is treated as a harness failure (12.6) |
| 11 | The common YAML library is deprecated | Replaced (ADR 009) |
| 12 | The hour estimate was too low | Recalculated (30) |

**Requirement coverage**

| Requirement | Phase |
|---|---|
| F1 | P1 |
| F2 | P4 |
| F3, F4 | P2 |
| F5, F6, F7 | P5 |
| F8 | P2, P6 |
| F9, F10 | P6 |
| F11 | P2, P6 |
| F12 | P11 |
| F13 | P6 |
| F14 | P1 |
| N1 to N7 | P1, P2, P4 |
| N8 | P7, P10 |

## 35. How to continue

1. Finish the independent technical review of this document.
2. Approve the plan and name **P0** as the first phase.
3. Choose how to run it. Recommended: one phase per session with `superpowers:executing-plans`, because later tasks depend closely on earlier interfaces and the owner needs time to learn each part. Add a fresh code review at every gate.

Nothing in this document authorizes implementation.
