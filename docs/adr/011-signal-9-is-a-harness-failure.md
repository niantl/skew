# ADR 011: An app killed by signal 9 is a harness failure

**Status:** accepted with P2 (the plan's P2-T7 prescribes it)

**Decision.** When a request loses its connection, Skew looks at the app's container. If the app ended by itself, that is an
observation (`app_crashed`). If it ended with exit code 137 or was out of memory, the run is invalid (exit code 4).

**Why.** Exit code 137 means signal 9. Docker, the kernel's memory killer, a person and the app itself can all send it, and
Skew can't tell which. Blaming the app could report a defect that doesn't exist.

**Consequence.** An app that kills itself with signal 9 is reported as a harness failure, not as a divergence. It is never
reported as a pass.
