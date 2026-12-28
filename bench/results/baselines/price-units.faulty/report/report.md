# migration-safety-checker report: price-units

**Verdict: UNSAFE** (4 of 11 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:expand | pass | pass | pass | FAIL |
| after:backfill | FAIL | pass | FAIL | FAIL |

| Phase applied over live rows | Result |
|---|---|
| expand | pass |
| backfill | pass |

### Failure triage

| Cause | Failed checks | Meaning |
|---|---|---|
| app-test | 4 | an app command failed with no database or harness error in its output (an assertion, say): may be caused by the schema or by the test itself |

The cause comes from pattern matching on exit codes and error text, so treat it as a hint.

First failing state: `after:expand`. Later states build on it, so a failure there can repeat in every state after it.

`-` means the check does not apply in that state (for example the old version is already retired).

## Failures

### rollback@after:expand (app-test)

old read after new write exited with code 1

```
[old read after new write]
Traceback (most recent call last):
  File "/bench/drive.py", line 133, in <module>
    main()
    ~~~~^^
  File "/bench/drive.py", line 127, in main
    expect(f"GET {path}", call("GET", path), wanted)
    ~~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "/bench/drive.py", line 103, in expect
    assert fine, f"{what}: {field} is {got!r}, not {value!r}"
           ^^^^
AssertionError: GET /orders/1: price is 1500, not 15
```

### old@after:backfill (app-test)

old test exited with code 1

```
[old test]
Traceback (most recent call last):
  File "/bench/drive.py", line 133, in <module>
    main()
    ~~~~^^
  File "/bench/drive.py", line 127, in main
    expect(f"GET {path}", call("GET", path), wanted)
    ~~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "/bench/drive.py", line 103, in expect
    assert fine, f"{what}: {field} is {got!r}, not {value!r}"
           ^^^^
AssertionError: GET /orders/2: price is 700, not 7
```

### forward@after:backfill (app-test)

new read after old write exited with code 1

```
[new read after old write]
Traceback (most recent call last):
  File "/bench/drive.py", line 133, in <module>
    main()
    ~~~~^^
  File "/bench/drive.py", line 127, in main
    expect(f"GET {path}", call("GET", path), wanted)
    ~~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "/bench/drive.py", line 103, in expect
    assert fine, f"{what}: {field} is {got!r}, not {value!r}"
           ^^^^
AssertionError: GET /orders/1: price is 0, not 15
```

### rollback@after:backfill (app-test)

old read after new write exited with code 1

```
[old read after new write]
Traceback (most recent call last):
  File "/bench/drive.py", line 133, in <module>
    main()
    ~~~~^^
  File "/bench/drive.py", line 127, in main
    expect(f"GET {path}", call("GET", path), wanted)
    ~~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "/bench/drive.py", line 103, in expect
    assert fine, f"{what}: {field} is {got!r}, not {value!r}"
           ^^^^
AssertionError: GET /orders/1: price is 1500, not 15
```
