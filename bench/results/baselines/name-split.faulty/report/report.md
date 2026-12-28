# migration-safety-checker report: name-split

**Verdict: UNSAFE** (3 of 11 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:expand | pass | pass | pass | pass |
| after:backfill | pass | FAIL | FAIL | FAIL |

| Phase applied over live rows | Result |
|---|---|
| expand | pass |
| backfill | pass |

### Failure triage

| Cause | Failed checks | Meaning |
|---|---|---|
| app-test | 3 | an app command failed with no database or harness error in its output (an assertion, say): may be caused by the schema or by the test itself |

The cause comes from pattern matching on exit codes and error text, so treat it as a hint.

First failing state: `after:backfill`. Later states build on it, so a failure there can repeat in every state after it.

`-` means the check does not apply in that state (for example the old version is already retired).

## Failures

### new@after:backfill (app-test)

new test exited with code 1

```
[new test]
Traceback (most recent call last):
  File "/bench/drive.py", line 133, in <module>
    main()
    ~~~~^^
  File "/bench/drive.py", line 124, in main
    expect(f"{method} {path}", call(method, path, body), wanted)
    ~~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "/bench/drive.py", line 103, in expect
    assert fine, f"{what}: {field} is {got!r}, not {value!r}"
           ^^^^
AssertionError: PUT /customers/1/city: name is 'Ada Maria', not 'Ada Maria Lovelace'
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
AssertionError: GET /customers/1: name is 'Ada Maria', not 'Ada Maria Lovelace'
```

### rollback@after:backfill (app-test)

new write exited with code 1

```
[new write]
Traceback (most recent call last):
  File "/bench/drive.py", line 133, in <module>
    main()
    ~~~~^^
  File "/bench/drive.py", line 124, in main
    expect(f"{method} {path}", call(method, path, body), wanted)
    ~~~~~~^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
  File "/bench/drive.py", line 103, in expect
    assert fine, f"{what}: {field} is {got!r}, not {value!r}"
           ^^^^
AssertionError: PUT /customers/1/city: name is 'Ada Maria', not 'Ada Maria Lovelace'
```
