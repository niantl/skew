---
name: skew-fixture
description: Write or change a Skew test fixture (an app pair, migration and scenario). Use for any work under fixtures/.
---

# Write a fixture

1. Check in `docs/progress.md` that the approved phase includes fixture work. Never read, search for or ask
   about `skew-sealed`.
2. Start from the fixture template once P3-T2 has created it. Before that, follow the task's own text.
3. Write `expected.md` first: what a user should see after each step, and why. The owner commits it, or
   approves the commit, **before any Skew run**.
4. Add a provenance label as section 22.2 of the plan defines: who wrote it, when, and what it is based on.
5. Run each version alone and check it against `expected.md`. If the pure versions disagree where they should
   agree, fix the fixture before going on.
6. Pin base images by digest, run as a non-root user and don't migrate on startup.
7. **Refuse** a comparison rule that exists only to catch or hide this fixture's defect, and any fixture name in
   `src/`.
8. Never change `expected.md` to match what Skew reported. If it was wrong, record it in
   `docs/test-integrity.md` with the owner's approval.
