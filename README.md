# Skew

Skew is meant to find behaviour changes caused by rolling deployments: the period when an old and a new
version of an app share one PostgreSQL database during a migration.

**Status: environment setup (P0). There is no usable tool yet.** No product code exists, and nothing below
marked "planned" has been built.

## Planned

- Run two versions of an HTTP app against a throwaway PostgreSQL database, in many orders of deployment steps.
- Compare the responses with runs of each version alone, and report divergences.
- Replay and shorten a failing order.

Skew won't connect to a database it didn't create, explore concurrent requests, or prove that a divergence is a
bug.

## Safety

**Only use Skew with code you trust.** Building an image runs its Dockerfile. Skew can't make an untrusted
scenario safe.

## What works today

```bash
scripts/check-env.sh   # checks this computer; changes nothing
scripts/verify.sh      # checks the repository; Rust checks are skipped until P1
```

Needs WSL2 Ubuntu, Docker Desktop with Compose, Rust through `rustup`, and a C linker (`build-essential`). Native Linux is
planned but not tested.

## Documents

- [Implementation plan](docs/SKEW_IMPLEMENTATION_PLAN.md) and the [corrections](docs/plan-corrections.md) that override it
- [Progress](docs/progress.md), [limitations](docs/limitations.md), [decisions](docs/adr/)
