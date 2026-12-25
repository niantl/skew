# ADR 001: Black-box replay controller

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
Skew must run many orders of deployment steps and compare what an HTTP client sees. Each order needs a known, clean
starting state.

## Decision
Treat the app as a black box. Run each order from the start, with fresh containers and a fresh database, and observe
only HTTP responses and the database Skew owns.

## Alternatives
- **Explorer that restores checkpoints:** Docker checkpoints are experimental, and a restored process risks
  contaminated state.
- **SQL proxy:** repeats PgLoom, and gives control over statements that sequential operations don't need.

## Consequences
- Works with any language or framework that speaks HTTP.
- Every order pays for app restarts, so run time is the main cost (U2, U3).
- Concurrency inside or between requests isn't explored.
