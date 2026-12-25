# ADR 013: A migration that fails only after traffic is a divergence

**Status:** accepted by the owner on 2026-12-25, before any evaluation. Amends the row "Migration command fails" of section 12.6.

**Decision.** A failed migration is a `BEHAVIORAL_DIVERGENCE` at the transition if all of these hold:
- the command ended by itself with an exit code other than 0, 125 and 137;
- the same transitions succeed in `R2-migrated`, where no explored request comes first;
- it fails again in 3 of 3 reruns of the schedule.

A timeout, signal 9, too little memory and any Docker error stay harness failures. A migration that also fails in `R2-migrated`
still makes the scenario unusable (exit code 3).

**Why.** Old-version traffic that breaks the next migration step, such as `SET NOT NULL` after V1 wrote empty values, is a common rollout
defect. The plan's rule called it a fault of Skew and stopped the check after three schedules.

**Consequences.** Operations after the failed migration did not run in that schedule, so nothing is concluded about them.
