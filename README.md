# Skew

**Skew tests what happens while two versions of your app share one database.**

That is every rolling deployment: the old and the new version run side by side, and a migration runs in between. Each version can pass all its own tests, and users can still
get wrong data from the mix. Skew runs both versions with a throwaway PostgreSQL database, tries the possible orders of deployment steps and requests, and reports answers that
neither version gives alone.

> **Status: finished research prototype.** The tool works and is tested. The research idea behind it, that trying *every* order finds defects which simpler methods miss, was
> **not** supported by its own benchmark. [The numbers are below.](#results)

## The problem

A rollout moves order notes from the column `note` to `comment`: start the new version, copy the old notes, stop the old version. It looks safe. But a customer changes their note
after the new version starts and before the copy runs:

```text
BEHAVIORAL_DIVERGENCE
  read-order@v2 $.note value refs_agree
  expected: "call before"
  actual:   "leave at door"
  schedule: Schedule(Complete): !expand !start_v2 change-note@v2 !backfill !stop_v1 read-order@v2 change-item@v2
  evidence: the same failure in 3 of 3 reruns, and in 1 of 1 schedules
```

The copy overwrote the customer's change. No error, no crash, just the old note back. In the output, `!step` is a deployment step and `request@v2` is a request answered by the new version.

This example is made up, but the kind of defect is real. GitLab [documents](https://docs.gitlab.com/development/multi_version_compatibility/) incidents in which two versions running
together gave wrong results. Three of them are rebuilt here as small apps.

## Quick start

You need Docker with the Compose plugin (developed with Docker 29.9 and Compose 5.7; older versions are untested), [rustup](https://rustup.rs) and a C linker (`build-essential` on Ubuntu). Developed on Ubuntu in WSL2 with Docker Desktop.
On native Linux, [CI](https://github.com/niantl/skew/actions) runs the checks and the demonstration, but not the full Docker suite. **macOS has not been tested.**

```bash
git clone https://github.com/niantl/skew.git && cd skew
cargo build --release
scripts/demo.sh
```

The demonstration runs the rollout above, then a corrected one in the same order, where Skew finds nothing. It takes about 4 minutes, and longer the first time, when Docker downloads images. To have `skew` on your path, run
`cargo install --locked --path .`.

## Use it on your app

Describe the rollout in a scenario file next to a Compose file with both versions:

```yaml
skew: 1
name: my-rollout
compose: compose.yaml
versions:
  v1: { service: app_v1, port: 8080, ready: { path: /health, status: 200 } }
  v2: { service: app_v2, port: 8080, ready: { path: /health, status: 200 } }
schema: # how to create an empty database for each version
  v1: { service: app_v1, command: ["./migrate", "to-v1"] }
  v2: { service: app_v2, command: ["./migrate", "to-v2"] }
rollout:
  outcomes: [complete, abort] # abort: V2 is stopped instead of V1
  transitions:
    - { id: expand, kind: migrate, service: app_v2, command: ["./migrate", "expand"] }
    - { id: start_v2, kind: start, version: v2 }
    - { id: stop_v1, kind: stop, version: v1 }
setup:
  - id: create-order
    request: { method: POST, path: /orders, json: { note: "leave at door" } }
    capture: { order: { path: $.id, identity: order } }
operations: # Skew places these before, between and after the steps
  - { id: change-note, request: { method: PUT, path: "/orders/{order}/note", json: { note: "call before" } } }
probes: # asked at the end
  - { id: final-read, request: { method: GET, path: "/orders/{order}" } }
```

Skew gives the app its database address in `DATABASE_URL`. Complete scenarios are in [`fixtures/`](fixtures), for example
[`late-backfill.faulty.yaml`](fixtures/dev/planted/late-backfill.faulty.yaml).

| Command | What it does |
|---|---|
| `skew validate scenario.yaml` | Checks the file. Needs no Docker |
| `skew plan scenario.yaml` | Counts the possible orders and estimates the time. Needs no Docker |
| `skew check scenario.yaml` | Runs all of them and prints a report, also saved as JSON |
| `skew check scenario.yaml --order systematic --max-schedules 20` | Runs the 20 most different ones first |
| `skew check scenario.yaml --schedule '…'` | Runs one order |
| `skew replay .skew/runs/<run>/finding-1.json` | Runs a saved finding again |
| `skew up scenario.yaml` | Starts one version to try requests by hand |
| `skew clean` | Lists what an interrupted run left behind; `--apply` removes it |

**Exit codes:** 0 nothing found, 1 divergence or broken invariant, 2 inconclusive or undeclared difference between the versions, 3 invalid scenario, 4 Skew or Docker failed.
Failures and timeouts never count as a pass. A limited run that finds nothing also exits with 0 and prints its coverage; `--require-complete` turns that into 2.

**Expect to write rules.** Times, random IDs and announced changes differ between runs. Skew says which rule would allow a difference it can't judge. Two real apps needed 10 and 18.

**Make apps `read_only: true`** in the Compose file if you can. Skew then reuses their containers, and an order takes about 2 s instead of 20 to 45 s.

## How it works

```mermaid
flowchart LR
  S[Scenario and Compose file] --> G[Generate every legal order]
  G --> R[Run each on its own copy of the database]
  A[V1 alone and V2 alone, 3 runs each] --> C
  R --> C[Compare answers, apply rules, check invariants]
  C -->|differs from both| F[Repeat 3 times, then change one step or version at a time]
  F --> P[Report, JSON and replay file]
```

- **References:** each version runs alone three times. Where identical runs disagree, the result is inconclusive, not a finding.
- **Databases:** migrations run once into a template. Every run gets a fresh copy.
- **Isolation:** apps and PostgreSQL are on a Docker network without a route outside. Only small forwarders with a fixed target connect it to Skew.
- **Cleanup:** everything has the run's label and an entry in a journal, written before it is created. Skew removes only what has both, and never connects to a database it didn't
  create.

The [decision records](docs/adr) explain the choices.

## Results

The protocol and its thresholds were [fixed before](bench/protocol/protocol.md) the evaluation. The [decision record](docs/evidence/checkpoint-b/decision.md) has every number.

| Question | Result | Needed |
|---|---|---|
| Defects planted for the benchmark, found | 6 of 6 | 10 of 12, and 5 of 6 hidden ones (never made) |
| Historical GitLab defects, rebuilt as small apps, found | 3 of 3 | 2 of 3 |
| Correct rollouts reported as divergent | 0 of 18 | at most 1 of 24 |
| **Defects that only trying every order found** | **0 of 9** | 2 |
| **Defects that the existing tool and simple checks missed** | **1 of 9** | 3 |
| Time for 303 orders of a small app, median of 5 | 9.5 and 9.8 min (two apps) | 15 min |

**What this says:** seven well-chosen orders found every defect that exhaustive exploration found. By the rules set in advance, the result was STOP, and the research plan ended there.

**How far to trust it:** nine defects are few. One author, working with an AI assistant, wrote Skew, the planted defects, the controls and the setup for the other tool. The planned hidden
defects and 6 of the 24 controls were never made, so two thresholds stayed undecided.

Measured on 4 processors with 3.8 GB of memory, with 2 workers and read-only apps.

## Compared with other approaches

| Approach | What it does | Compared here |
|---|---|---|
| [migration-safety-checker](https://github.com/ram15x/migration-safety-checker) | Runs your own test commands for both versions in every state of the rollout | **Yes.** Found 8 of the 9 defects in about 30 s each, and passed all 6 corrected rollouts. Skew needed 2 to 22 min |
| Migration linters, such as [squawk](https://github.com/sbdchd/squawk) and [strong_migrations](https://github.com/ankane/strong_migrations) | Warn about unsafe schema changes without running the apps | No |
| [ExpandContractVerify](https://github.com/MrSatan/expand-contract-verify-replication) | Checks statically whether the previous release fits the new schema | No |
| Running the old version's tests on the new schema | A common check by hand | No |

**If you want to protect a deployment today, try migration-safety-checker first.** It is faster and caught nearly everything. Its test commands were written here with knowledge of the
defects, which helped it.

Skew works differently in two ways. It takes its expectations from the versions themselves, so you write requests and not expected values. And it places requests *between* the steps, which is
how it caught the one defect that the other tool missed: the example above.

## Real-world finding: ackify

[ackify](https://github.com/kolapsis/ackify) records who has read a document. Its maintainers made e-mail addresses case-insensitive in 1.3.12, after
[a user's report](https://github.com/kolapsis/ackify/issues/28). We ran that real update, 1.3.11 to 1.3.12, with the published images.

- **Found by Skew:** if 1.3.11 keeps running after the migration, it still stores `Sam.Hill@…` with capitals, and 1.3.12 then shows a list of signers that it never shows alone.
  The requests had been written after reading the migration, so this was a targeted test.
- **Found afterwards by hand:** 1.3.12 can't add such a signer again and answers with HTTP 500. Skew missed this, because its requests didn't include that case.
- **Not affected:** the documented update with `docker compose up -d`, which stops the old version before the migration. ackify doesn't describe rolling updates as supported.
- **Reported** on 2026-12-29 as [ackify issue #32](https://github.com/kOlapsis/ackify/issues/32). This is our report; the maintainers have not confirmed it.

[Evidence and details](docs/evidence/ackify/README.md). A second real app, keeper.sh, gave one false positive and one difference that its authors intend, but no defect.

## Limitations

- Only HTTP and PostgreSQL. Requests are sent one after another, so races between simultaneous requests are not found.
- A divergence is evidence, not proof of a bug. Intended differences are reported until a rule allows them.
- A delay that is the same in every run, such as a background job, can look like a divergence.
- IPv6 isolation and macOS are **not verified**. Native Linux is **partially verified**: the demonstration passes there, but the full Docker suite only ran in WSL2.
- **Only use Skew with code you trust.** Building an image runs its Dockerfile. Skew is not a sandbox for hostile code.
- Private details in the saved evidence were [redacted before publication](docs/evidence/REDACTION.md). No result was changed.

More in [docs/limitations.md](docs/limitations.md).

## Check the claims

```bash
scripts/verify.sh --no-docker                                       # formatting, lints, unit tests
scripts/verify.sh                                                   # with Docker tests, about an hour
python3 bench/analysis/score.py bench/results/2026-12-26-1cd3fc6    # recompute the results table, after `cargo build --release`
python3 bench/analysis/timing.py show docs/evidence/p7/reference-b1 # recompute the timing
bench/reproduce_ackify_upgrade.sh rolling                           # the ackify defect, without Skew
```

Raw results, including failed and inconclusive runs, are in [`bench/results`](bench/results) and [`docs/evidence`](docs/evidence).
[docs/progress.md](docs/progress.md) lists what was done and what wasn't.

## Licence

[MIT](LICENSE), © 2026 Niant Lohia. Built with [Claude Code](https://claude.com/claude-code). The apps used in the experiments keep their own licences. Their images are downloaded when an experiment runs and
aren't part of this repository.
