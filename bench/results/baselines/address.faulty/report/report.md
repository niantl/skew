# migration-safety-checker report: address

**Verdict: UNSAFE** (1 of 11 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:expand | pass | pass | pass | pass |
| after:backfill | pass | pass | FAIL | pass |

| Phase applied over live rows | Result |
|---|---|
| expand | pass |
| backfill | pass |

### Failure triage

| Cause | Failed checks | Meaning |
|---|---|---|
| app-test | 1 | an app command failed with no database or harness error in its output (an assertion, say): may be caused by the schema or by the test itself |

The cause comes from pattern matching on exit codes and error text, so treat it as a hint.

First failing state: `after:backfill`. Later states build on it, so a failure there can repeat in every state after it.

`-` means the check does not apply in that state (for example the old version is already retired).

## Failures

### forward@after:backfill (app-test)

new read after old write exited with code 1

```
[old write]
127.0.0.1 - - [26/Dec/2026 04:11:10] "GET /health HTTP/1.1" 200 -
127.0.0.1 - - [26/Dec/2026 04:11:10] "PUT /customers/1/address HTTP/1.1" 200 -
127.0.0.1 - - [26/Dec/2026 04:11:10] "POST /customers HTTP/1.1" 201 -

[new read after old write]
127.0.0.1 - - [26/Dec/2026 04:11:11] "GET /health HTTP/1.1" 200 -
127.0.0.1 - - [26/Dec/2026 04:11:11] "GET /customers/1 HTTP/1.1" 200 -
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
AssertionError: GET /customers/1: address is '1 Old Street', not '3 New Road'
```
