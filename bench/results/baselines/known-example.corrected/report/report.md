# migration-safety-checker report: rename-column-safe

**Verdict: SAFE** (0 of 8 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:expand | pass | pass | pass | pass |
| after:contract | - | pass | - | - |

| Phase applied over live rows | Result |
|---|---|
| expand | pass |
| contract | pass |

`-` means the check does not apply in that state (for example the old version is already retired).
