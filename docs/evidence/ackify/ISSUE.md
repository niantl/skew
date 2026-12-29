Hi, and thank you for ackify and for the quick fix of #28.

I found an edge case in the update from 1.3.11 to 1.3.12. **The documented update with `docker compose up -d` is not affected**, because Compose stops the old container before it runs the migration. The problem only occurs if a 1.3.11 instance keeps running after migration `0021_normalize_signer_emails`, for example in a rolling update with two instances. I understand that running several instances is listed as a future feature, so this may be outside what you support today.

### Steps to reproduce

1. Start 1.3.11 with PostgreSQL and create a document.
2. Run `/app/migrate up` from the 1.3.12 image while 1.3.11 keeps running.
3. On 1.3.11, send `POST /api/v1/users/me/documents/{docId}/signers` with `{"email": "Sam.Hill@example.test", "name": "Sam"}`. It answers 201.
4. Stop 1.3.11, start 1.3.12, and send the same request again.

**Expected:** 201, as for any signer who is already on the list.

**Actual:** 500, `Failed to add expected signer`, in any letter case and on every further attempt. PostgreSQL logs:

```
ERROR:  duplicate key value violates unique constraint "idx_expected_signers_doc_lower_email"
```

### Cause

1.3.11 stores the address as typed, although the migration has already lower-cased the table. In 1.3.12, `AddExpected` lower-cases the address and then uses `ON CONFLICT (doc_id, email) DO NOTHING`. That clause doesn't match the stored `Sam.Hill@example.test`, and the new unique index on `(doc_id, LOWER(email))` rejects the insert. The clause is still the same on the main branch (`3272fd5`).

### Possible fix

`ON CONFLICT (doc_id, LOWER(email)) DO NOTHING` would match the new index. I tried this in plain SQL, but not in ackify itself.

If you're interested, I'd be glad to contribute a regression test and this fix.

### How this was found

- **Automatically:** [Skew](https://github.com/niantl/skew), a tool I wrote for testing rolling deployments, ran both versions together and reported that 1.3.12 then returns a signer list with `Sam.Hill@example.test`, which it doesn't return when it runs alone. I had chosen the test requests after reading the migration.
- **By hand, afterwards:** the 500 response, its cause, and the check that the documented update is not affected. The tool did not find the 500.

Tested with the unmodified published images of 1.3.11 (`sha256:5f7ae25788297f91d40c9dce42b051e74ecd3b16501d0060eaf4a1812fbb65f7`) and 1.3.12 (`sha256:8c822a0f2fe36951108615148ad3d240b76812300bb0e3abeb13ad1bbce6d794`) on PostgreSQL 18. This [script](https://github.com/niantl/skew/blob/v0.1.0/bench/reproduce_ackify_upgrade.sh) reproduces both update orders; it puts a small wrapper in front of the app to sign in.

I used an AI assistant (Claude Code) for the investigation and this report.
