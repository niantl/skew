# Skew

Skew finds behaviour changes caused by rolling deployments: the period when an old and a new version of an app share one
PostgreSQL database during a migration.

It runs both versions of an HTTP app against a throwaway database, in every legal order of deployment steps and requests. It
compares the answers with runs of each version alone, repeats every divergence, and then changes one thing at a time to
show what the divergence needs.

**Status: development version.** So far it has only been tried on small apps written for its own tests. It runs one schedule at a
time, which is slow. A divergence is evidence, not proof of a bug.

Skew won't connect to a database it didn't create, and doesn't explore concurrent requests.

## Safety

**Only use Skew with code you trust.** Building an image runs its Dockerfile. Skew can't make an untrusted
scenario safe.

## Use

```bash
cargo build
target/debug/skew validate fixtures/dev/address/faulty.yaml   # checks a scenario, without Docker
target/debug/skew plan fixtures/dev/address/faulty.yaml       # counts the schedules, without Docker
target/debug/skew check fixtures/dev/address/faulty.yaml      # runs every schedule; takes long
target/debug/skew check fixtures/dev/address/faulty.yaml --order systematic --max-schedules 5
target/debug/skew check fixtures/dev/address/faulty.yaml \
  --schedule '!expand !start_v2 !backfill update-address@v1 read-address@v2 !stop_v1' --no-attribution
target/debug/skew replay .skew/runs/<run>/finding-1.json      # runs a saved finding again
target/debug/skew up fixtures/apps/stable/scenario.yaml       # starts one version; Ctrl+C removes it
target/debug/skew clean                                       # lists what a killed run left; --apply removes it
scripts/verify.sh                                             # all checks; --no-docker skips the slow ones
```

`check` prints a report and saves it as `report.json` in the run's folder. Exit codes: 0 nothing found, 1 divergence or broken
invariant, 2 inconclusive or undeclared version difference, 3 invalid scenario, 4 Skew or Docker failed. A limited run that finds
nothing exits with 0 and prints its coverage; `--require-complete` turns that into 2.

Skew keeps a journal of each run in `.skew/runs/` in the current folder, so run them from the same one.

Needs WSL2 Ubuntu, Docker Desktop with Compose, Rust through `rustup`, and a C linker (`build-essential`). Native Linux is
planned but not tested.

## Documents

- [Implementation plan](docs/SKEW_IMPLEMENTATION_PLAN.md) and the [corrections](docs/plan-corrections.md) that override it
- [Progress](docs/progress.md), [limitations](docs/limitations.md), [decisions](docs/adr/)
