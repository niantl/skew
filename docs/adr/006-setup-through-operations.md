# ADR 006: Setup data comes from operations

**Status:** Accepted with the implementation plan (section 9), recorded 2026-12-25.

## Context
Reference runs must be independent of the migration being tested.

## Decision
Create setup data by sending the scenario's operations to the app.

## Alternatives
- **Migrated or dumped data:** the tested migration could corrupt its own reference.

## Consequences
- Each reference reflects how its version really writes data.
- Data volume is limited by how fast operations run.
- The V2 reference still shares the schema definition with the migration, which remains a limit (section 13.2).
