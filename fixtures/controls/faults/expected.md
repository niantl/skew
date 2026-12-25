# Fault control

Not a rollout case. V1 and V2 are identical, so without a fault `skew check` must exit with 0. `tests/docker_faults.rs`
changes one word of `scenario.yaml`, or disturbs the run from outside, and expects the exit code of P2-T7 in the plan.
