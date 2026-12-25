# Search for historical defects (P9-T1)

Suitable means, by protocol 23.2: two versions, wrong data visible over HTTP, PostgreSQL or behaviour that can be reproduced faithfully on it,
sequential steps, and a public description of cause and effect. Written by Claude Code.

**2026-12-25, from 19:45 UTC.** The search ended when three suitable cases had been found, so the rule of 8 hours didn't apply.

## Queries and sources

1. The four candidates named in the plan, read in full through the public GitLab and GitHub APIs.
2. Web: "postmortem rolling deployment old and new version running at same time database migration wrong data PostgreSQL column rename backfill incident".
   General articles only, and GitLab's page on multi-version compatibility.
3. Web: "github issue "rolling deploy" old pods write stale value new column backfill NULL rows wrong response after migration". The same articles.
4. Web: "GitLab multi-version compatibility examples ...". The same page. Its section "Examples of previous incidents" lists seven. Each linked issue was read.
5. Web: two searches for the causes of the parallel-build and Markdown incidents. The linked merge requests were found through GitLab's API instead.

## Candidates

| Case | Decision | Reason |
|---|---|---|
| GitLab 9176, service templates | **accepted** | Trigger and two versions; cause and code are public |
| GitLab production 2442, `CI_NODE_TOTAL` is an object | **accepted** | New code stores another shape, old code sends it on |
| GitLab 208255, stale Markdown cache | **accepted** | Mixed cache versions; the fix shows the exact line |
| GitLab 118840, links with `-` | rejected | Broken links (404), no wrong data |
| GitLab production 1772, sidebar did not load | rejected | The sidebar shows an error; a type mismatch in the browser, not wrong data in an answer |
| GitLab production 1944, artifact uploads | rejected | Requests fail with an error; no wrong data |
| GitLab-FOSS 64151, releases | rejected | Requests fail with an error (NOT NULL); no wrong data |
| pyn 2505, startup backfill | rejected | An audit found it; no wrong result was observed or described |
| Hologram 2022, backfill | rejected | Needs a write that commits while the migration runs, so the steps are not sequential |

**Limitation.** All three cases come from one organisation, because it documents such incidents in one place. They say nothing about how
common these defects are elsewhere.
