# Expected behaviour: address

**Provenance:** written by Claude Code for P1-T2, 2026-12-25, from the running example in section 3 of the plan. Development
fixture, not independent evidence.

V1 stores the address as text. V2 writes text and JSONB, and reads JSONB. If a row has no JSONB value yet, V2 reads the text.
Both versions return `{"id", "name", "address"}`.

## What a user should see, in every order of steps

| Step | Expected | Why |
|---|---|---|
| `create-customer` | 201, "11 Setup Street" | A new customer |
| `update-address` | 200, "22 Updated Road" | The response shows the value just saved |
| `read-address`, `final-read` | "22 Updated Road" once `update-address` is done | A user must see their last saved address |

Each version alone gives exactly this, so the two pure references agree.

## `faulty.yaml`

V1 updates only the text. If `backfill` runs **before** `update-address`, and V1 serves that update, the JSONB column keeps
"11 Setup Street". Any later read through V2 returns the old address with status 200.

It is **not** wrong when V2 serves the update, when the update comes before `backfill`, or when V1 serves every later read.
After an abort only V1 serves, so the final read is correct.

## `corrected.yaml`

The only difference is `expand`, which also adds a trigger that copies every text change into the JSONB column. No order of
steps gives an old address.
