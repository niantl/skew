# Proposed issue for kolapsis/ackify. NOT POSTED, waiting for the owner's approval.

**Title:** Signers added by 1.3.11 after migration 0021 cause a 500 in 1.3.12 (rolling updates only)

**Body:**

Hi, and thank you for ackify and for the quick fix of #28.

I found an edge case in the update from 1.3.11 to 1.3.12. **The documented update with `docker compose up -d` is not affected**, because Compose stops the old container before
it runs the migration. It only happens if a 1.3.11 instance keeps running after migration `0021_normalize_signer_emails`, for example in a rolling update with two
instances. I know that several instances are listed as a future feature, so please treat this as low priority.

### What happens

1.3.11 stores a new signer's address as typed, for example `Sam.Hill@example.test`, although the migration has already lower-cased the table. After the update, 1.3.12 answers
500 whenever that person is added to the same document again, in any letter case. This lasts until the row is corrected by hand.

### Steps to reproduce

1. Start 1.3.11 with PostgreSQL and create a document.
2. Run `/app/migrate up` from the 1.3.12 image while 1.3.11 keeps running.
3. On 1.3.11, `POST /api/v1/users/me/documents/{docId}/signers` with `{"email": "Sam.Hill@example.test", "name": "Sam"}`. It answers 201.
4. Stop 1.3.11, start 1.3.12, and send the same request again.

**Expected:** 201, as for any signer who is already on the list.

**Actual:** 500, `Failed to add expected signer`. PostgreSQL logs:

```
ERROR:  duplicate key value violates unique constraint "idx_expected_signers_doc_lower_email"
```

### Cause

`AddExpected` lower-cases the address and then uses `ON CONFLICT (doc_id, email) DO NOTHING`. The stored row is `Sam.Hill@…`, so that clause doesn't match it, and the new
unique index on `(doc_id, LOWER(email))` rejects the insert. The clause is still the same on the main branch (`3272fd5`).

### Possible fix

`ON CONFLICT (doc_id, LOWER(email)) DO NOTHING` would match the new index. I tried this in plain SQL, but not in ackify itself.

To repair an affected installation, this worked in my test, on a database without reminder logs:

```sql
UPDATE expected_signers SET email = LOWER(email) WHERE email <> LOWER(email);
```

If there are reminders for such a signer, the foreign key from `reminder_logs` probably needs the same care as in migration 0021. I didn't test that.

### How this was found

- **Automatically:** [Skew](https://github.com/niantl/skew), a tool I wrote for testing rolling deployments, ran 1.3.11 and 1.3.12 together. It reported that 1.3.12 then shows a
  signer list with `Sam.Hill@…`, which it never shows when it runs alone. I had chosen the test requests after reading your migration.
- **By hand, afterwards:** the 500 in 1.3.12, its cause, the repair, and the check that the documented update is safe. Skew did not find the 500.

Tested with the published images of 1.3.11 (`sha256:5f7ae25788297f91d40c9dce42b051e74ecd3b16501d0060eaf4a1812fbb65f7`) and 1.3.12
(`sha256:8c822a0f2fe36951108615148ad3d240b76812300bb0e3abeb13ad1bbce6d794`) on PostgreSQL 18. The images and migrations were unmodified. A
[script](https://github.com/niantl/skew/blob/main/bench/reproduce_ackify_upgrade.sh) reproduces both update orders; it puts a small wrapper in front of the app to sign in.

I used an AI assistant (Claude Code) for the investigation and this report. I'm happy to test a fix.
