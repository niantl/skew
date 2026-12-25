# ADR 004: Call the docker command

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
Skew creates and removes containers, networks and volumes.

## Decision
Run the `docker` command behind one interface.

## Alternatives
- **Docker client library:** a large dependency that hides the lifecycle.

## Consequences
- Every action can be repeated by hand.
- Each call starts a process; whether that is fast enough is U10.
- Every call needs a timeout. P0 found `docker info` hanging for more than 20 seconds while `docker version`
  answered in 0.2 seconds, so readiness checks use `docker version`.
- The implementation can change without touching callers.
