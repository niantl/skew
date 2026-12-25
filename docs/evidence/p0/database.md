# P0-T4: PostgreSQL lifecycle

- **Claim:** the template, ownership, comment and permission facts the design relies on hold.
- **Status:** PASS on PostgreSQL 16.4. **For version 18, the one Skew uses, see `database-pg18.md`.**
- **Command:** `docs/evidence/p0/database-experiment.sh <journal> docs/evidence/p0/database-timings.csv`
- **Environment:** `postgres:16.4-bookworm` (digest in the raw output), limited to 2 CPUs and 512 MiB, no network,
  data on an anonymous Docker volume. Commit: uncommitted.
- **Started:** 2026-12-25T04:58:26Z, 54 s
- **Raw output:** `database-raw.txt`, `database-timings.csv`, `database-journal.txt`. Every check passed, 0 failed.

## Confirmed facts

| Fact | Result |
|---|---|
| Cloning from a template works; writes to a clone leave the template alone | PASS |
| The clone keeps **table** ownership | PASS |
| The **database** owner isn't kept: without `OWNER`, it is whoever runs the clone | PASS |
| Cloning fails while a session is connected to the template | PASS, **after about 5 s** |
| The database comment isn't copied to the clone | PASS |
| By default any role can connect to any database, through `PUBLIC` | PASS |
| `REVOKE CONNECT ... FROM app` alone changes nothing | PASS |
| `REVOKE CONNECT ... FROM PUBLIC` really blocks the connection | PASS |
| A clone doesn't inherit that `REVOKE` | PASS |
| The app role has no superuser, role, database, replication or row-security attribute, and no memberships | PASS |
| The app role can't use `COPY PROGRAM`, server files or C functions | PASS; the superuser control can use `COPY PROGRAM` |
| A database without the run's token isn't dropped; one with it is | PASS |

## What P1-T7 must do

1. Set `OWNER` on every clone, then revoke `CONNECT` from `PUBLIC` and write the token comment on **each** clone.
2. Also revoke `CONNECT` from `PUBLIC` on `postgres`. The app role can open it by default.
3. Allow more than 5 seconds for a clone. PostgreSQL waits that long for other sessions to leave (5,147 ms measured)
   before it refuses, so a shorter timeout would hide the real reason.

## Timings: 20 clone and drop cycles, 10,000 rows, 8.4 MB template

| Step | n | Minimum | Median | Maximum | Plan's cloud figure |
|---|---|---|---|---|---|
| Clone | 20 | 333.9 ms | 386.5 ms | 736.9 ms | about 25 ms |
| Drop | 20 | 441.9 ms | 511.2 ms | 1,052.3 ms | about 10 ms |

**Method:** one `psql` session with `\timing`, so the figures leave out connecting and starting `docker exec`. `fsync` was
on, with the default copy strategy. Load averages were 1.52, 3.04 and 2.64 on 4 CPUs, and other projects' containers
were running, so the figures include that noise. An earlier run, `database-raw-run1.txt`, gave medians of 396.7 and
535.5 ms.

**What it means:** this computer is about 15 times slower at cloning than the plan's cloud machine, and about 50 times
slower at dropping. At these medians, 303 schedules in sequence would spend about 4.5 minutes on cloning and dropping,
out of a 15-minute target. The cause wasn't investigated.

## Corrections to the script

Run 1 reported four failures. All were errors in the script:

- Two checks expected `true` where `psql` prints `t`.
- Two came from one mistake: the session on the template lasted 4 s, less than PostgreSQL's 5 s wait, so the clone
  succeeded. It now lasts 12 s.

One check had also passed for the wrong reason: the language it tried wasn't installed. It now tests a C function,
which is refused by permission. The throwaway token is replaced by `<token>` in raw output.

## Concepts

- **Template database:** `CREATE DATABASE ... TEMPLATE` copies the stored data instead of replaying SQL, so each run starts from the
  same clean state.
- **Effective privilege:** what a role can really do, from its own grants, its memberships and `PUBLIC` together.
- **Ownership check:** labels, a name prefix and a secret token must all match before anything is deleted.
