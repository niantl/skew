# migration-safety-checker report: address

**Verdict: SAFE** (0 of 11 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:expand-and-sync | pass | pass | pass | pass |
| after:backfill | pass | pass | pass | pass |

| Phase applied over live rows | Result |
|---|---|
| expand-and-sync | pass |
| backfill | pass |

`-` means the check does not apply in that state (for example the old version is already retired).
