# ADR 012: Reuse a read-only container between schedules

**Status:** accepted by the owner on 2026-12-25. Amends ADR 001 ("fresh containers") and P1-T6 ("never restarted in place").

**Decision.** A service's containers may serve several schedules if its Compose entry has `read_only: true`, and it has no
`tmpfs`, and its image declares no volume. Skew then starts every app and every migration as a **new process** in a waiting
container. After each one it kills every process as root and compares what is left with what the container held when it was
new: processes, `/dev` with its message queues, and System V IPC. Shared memory (`/dev/shm`) isn't mounted at all. If anything
differs, or the check itself fails, the container is removed and a new one is made. All other services get new containers as before.
The database is new for every schedule in both cases.

**Why.** On the owner's computer a new container costs about 3.1 s, whether 1, 4 or 8 are started at once
(`evidence/p7/docker-costs.txt`), and a schedule needs four. A process in a waiting container costs 0.1 to 0.2 s. So parallel workers
alone can't come near 15 minutes for 303 schedules.

**Rejected.** Keeping an app running between schedules: its memory would carry over. `docker diff` on writable containers: about 1 s
each, and it doesn't see tmpfs. Creating containers ahead of time: the total work for Docker stays the same.

**Consequences.**
- An app must work with a read-only file system to be fast. Skew never sets this by itself.
- Finished child processes that nobody collects stay as zombies. They hold nothing. After 64 the container is replaced.
- A connection closed by the app can keep its port busy for a minute. An app that doesn't set `SO_REUSEADDR` may then fail to start.
  That is a harness failure, never a divergence.
- What a kernel keeps outside of these places is not checked.
