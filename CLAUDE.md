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

These need the Rust package, which P1-T1 creates. Until then only `scripts/check-env.sh` and
`scripts/verify.sh` run.

## Corrections to the plan
docs/plan-corrections.md overrides the plan where they differ. In short:
- Never fall back to a less isolated network. Check that isolation is in effect, or stop (ADR 007).
- Only fixed-target forwarders join two networks. Apps and PostgreSQL never do.
- Judge PostgreSQL access by effective privileges, including grants to PUBLIC.
- No GO or PROVISIONAL GO while threshold 1 fails.
