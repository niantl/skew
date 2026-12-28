# migration-safety-checker report: rename-column-unsafe

**Verdict: UNSAFE** (3 of 6 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:rename | FAIL | pass | FAIL | FAIL |

| Phase applied over live rows | Result |
|---|---|
| rename | pass |

### Failure triage

| Cause | Failed checks | Meaning |
|---|---|---|
| schema | 3 | an app command failed with a database error (a missing column, a violated constraint): caused by the schema |

The cause comes from pattern matching on exit codes and error text, so treat it as a hint.

First failing state: `after:rename`. Later states build on it, so a failure there can repeat in every state after it.

`-` means the check does not apply in that state (for example the old version is already retired).

## Failures

### old@after:rename (schema)

old test exited with code 1

```
[old test]
Traceback (most recent call last):
  File "/msc/examples/rename-column/v1.py", line 10, in <module>
    conn.execute(
    ~~~~~~~~~~~~^
        "INSERT INTO users (first_name, last_name, email) VALUES (%s, %s, %s)",
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
        ("Ada", "Lovelace", f"v1-{uuid.uuid4().hex}@example.com"),
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
    )
    ^
  File "/usr/local/lib/python3.13/site-packages/psycopg/connection.py", line 316, in execute
    raise ex.with_traceback(None)
psycopg.errors.UndefinedColumn: column "first_name" of relation "users" does not exist
LINE 1: INSERT INTO users (first_name, last_name, email) VALUES ($1,...
                           ^
```

### forward@after:rename (schema)

old write exited with code 1

```
[old write]
Traceback (most recent call last):
  File "/msc/examples/rename-column/v1.py", line 10, in <module>
    conn.execute(
    ~~~~~~~~~~~~^
        "INSERT INTO users (first_name, last_name, email) VALUES (%s, %s, %s)",
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
        ("Ada", "Lovelace", f"v1-{uuid.uuid4().hex}@example.com"),
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
    )
    ^
  File "/usr/local/lib/python3.13/site-packages/psycopg/connection.py", line 316, in execute
    raise ex.with_traceback(None)
psycopg.errors.UndefinedColumn: column "first_name" of relation "users" does not exist
LINE 1: INSERT INTO users (first_name, last_name, email) VALUES ($1,...
                           ^
```

### rollback@after:rename (schema)

old read after new write exited with code 1

```
[old read after new write]
Traceback (most recent call last):
  File "/msc/examples/rename-column/v1.py", line 10, in <module>
    conn.execute(
    ~~~~~~~~~~~~^
        "INSERT INTO users (first_name, last_name, email) VALUES (%s, %s, %s)",
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
        ("Ada", "Lovelace", f"v1-{uuid.uuid4().hex}@example.com"),
        ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
    )
    ^
  File "/usr/local/lib/python3.13/site-packages/psycopg/connection.py", line 316, in execute
    raise ex.with_traceback(None)
psycopg.errors.UndefinedColumn: column "first_name" of relation "users" does not exist
LINE 1: INSERT INTO users (first_name, last_name, email) VALUES ($1,...
                           ^
```
