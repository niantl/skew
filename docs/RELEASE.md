# Publication checklist

Nothing has been pushed, tagged for release or sent to anybody. Every step below needs the owner's go-ahead.

## Decisions for the owner

1. **Licence.** All 144 Linux dependencies allow use in a project under MIT or Apache-2.0 (checked with `cargo metadata` on 2026-12-28).
2. **ackify.** Send the drafted report (`docs/evidence/ackify/README.md`), or not.

## Steps

```bash
git push origin main protocol-v1 engine-b1
# then on GitHub: run the CI workflow by hand (it includes the demonstration) and, once it passes,
# correct "not verified" in README.md and docs/limitations.md
git tag -a v0.1.0 -m "Skew 0.1.0" && git push origin v0.1.0
```
