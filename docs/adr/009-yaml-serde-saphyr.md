# ADR 009: YAML scenarios through serde-saphyr

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
People write scenarios by hand, so the format needs comments and multi-line text.

## Decision
Use YAML, parsed with `serde-saphyr` in one file only.

## Alternatives
- **`serde_yaml`:** marked deprecated.
- **`serde_yml`:** has a security advisory, RUSTSEC-2025-0068.

## Consequences
- The parser can be replaced in one place.
- P1 must confirm the current version and advisories before adding it. P0 didn't check them again.
