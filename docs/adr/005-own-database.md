# ADR 005: Skew creates its own database

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
Skew runs migrations and deletes databases. Pointed at a real database, it could destroy data.

## Decision
Skew only uses a PostgreSQL container that it created. No option, variable or file can supply a database address.

## Alternatives
- **A connection option:** convenient, but makes a production accident possible.

## Consequences
- The dangerous mistake can't be expressed.
- Users can't test against an existing database; data comes from operations (ADR 006).
- Before a drop, Skew checks the container's labels, the name prefix and the token in the database comment. The
  comment is a weak marker alone: a clone doesn't get it, and the database's owner can change it.
