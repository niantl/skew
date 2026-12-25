# Expected behaviour: partial-dual-write

**Provenance:** `synthetic_planted`, written by Claude Code for P8-T2, 2026-12-25, from the plan's list. **Mechanism:** incomplete dual write.

**API.** A customer has a name and an e-mail address. A user always sees the address they saved last, and the last name.
**Migration.** The address moves from `email` to `contact`. `expand` adds `contact` and a trigger that copies what V1 writes. `backfill`
fills the rows that are still empty. V2 reads `contact`, and `email` if that is empty.

**Faulty.** V2 changes `contact` but not `email`. Shortest wrong order: V2 serves `change-email`, then V1 serves a read, and it shows
`ada.old@example.test`. The same happens after an abort, when only V1 is left. Not wrong if V1 served the change, or if V2 serves every later read.
A `rename` served by V1 after V2's change also shows the old address in its answer.

**Corrected twin.** V2 writes both columns. No order goes wrong.

**Rules:** none. **General invariants**, from the API description: `name-present`, `email-valid`, `one-customer`. Their author knew the defect, so they are no blind baseline.
