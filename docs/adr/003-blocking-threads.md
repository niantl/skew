# ADR 003: Blocking code with threads

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
A run is a sequence: start, request, record, compare. Parallelism is only needed between isolated workers.

## Decision
Use blocking calls, and threads where workers are needed. No async runtime in our code.

## Alternatives
- **Async runtime:** adds concepts and dependencies that sequential work doesn't need.

## Consequences
- Code reads in the order it runs.
- Every blocking call needs its own timeout.
- Clients must be blocking: `ureq` and `postgres`.
