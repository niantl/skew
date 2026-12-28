# Corrections to the implementation plan

A to E come from the independent audit, F to H from P0 results. All recorded on 2026-12-25. **These override
`SKEW_IMPLEMENTATION_PLAN.md` where they differ.** `SKEW_IMPLEMENTATION_PLAN.original.md`
is the unedited original. `SKEW_IMPLEMENTATION_PLAN.md` only has added notes, marked **Amended**, that point here.

## A. Network isolation is never downgraded automatically

Replaces the P0-T3 fallback ("use a normal network, print `EGRESS NOT BLOCKED`") and the response to risk R7.
If isolation can't be set up or its check fails, Skew stops with a harness error. Running without
isolation needs a new ADR approved by the owner. See ADR 007.

## B. PostgreSQL access is judged by effective privileges

Adds to sections 20.5, P0-T4 and P1-T7. PostgreSQL grants `CONNECT` on every new database to `PUBLIC`, so
`REVOKE CONNECT ... FROM app` alone changes nothing. Skew must:

- run `REVOKE CONNECT ON DATABASE ... FROM PUBLIC` on every database it creates, **including each clone**,
  because a clone doesn't inherit the template's database privileges;
- check the result with `has_database_privilege` and a real connection attempt, not by reading grants.

Evidence: `evidence/p0/database.md`.

## C. Section 23.3, threshold 1

Replaces the first line of the decision rule. The other lines apply only after threshold 1 passes.

```text
if 1 fails and can't be repaired:   STOP
if 1 fails and can be repaired:     BLOCK the evaluation, then
                                      1. repair the defect
                                      2. mark affected evidence invalid (docs/defects.md)
                                      3. rerun the affected experiments
                                      4. evaluate threshold 1 again
while 1 fails:                      GO and PROVISIONAL GO are not available
```

## D. Mandatory dependencies and recommended resources are different

Replaces "anything required" in P0-T1. `scripts/check-env.sh` reports:

- **FAIL (exit 1), mandatory:** WSL2, Linux filesystem, Git, Docker CLI, Compose and daemon, Rustup, rustc,
  Cargo, rustfmt, Clippy, a C linker (`cc`, which the plan omits and rustc needs), Python 3, Claude Code.
- **WARN (exit 0), recommended:** 8 GB of memory, 2 GB available, 4 CPUs, 20 GB of free disk, Docker
  context, Desktop integration, Node.js.

## E. Active time and machine time are recorded separately

Adds to sections 24 and 30. `progress.md` has one column for active engineering time and one for unattended
machine time. A value nobody measured is written `not measured`, never estimated afterwards.

## F. Network layout (ADR 007)

Replaces ADR 007's row in section 9, check 6 of P0-T3 and the network parts of sections 10 and 20, P1-T5, P1-T6 and P7-T2:

- The network uses isolated gateway mode, not `--internal` alone.
- PostgreSQL joins only the isolated network, behind its own forwarder. The plan had it on both networks.
- Forwarders have one fixed destination each, named under `.internal`.
- P1-T6 also needs tests that a run stops when isolation isn't in effect: a misspelled or ignored option, IPv6 switched on, and
  a bridge that can't be inspected. `evidence/p0/fail-closed-experiment.sh` shows the check.

## G. PostgreSQL 18 and measured timings

Replaces the cloud figures in section 23.6 for planning. The version stays 18, pinned by digest:
`postgres@sha256:d010eedf02d9fddccef1645e12d6ea4154b2b412606e130bc2149740613fcbc0` (18.7).

- Volumes must be mounted at `/var/lib/postgresql`. Data is in `18/docker` below it. Version 16 used
  `/var/lib/postgresql/data`.
- Medians on the owner's computer, two runs: clone 410 and 641 ms, drop 571 and 786 ms.
- 303 schedules in sequence would spend about 5 to 7 of the 15 minutes on cloning and dropping. This makes risk R3 and
  assumption U3 more serious. Parallel workers are limited by 3.7 GiB of memory in WSL2.
- A clone needs a timeout well above 5 s, because PostgreSQL waits that long before refusing a template in use.

## H. Toolchain

- Rust is pinned to 1.101.0, the stable release when P0 installed it. The plan had seen 1.100.1.
- A C linker (`build-essential`) is a mandatory prerequisite that the plan omits.
- `check-env.sh` retries once after a 5 s timeout and says so, because a first start from a cold disk cache was slower.

## I. Compose reads the file, `docker run` starts the containers

Uses the fallback the plan gives for P1. On the owner's computer, three tries each: `docker compose up` for one container took
4.4 to 19.2 s and `rm` 6.4 to 11.5 s; `docker run` took 4.3 to 6.6 s and `docker rm` 2.7 to 3.0 s.

- `compose::generate` is replaced by `Service::run_args`, which gives the same guarantees and has the same tests.
- `Session::start` takes the resolved services, so that a forbidden setting is an invalid scenario (exit code 3) and not a
  harness failure (4).
- `Resource` also has `Image`, because built images must be cleaned up too.
- `skew validate` and `skew up` are new commands. The plan's tests need a real process that loads a scenario, and one that
  holds a session.

## J. Reused containers, failed migrations, sampling

- [ADR 012](adr/012-reuse-read-only-containers.md): a `read_only` service without `tmpfs` or volumes gets a new process per schedule, not a new container.
- [ADR 013](adr/013-failed-migration-can-be-a-divergence.md): a migration that fails only after traffic, every time, is a divergence.
- P9-T3 names 110 repositories as the population. `bench/protocol/selection.md`, frozen later in `protocol-v1`, defines another one: a GitHub search
  sorted by a hash. The frozen text applies.
- Failures are confirmed after the exploration and not right after each schedule, because several workers run schedules at once. The number of
  reruns is the same. After a time limit, what was found is still confirmed. After Ctrl+C it isn't, so it is reported as inconclusive.
- `skew plan --orders` is new. It prints the orders and fixed scenarios of the protocol, so that saved results can be scored for them.
- Request headers in a scenario are new. Without them a captured cookie couldn't be sent (P7-T4).
