# Complete verification of commit fd4a1a8 (P2 to P6 after the review)

Executed on 2026-12-25 in a separate worktree. 198 tests: 197 passed, **1 failed**: `clones` could not create its first container within 60 s. The
same test failed at the same point on 1a80677 (`../../p6/docker-all-two-failures.txt`). It is the first Docker test of the suite.

Cause: supported by a third case, not proven. Docker creates containers one after another (`../docker-costs.txt`), so a queue of creations can pass the
limit on a slow computer. Starting 18 at once hit it as well. The limit for creating is now 180 s, and workers start one by one. The test was not changed.
