# Pilot: kolapsis/ackify 1.3.11 to 1.3.12

**Provenance:** a real release of a real app, chosen by `bench/protocol/sample.md`. It is not a known defect. Written by Claude Code on 2026-12-25 after
reading the migration and the code change, **before the first run**. So the workload is not blind: it was written to touch what the migration changes.

Migration `0021_normalize_signer_emails` lower-cases the email addresses of expected signers and adds a unique index on `lower(email)`. 1.3.11 stores addresses
as typed and compares them exactly. 1.3.12 lower-cases them and ignores case.

## Expected

1. **Divergence.** 1.3.11 adds a signer who is already on the list with other capitals, after the migration. Its `ON CONFLICT (doc_id, email)` doesn't cover the
   new index, so it answers 500. Alone, 1.3.11 answers 201 (a second entry) and 1.3.12 answers 201 (nothing new).
2. The two versions alone show different lists and counts. That is the purpose of the release. Mixed schedules may show lists that neither version shows alone,
   such as one entry typed with capitals.
3. Whether any of this matters to users is for the maintainers to say. The release notes don't promise a rolling deployment.

## Changes to the app for the test

Two lines of old migrations (no separate role, no FORCE of row security), because Skew's database user is not a superuser. A wrapper signs users in and fetches a
CSRF token from the same instance before each write. The code of both releases is unchanged.
