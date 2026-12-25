---
name: skew-phase
description: Start or finish a Skew implementation phase (P0 to P16). Use when the owner asks to begin, continue, close or gate a phase.
argument-hint: "[start|finish] [phase]"
---

# Start or finish a phase

## Start
1. Read `docs/progress.md`. Stop unless it names this phase as approved. A finished earlier phase isn't approval.
2. Read `docs/plan-corrections.md`, then only this phase's section and the sections it refers to in
   `docs/SKEW_IMPLEMENTATION_PLAN.md`.
3. Check that every phase it depends on is done and has evidence. Run `scripts/check-env.sh`.
4. List the tasks in dependency order. Stop and say so if the plan is wrong or unclear.

## Finish
1. Run `scripts/verify.sh` and show the result. `SKIP` isn't a pass. An ignored test is a failure.
2. Go through each acceptance criterion with its evidence file. Use `skew-evidence` for anything missing.
3. Update `docs/progress.md`, `docs/limitations.md` and `README.md`. Record active engineering time and
   unattended machine time separately; write `not measured` if nobody measured it.
4. Ask the owner the phase's "defend" questions and wait. Don't answer them for the owner.
   `docs/learning/` is written by the owner.
5. List what is incomplete, then **stop**. The next phase needs the owner's written approval.
