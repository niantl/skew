# ADR 007: Isolated network with fixed-target forwarders

**Status: ACCEPTED by the owner on 2026-12-25,** including PostgreSQL behind its own forwarder.

## Context
Apps under test may call real services. They must not reach them, yet Skew has to reach the app, and the app has to reach
PostgreSQL. P0 tested this on the owner's computer: `docs/evidence/p0/network.md` and `egress.md`.

## Decision
1. Each run gets an **isolated network**: `--internal`, `-o com.docker.network.bridge.gateway_mode_ipv4=isolated`, IPv6 off.
   The app **and PostgreSQL** join only this network.
2. A second, ordinary network carries published ports, always on `127.0.0.1` with a random port. **Only the forwarders**
   join both networks.
3. There are two kinds of forwarder, one for the app and one for PostgreSQL. Each is a `socat` container with one listening
   port and one destination fixed on its command line. It takes no destination from the client, so it isn't a proxy.
   `alpine/socat@sha256:9377a8c05fe81402d2f68885eb417d485c02c1456b9ca6b8b60ce09064252908`
4. Destinations are full names under `.internal`, such as `app.skew-<run ID>.internal`. That ending is reserved for private
   use. With a short name like `app`, a forwarder whose target is gone could ask outside DNS for it.
5. **Fail closed.** Before any app starts, Skew checks what is in effect, not what it asked for: the network is internal,
   IPv6 is off, the mode is `isolated`, and the Docker VM has no address on the bridge. If any check fails or can't run, the
   run stops with a harness error (exit code 4). There is no fallback and no option to continue.
6. PostgreSQL's app role stays unprivileged, and Skew never installs `dblink`, `postgres_fdw` or similar.

## Alternatives, all tested unless noted
- **`--internal` alone,** the plan's design: the app can still reach the Docker VM.
- **PostgreSQL on both networks,** the plan's design: the app reached the internet through it once a superuser had installed
  `dblink`.
- **Turning off masquerading on the second network:** PostgreSQL still reached outside on Docker Desktop.
- **Normal network with a warning,** the plan's fallback: rejected by audit correction A. Not tested.
- **HTTP proxy as forwarder:** not needed, and it would be a proxy. Not tested.

## Consequences
- No container that runs app code or SQL has a route out. Only the forwarders do, and they run nothing but `socat`.
- One more container per run to start, check and remove, and one more hop for Skew's own SQL. **The time wasn't measured;**
  P2-T8 must include it.
- Asking Docker isn't enough. It silently accepted a misspelled option and made a weaker network, which is why step 5 checks
  the result (`docs/evidence/p0/fail-closed-raw.txt`).

## Limits: this isn't universal isolation
- **Tested:** IPv4 over TCP, and DNS through Docker's resolver, on one computer with Docker Desktop 4.99.0.
- **IPv6: NOT VERIFIED.** This network has no IPv6, so there was no positive control. Skew requires IPv6 to be off.
- **Native Linux and CI: NOT VERIFIED.** There the bridge address belongs to the host itself. The checks must be repeated on
  Linux before Skew claims isolation there.
- **Other protocols,** such as UDP other than DNS, and ICMP: not tested.
- **Image builds have normal network access** and run the Dockerfile.
- A flaw in `socat` or Docker could break the isolation. Neither was tested for that.
