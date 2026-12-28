# Skew

**Skew tests rolling deployments.** During a rolling update, the old and the new version of an app use the same database for a while, and a migration runs in between.
Each version can pass its own tests and the mix can still give users wrong data.

Skew runs both versions of an HTTP app against a throwaway PostgreSQL database, tries the possible orders of deployment steps and requests, and compares every answer
with what each version gives alone. When an answer matches neither, it repeats the run and shows which step or version the difference depends on.

> **Project status.** A finished research prototype. The software works, but the research question behind it got a negative answer: on our benchmark, trying *every* order found
> nothing that a few well-chosen orders missed. See [Results](#results). Skew was built with Claude Code.

## An example

A rollout moves order notes from the column `note` to `comment`: start the new version, copy the old notes, stop the old version. A customer changes their note
after the new version starts and before the copy runs:

```text
BEHAVIORAL_DIVERGENCE
  read-order@v2 $.note value refs_agree
  expected: "call before"
  actual:   "leave at door"
  schedule: Schedule(Complete): !expand !start_v2 change-note@v2 !backfill !stop_v1 read-order@v2 change-item@v2
  evidence: the same failure in 3 of 3 reruns, and in 1 of 1 schedules
```

The copy overwrote the customer's change. `!step` is a deployment step, and `request@version` says which version answered. The corrected rollout copies only where `comment` is empty,
and Skew finds nothing.

## Quick start

You need Docker with the Compose plugin (developed with Docker 29.9 and Compose 5.7; older versions are untested), [rustup](https://rustup.rs) and a C linker (`build-essential` on Ubuntu). Developed on Ubuntu in WSL2 with Docker Desktop.
**Native Linux and macOS have not been tested.**

```bash
git clone https://github.com/niantl/skew.git && cd skew
cargo build --release
scripts/demo.sh
```

The demonstration runs the faulty and the corrected rollout above. It takes about 4 minutes, and longer the first time, when Docker downloads images. To have `skew` on your path, run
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

The protocol and its thresholds were [fixed before](bench/protocol/protocol.md) the evaluation. The
[decision record](docs/evidence/checkpoint-b/decision.md) has every number, and says **STOP** for the research plan.

| Question | Result |
|---|---|
| Defects planted for the benchmark | 6 of 6 found |
| Historical GitLab defects, rebuilt as small apps | 3 of 3 found |
| Correct rollouts | 0 of 18 reported as divergent |
| **Defects that only trying every order found** | **0 of 9.** Seven fixed orders found all of them. At least 2 were needed |
| **Defects that [migration-safety-checker](https://github.com/ram15x/migration-safety-checker) missed** | **1 of 9.** At least 3 were needed |
| 303 orders of a small app | 9.5 and 9.8 min for two apps (median of 5), on 4 processors and 3.8 GB |

**So consider migration-safety-checker first.** It found 8 of the 9 defects in about 30 s each, and passed all 6 corrected rollouts it was given. It needs expected values that you write; Skew derives
them from the versions themselves. One difference is `late-backfill`, the example above: Skew also places requests *between* the steps.

Two real apps were tried:

- **ackify 1.3.11 to 1.3.12:** Skew showed that addresses are stored in the wrong form if the old version keeps running after the migration. Work by hand then showed that the new
  version answers such a signer with an error. The documented update avoids it. [Details](docs/evidence/ackify/README.md).
- **keeper.sh 2.34.13 to 2.34.14:** one false positive from a background job, and one difference that the project intends. No defect.

**How far to trust this:** one author, working with an AI assistant, wrote Skew, the planted defects, the controls and the setup for the other tool. A planned set of hidden defects was never made. Nine
defects are few.

## Limitations

- Only HTTP and PostgreSQL. Requests are sent one after another, so races between simultaneous requests are not found.
- A divergence is evidence, not proof of a bug. Intended differences are reported until a rule allows them.
- A delay that is the same in every run, such as a background job, can look like a divergence.
- IPv6 isolation, native Linux and the GitHub Actions workflow are **not verified**.
- **Only use Skew with code you trust.** Building an image runs its Dockerfile. Skew is not a sandbox for hostile code.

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

Not chosen yet. Until there is a `LICENSE` file, no permission to reuse the code is given.
