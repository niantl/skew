# migration-safety-checker report: price-units

**Verdict: SAFE** (0 of 11 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:expand-fixed | pass | pass | pass | pass |
| after:backfill-fixed | pass | pass | pass | pass |

| Phase applied over live rows | Result |
|---|---|
| expand-fixed | pass |
| backfill-fixed | pass |

`-` means the check does not apply in that state (for example the old version is already retired).
