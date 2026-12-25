# Note on docker.txt

The log ends with exit code 1. All 140 compiled tests passed: 116 library, 7 command line, 3 cleanup, 12 fault, 1 slice and
1 saved-trace test. They were built from commit 4cc115a before anything else was edited.

The last step of `cargo test`, the doc-tests, compiles the files on disk when it starts. By then they held unfinished work on
P4 to P6, which didn't compile. So the doc-test step is **unverified** for this commit. Skew has no doc-tests.
