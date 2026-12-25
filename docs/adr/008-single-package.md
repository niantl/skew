# ADR 008: One Rust package, not a workspace

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
One developer builds one binary.

## Decision
Use a single package with modules.

## Alternatives
- **Workspace with several crates:** stronger boundaries, at the cost of more manifests and public interfaces.

## Consequences
- Less setup and easier refactoring.
- Module boundaries are kept by review, not by the compiler.
- P1-T1 creates the package. None exists in P0.
