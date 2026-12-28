# ackify 1.3.11 to 1.3.12: signers added during a rolling update

**Status: draft of a report. Nothing was sent to the project.** Investigated on 2026-12-28 with upstream's published images, by digest.

## Outcome

| Question | Answer |
|---|---|
| Is the mixed case in 1.3.11 itself a known defect? | Yes: [issue 28](https://github.com/kolapsis/ackify/issues/28), closed as fixed in 1.3.12. Not worth reporting again |
| Is there something new? | Yes. If 1.3.11 still runs while 1.3.12's migration has been applied, **1.3.12 later answers 500** for signers added in that time |
| Does the documented update cause it? | **No.** `docker compose up -d` stopped 1.3.11 before the migration in both runs. 0 errors, 0 rows left behind |
| Does ackify support rolling updates? | It doesn't say so. Its architecture page lists several backend instances under "Horizontal Scaling (future)" |
| Is it unintended? | Very probably. The migration's comment promises unique addresses "independent of the application normalizing input", and the code's comment says that "the ON CONFLICT deduplication is case-insensitive". For such rows it isn't |
| Known upstream? | No issue, pull request, test or document about it was found among the 25 issues and 2 pull requests, on 2026-12-28. 1.3.12 was the latest release |

**Assessment:** a real defect with low reach. It needs an update order that the project doesn't document. It is worth a short, friendly report, because the fix is
small and it lasts until somebody corrects the rows by hand.

## Evidence

- `upgrade-rolling.txt`, `upgrade-documented.txt`: `bench/reproduce_ackify_upgrade.sh rolling` and `documented`. Unmodified images and migrations, upstream's
  service order and database roles; only a wrapper in front of the app signs the user in.
- `../p9/ackify-by-hand.txt`: an earlier check on Skew's kind of database.
- Skew found the mixed-case rows. It did **not** find the errors with status 500: its workload doesn't send those requests. They were found by hand afterwards.

## Proposed issue

[ISSUE.md](ISSUE.md) has the complete text. It isn't posted.

## Not verified

- The suggested `ON CONFLICT` works in plain SQL (`conflict-clause.txt`), but was not built into ackify. The `UPDATE` was tried on ackify, and it helped.
- Reminders for such a signer were not tested. If reminder rows refer to the address, the `UPDATE` may need the same care as in migration 0021.
- Kubernetes or another real rolling update was not used. The order was made by hand.
