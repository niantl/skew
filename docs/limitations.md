# Limitations

**Skew can start and remove apps and databases, but it doesn't compare anything yet, so it can't detect divergences.** Limits of the planned approach are in section 33
of the plan.

Known after P0:

- **IPv6 isolation, native Linux and the CI workflow on GitHub are NOT VERIFIED.**
- A plain `--internal` network still lets containers reach the Docker VM through the bridge gateway (ADR 007).
- Isolation was tested over IPv4 and TCP, on one computer, with Docker Desktop.
- An isolated app can still reach every other container on its own network, including PostgreSQL.
- Building an image runs its Dockerfile, which network isolation at run time doesn't restrict.
- Forwarder containers can reach outside. They only run `socat` with a fixed destination.
- Claude Code permission rules match command text. They reduce accidents and aren't a security boundary.
- This computer has 7.7 GiB of memory, 3.7 GiB of it in WSL2, so running several workers at once may not be possible.

Known after P1:

- Starting a container takes 3 to 5 s with Docker Desktop on this computer, and Docker seems to start them one after
  another. A whole run therefore takes most of a minute. See `evidence/p1/`.
- The isolation check looks at the network's settings and its bridge at the start of each run. It doesn't watch them later.
- The run's PostgreSQL has crash safety turned off (`fsync=off`), because its data never outlives the run.
- `skew clean` only finds runs below the current folder, and needs their journals. Without a journal it removes nothing.
- After a kill, `skew clean --apply` waits up to 60 s for `docker` commands that are still running, and then asks to be run
  again. An image build can take longer than that.
- Only services named in the scenario are started. Apps can't use other services, such as Redis.
