# migration-safety-checker report: markdown-cache

**Verdict: UNSAFE** (2 of 6 required checks failed)

| Database state | Old app | New app | Old writes, new reads | New writes, old reads (rollback) |
|---|---|---|---|---|
| baseline | pass | - | - | - |
| after:start-new-release | pass | FAIL | pass | FAIL |

| Phase applied over live rows | Result |
|---|---|
| start-new-release | pass |

### Failure triage

| Cause | Failed checks | Meaning |
|---|---|---|
| app-test | 2 | an app command failed with no database or harness error in its output (an assertion, say): may be caused by the schema or by the test itself |

The cause comes from pattern matching on exit codes and error text, so treat it as a hint.

First failing state: `after:start-new-release`. Later states build on it, so a failure there can repeat in every state after it.

`-` means the check does not apply in that state (for example the old version is already retired).

## Failures

### new@after:start-new-release (app-test)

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
AssertionError: PUT /issues/1: description_html is '<p dir="auto">first</p>', not '>second<'
```

### rollback@after:start-new-release (app-test)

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
AssertionError: PUT /issues/1: description_html is '<p dir="auto">first</p>', not '>second<'
```
