# Expected behaviour: markdown-cache

**Provenance:** `faithful_minimal_reproduction`, written by Claude Code for P9-T2, 2026-12-25. **Mechanism:** stale read.

**Sources.** [GitLab issue 208255](https://gitlab.com/gitlab-org/gitlab/-/issues/208255), its fix in
[merge request 32219](https://gitlab.com/gitlab-org/gitlab/-/merge_requests/32219), `cache_markdown_field.rb` of 12.8, and
[GitLab's own summary](https://docs.gitlab.com/development/multi_version_compatibility/).

**Claimed cause.** The rendered HTML is stored with the version of the renderer. An edit first refreshes HTML of another version, with the old text. Text and HTML
have then both changed, and the code takes the HTML for new. It should have been rendered again.

**API.** After an edit, `description_html` shows the new text.

**What a user sees when it goes wrong.** The version that serves `edit` is not the one that rendered the issue last. The answer has the new `description` and the old
`description_html`, and so has every later view by the same version. A view by the other version renders again and repairs it. Two examples: V1 creates the issue and
V2 serves `edit`; or V2 serves `view` and V1 then serves `edit` (this order of requests is not in the scenario). Not wrong if V1 serves `edit`, or if a
view by V2 comes first and V2 serves `edit`; that order is not in the scenario either.

**Simplified.** A renderer that only adds a paragraph; the version change is one attribute of it. There is no database migration, as in the original.

**Rules**

- `$.description_html`: `expected: equals_serving_reference`. V2 renders paragraphs with another attribute; this is why the cache version changed.

**General invariants**, from the API description: `html-shows-text`. Their author knew the defect, so they are no blind baseline.
