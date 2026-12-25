# Expected behaviour: parallel-builds

**Provenance:** `faithful_minimal_reproduction`, written by Claude Code for P9-T2, 2026-12-25. **Mechanism:** representation mismatch.

**Sources.** GitLab.com incident of 2020-07-21: [production issue 2442](https://gitlab.com/gitlab-com/gl-infra/production/-/issues/2442),
[merge request 33705](https://gitlab.com/gitlab-org/gitlab/-/merge_requests/33705), and
[GitLab's own summary](https://docs.gitlab.com/development/multi_version_compatibility/).

**Claimed cause.** New code stores the option `parallel` as `{number, total}` instead of a number. Old API servers pass it on as it is, so a runner gets
`CI_NODE_TOTAL='{:number=>9, :total=>9}'`.

**API.** A job with `parallel: 9` gives the runner `CI_NODE_TOTAL` 9.

**What a user sees when it goes wrong.** V2 serves `push-commit`, then V1 serves the runner: `CI_NODE_TOTAL` is the text of an object. Also after an abort. Not wrong
if V1 stored the job, or if V2 serves the runner.

**Simplified.** One HTTP call stands for the worker that stores the build. The object is printed as JSON and not in Ruby's notation. There is no
database migration in this case, as in the incident.

**Rules:** none.

**General invariants**, from the API description: `name-present`, `has-parallel`. Their author knew the defect, so they are no blind baseline.
