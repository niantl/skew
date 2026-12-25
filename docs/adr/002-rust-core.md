# ADR 002: Rust core

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
The tool manages resources that must be removed in the right order, and must never confuse a failed run with a clean
one.

## Decision
Write the core in Rust, edition 2024, on stable. No `unsafe`.

## Alternatives
- **Python:** quicker at first, but gives weaker compile-time checks on run states and no single binary.

## Consequences
- Types can make some misuse, such as using a removed session, fail to compile.
- One binary to ship, and it meets the owner's learning goals.
- Early work is slower (R9). **Speed isn't the reason:** app restarts are expected to dominate.
