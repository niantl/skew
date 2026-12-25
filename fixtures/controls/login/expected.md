# Expected behaviour: login

**Provenance:** `synthetic_planted` without a defect, written by Claude Code for P7-T4, 2026-12-25. For the tests of support services; not one of the 12 controls.

Both versions are the same app. A login gives a cookie, and its session lives in a cache that every schedule gets new. So `visit` is always visit 1 and
`visit-again` always visit 2, for the user "ada". **No divergence is expected.** The cookie must not appear in anything Skew writes.
