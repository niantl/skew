# Limitations

**Skew has no product code yet, so it can't detect anything.** Limits of the planned approach are in section 33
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
