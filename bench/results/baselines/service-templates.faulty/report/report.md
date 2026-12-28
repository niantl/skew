# migration-safety-checker report: service-templates

**Verdict: UNSAFE** (2 of 8 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:rename | pass | FAIL | pass | FAIL |
| after:cleanup | - | pass | - | - |

| Phase applied over live rows | Result |
|---|---|
| rename | pass |
| cleanup | pass |

### Failure triage

| Cause | Failed checks | Meaning |
|---|---|---|
| app-test | 2 | an app command failed with no database or harness error in its output (an assertion, say): may be caused by the schema or by the test itself |

The cause comes from pattern matching on exit codes and error text, so treat it as a hint.

First failing state: `after:rename`. Later states build on it, so a failure there can repeat in every state after it.

`-` means the check does not apply in that state (for example the old version is already retired).

## Failures

### new@after:rename (app-test)

new test exited with code 1

```
[new test]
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
AssertionError: GET /projects/2/services: services is ['slack', 'slack'], not ['slack']
```

### rollback@after:rename (app-test)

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
AssertionError: GET /projects/2/services: services is ['slack', 'slack'], not ['slack']
```
