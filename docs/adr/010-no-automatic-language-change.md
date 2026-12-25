# ADR 010: No automatic change of core language

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
If early phases run late, rewriting in another language can look like the answer.

## Decision
Delays trigger a root-cause analysis. Changing the language needs an architectural review.

## Alternatives
- **Switch automatically at a deadline:** acts before the cause is known; it may be Docker, PostgreSQL or scenario
  design, which a rewrite wouldn't fix.

## Consequences
- P1 passing 35 hours, or Checkpoint A failing, starts the analysis in section 23.1.
- Active engineering time must be recorded honestly, apart from unattended machine time.
