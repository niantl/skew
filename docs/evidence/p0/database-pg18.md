# P0-T4: PostgreSQL 18

- **Claim:** every lifecycle fact in `database.md` also holds on PostgreSQL 18, the version Skew will use.
- **Status:** PASS. All 28 checks passed in both runs.
- **Command:** `docs/evidence/p0/database-experiment.sh <journal> <csv> postgres@sha256:d010eedf02d9fddccef1645e12d6ea4154b2b412606e130bc2149740613fcbc0`
- **Environment:** PostgreSQL 18.7, official image, 2 CPUs, 512 MiB, no network, anonymous volume. Commit: uncommitted.
- **Started:** 2026-12-25T05:47:37Z, and a second run that finished at 05:58:53Z
- **Raw output:** `database-pg18-*` and `database-pg18-run2-*`

The facts and what P1-T7 must do are the same as in `database.md`. Refusing to clone a template in use took 5,269 and 5,220 ms.

## Differences in the version 18 image

| | 16.4 | 18.7 |
|---|---|---|
| Volume | `/var/lib/postgresql/data` | `/var/lib/postgresql` |
| Data directory | the same | `/var/lib/postgresql/18/docker` |
| Data checksums | off | on |
| Test template with 10,000 rows | 8,396 to 8,404 kB | 8,646 to 8,662 kB |

## Timings: 20 clone and drop cycles per run, 10,000 rows

| Run, in time order | Clone min / median / max (ms) | Drop min / median / max (ms) |
|---|---|---|
| 16, original (04:58) | 333.9 / 386.5 / 736.9 | 441.9 / 511.2 / 1,052.3 |
| 18, run 1 (05:47) | 333.4 / 410.4 / 1,065.1 | 474.0 / 571.3 / 1,390.5 |
| 16, rerun 1 (05:49), **failed** | only 18 of 20 cycles; not used | load average 5.39 |
| 16, rerun 2 (05:56) | 340.4 / 373.3 / 760.7 | 428.4 / 503.5 / 1,495.4 |
| 18, run 2 (05:57) | 347.2 / 640.6 / 1,561.6 | 432.9 / 786.0 / 2,139.6 |

- Version 18 had higher medians in both runs, but its two runs differ from each other more than run 1 differs from version 16.
  **The size of the difference isn't established,** and neither is the cause. Checksums being on is one possible reason.
- The best cases are nearly the same for both versions.
- For planning, use 1.0 to 1.4 s for one clone and drop. For 303 schedules in sequence that is about 5 to 7 minutes.
- Other projects' containers were running throughout.

**Discarded:** an earlier attempt ran version 16 by mistake into files named `pg18`, because the script hadn't been updated yet.
It timed out before its first check. Those files were deleted so they couldn't be mistaken for version 18 results.
