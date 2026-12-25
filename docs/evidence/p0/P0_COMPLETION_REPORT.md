# P0 completion report

2026-12-25. **Every P0 acceptance criterion is met. The exit gate is still closed:** the owner has yet to authorize P1.

## 1. Acceptance matrix

| Task | Status | Evidence | Remaining limitations |
|---|---|---|---|
| P0-T1 Environment check | PASS | `environment.txt` (exit 0), `environment-docker-down.txt` | Memory is below the recommended 8 GB. A first start from a cold cache can need the reported retry |
| P0-T2 Dependencies | PASS | `toolchain.txt`: a program with a build script compiled, linked and ran | None known |
| P0-T3 Network isolation | PASS, 8 of 8 | `network.md`, `egress.md`, `network-raw-approved.txt`, `fail-closed-raw.txt` | IPv4 and TCP on this computer only. Check 7 is owner-reported |
| P0-T4 PostgreSQL lifecycle | PASS, 28 of 28, twice | `database-pg18.md` | Timings are noisy; the difference between versions isn't established |
| P0-T5 Governance | PASS | `permissions.md`, `ci-local.txt`, `scripts/verify.sh` | GitHub has never run the workflow. Permission rules aren't a security boundary |

| Acceptance criterion in the plan | Status |
|---|---|
| `check-env.sh` exits 0 | PASS |
| All eight network checks have recorded results and a decision | PASS |
| Lifecycle facts are confirmed | PASS, on PostgreSQL 18.7 |
| Governance files exist | PASS |
| Exit gate: owner approves ADR 007 | PASS |
| Exit gate: owner answers the "defend" questions | PASS, answered in conversation on 2026-12-25. `docs/learning/P0.md` isn't written yet |
| Exit gate: owner authorizes P1 | **Waiting for the owner** |

**NOT VERIFIED:** IPv6 isolation, native Linux, the CI workflow on GitHub.

## 2. Environment

WSL2 5.15.167.4, Ubuntu 24.04, 4 CPUs, 3.7 GiB of memory in WSL2 (7.7 GiB in the computer; left unchanged). Docker Desktop
4.99.0, engine 29.9.3, Compose 5.7.0. Rust 1.101.0 (pinned in `rust-toolchain.toml`), GCC 13.3.0, Python 3.14.3, Node 24.14.0,
Claude Code 2.1.357.

## 3. Dependencies

Installed with the owner's approval: `build-essential` (by the owner) and Rust through `rustup`, which added a line to `~/.bashrc`
and `~/.profile`. No mandatory dependency is missing.

## 4. Network checks, approved layout

| # | Check | Result |
|---|---|---|
| 1 | Outside address blocked | PASS |
| 2 | Outside name blocked | PASS |
| 3 | Discovery by name | PASS |
| 4 | WSL2 through the forwarder | PASS |
| 5 | Forwarder after app replacement | PASS |
| 6 | App to PostgreSQL | PASS |
| 7 | Second device blocked | PASS, owner-reported, with a control before and after |
| 8 | Windows host blocked | PASS |
| + | Docker VM blocked | PASS; it **was reachable** in the plan's design |
| + | PostgreSQL has no way out | PASS; it **had one** in the plan's design |
| + | Forwarders don't work as proxies | PASS for HTTP `CONNECT`, and SOCKS on the app's forwarder |
| + | Wrong isolation setups are refused | PASS, 5 of 5, by a script. Skew itself has no such code yet |

## 5. PostgreSQL 16 and 18

| Median of 20 cycles | 16, original | 16, rerun | 18, run 1 | 18, run 2 |
|---|---|---|---|---|
| Clone | 386.5 ms | 373.3 ms | 410.4 ms | 640.6 ms |
| Drop | 511.2 ms | 503.5 ms | 571.3 ms | 786.0 ms |

All lifecycle facts are the same on both. Version 18 measured slower, but its runs vary too much to say by how much. For 303
schedules in sequence, cloning and dropping would take about 5 to 7 of the 15 minutes. These aren't benchmark results.

## 6. Failed and inconclusive runs, kept

| File | What happened |
|---|---|
| `environment-before-install.txt` | Correct FAIL before Rust and the linker were installed |
| `environment-cold-timeout.txt` | Exit 1: three tools missed the 5 s limit from a cold cache. Led to the reported retry |
| `network-raw-run1.txt` | Cut off during cleanup |
| `network-raw-approved-run1.txt` | Its probe of the Docker VM tested nothing |
| `fail-closed-raw-run1.txt` | Didn't test the address check by itself |
| `database-raw-run1.txt` | Four failures caused by the script |
| `database-pg16-rerun1-failed-*` | 18 of 20 cycles, during a load spike |

**Not kept:** two early network runs, a first egress run whose probe never started, and a run of version 16 wrongly saved as 18.
Each is described in the matching evidence record.

## 7. Files

**Created since the first report:** `rust-toolchain.toml`, and in `docs/evidence/p0/`: `database-pg18.md`, `egress.md`, the
`egress`, `fail-closed` and `phone-test` scripts, and the raw files named above.
**Changed:** ADR 007, `plan-corrections.md` (F, G and H are new), `CLAUDE.md`, `README.md`, `limitations.md`, `progress.md`,
`check-env.sh`, and the experiment scripts.
**Plan:** the original in the repository root is unchanged. The copy in `docs/` has 15 added notes marked "Amended".
**Product code:** none. **Commits and pushes:** none.

## 8. Governance

- `verify.sh`: 3 passed, 0 failed, 4 skipped. The skipped checks need the Rust package and verified nothing.
- Deny rules refused all eight actions tried, including five forms of forced push in a local throwaway repository.
- `ci.yml` passed `actionlint` 1.7.12, which rejected a deliberately broken copy.
- Review was by the author only. No independent reviewer was used.

## 9. Cleanup

- No container or network with a Skew label is left, and the phone test's ports are closed.
- Kept images: `alpine/socat` and PostgreSQL 18, both needed by ADR 007 and P1.
- NOT VERIFIED: an item-by-item comparison with the state before P0. The laptop shutdown lost that list.

## 10. Deviations from the plan

All are in `docs/plan-corrections.md`: no network fallback (A), privileges through PUBLIC (B), threshold 1 (C), mandatory and
recommended checks (D), separate time records (E), network layout (F), PostgreSQL timings (G), toolchain (H).

## 11. Blockers and decisions before P1

No technical blocker is left. The owner needs to:

1. write the answers to the "defend" questions in `docs/learning/P0.md`;
2. decide whether to commit the P0 files;
3. authorize P1 in writing.
