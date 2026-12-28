# Publication checklist

- [x] MIT licence, README, changelog
- [x] No keys, tokens, passwords or private e-mail addresses in any commit. The only passwords belong to throwaway test databases; one signing key is a public example (RFC 8032)
- [x] No copied source code found. All 144 Rust packages for Linux allow use under MIT or Apache-2.0
- [x] Private details redacted, see [REDACTION.md](evidence/REDACTION.md)
- [ ] Owner: approve the push, then `git push origin main protocol-v1 engine-b1`

Then on GitHub:

- [ ] Add a description and topics, for example `postgresql`, `rolling-deployment`, `database-migrations`, `testing`, `rust`
- [ ] Turn on private vulnerability reporting and secret scanning
- [ ] Run the CI workflow by hand; it includes the demonstration. If it fails, fix that first
- [ ] Correct "not verified" for native Linux and GitHub Actions in `README.md` and `limitations.md`, as far as the run shows it

Release, source only (a compiled program would need the licence texts of its dependencies):

- [ ] Set the date in `CHANGELOG.md`, then `git tag -a v0.1.0 -m "Skew 0.1.0" && git push origin v0.1.0`

ackify:

- [ ] Owner: approve the text in [ISSUE.md](evidence/ackify/ISSUE.md). Post it only after the push, because it links to this repository, and check for a newer release or report first
