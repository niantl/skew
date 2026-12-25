# Expected behaviour: service-templates

**Provenance:** `faithful_minimal_reproduction`, written by Claude Code for P9-T2, 2026-12-25. **Mechanism:** version interaction through a trigger.

**Sources.** GitLab.com incident of 2020-02-11: [review, issue 9176](https://gitlab.com/gitlab-com/gl-infra/production-engineering/-/issues/9176),
[merge request 23595](https://gitlab.com/gitlab-org/gitlab/-/merge_requests/23595), `rename_column_concurrently` in the code of 12.8, and
[GitLab's own summary](https://docs.gitlab.com/development/multi_version_compatibility/).

**Claimed cause.** `services.template` was renamed to `instance`. While both columns exist, a trigger sets `instance := template` on every write. New
code copies a template with all columns and resets only `instance`, so `template` stays true and the trigger makes the copy a template again.
Every later project gets one more service.

**API.** An administrator creates one template. Every new project has exactly one service for it.

**What a user sees when it goes wrong.** V2 creates the first project between `start_v2` and `cleanup`. The second project then has `["slack", "slack"]` instead of
`["slack"]`, whichever version creates it, also after an abort. The first project is always right. Not wrong if V1 creates the first project, or if
both are created after `cleanup`.

**Simplified.** One template with three columns; no URL checks, queues or permissions; the SQL is written by hand and not by Rails. Column copy, trigger and
cleanup follow the original code. The incident was found while old and new code ran together; here the defect needs only V2 and the trigger.

**Rules:** none.

**General invariants**, from the API description: `one-service-each`, `service-has-project`. Their author knew the defect, so they are no blind baseline.
