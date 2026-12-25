# P0-T3 follow-up: indirect ways out

- **Question:** the app has no way out by itself. Can it get out through PostgreSQL or the forwarder, which joined both
  networks in the first design?
- **Status:** PASS for the app role as Skew plans to set it up. **FAIL if a superuser installs `dblink`**, unless PostgreSQL is
  on the isolated network only.
- **Command:** `docs/evidence/p0/egress-experiment.sh <masq|nomasq|pgfwd> <journal>`, on PostgreSQL 18.7
- **Started:** 2026-12-25T05:53:38Z, 05:54:42Z and 05:59:32Z. Commit: uncommitted.
- **Raw output:** `egress-raw-{masq,nomasq,pgfwd}.txt`, `egress-journal-*.txt`

| Probe | Ordinary second network (`masq`) | Masquerading off (`nomasq`) | PostgreSQL isolated, own forwarder (`pgfwd`) |
|---|---|---|---|
| Control: ordinary container reaches 1.1.1.1:443 | Connects | Connects | Connects |
| App reaches it directly | Blocked | Blocked | Blocked |
| PostgreSQL container reaches it | **Connects** | **Connects** | Blocked |
| PostgreSQL container reaches the Windows host's address | **Reachable** (refused) | **Reachable** (refused) | Blocked |
| App role opens a way out itself (7 attempts) | All refused | All refused | All refused |
| App role, after a superuser installed `dblink` | **Connects** | **Connects** | Blocked |
| Forwarder container reaches 1.1.1.1:443 | Connects | Connects | Connects |
| WSL2 still reaches the app and PostgreSQL | Works | Works | Works |

**The seven attempts:** create `dblink`, create `postgres_fdw`, create a subscription, `COPY TO PROGRAM`, a C function,
`ALTER SYSTEM` and `SET ROLE postgres`.

**The forwarder.** It listens on one port and always connects to the app, whatever address the request names, so the app
only gets its own page back. A flaw in `socat` itself could change that; this wasn't tested.

**What follows**
1. The app role must stay unprivileged, and Skew must never install `dblink`, `postgres_fdw` or similar in a template.
2. If a scenario's migration ran as superuser, it could open the route. `pgfwd` closes it on the network level.
3. **Decided:** the owner approved `pgfwd` on 2026-12-25 (ADR 007). `network-raw-approved.txt` repeats all checks on it.
4. Turning masquerading off doesn't help on Docker Desktop.

**IPv6.** Both networks had IPv6 off and no container had an IPv6 address. The ordinary control container couldn't use IPv6
either, so there is no positive control: IPv6 blocking is NOT VERIFIED.

**Corrections to the script.** In the first run the TCP probe didn't start (exit 127), which could have been read as "blocked".
That run was discarded, and the script now marks such a result `PROBE DID NOT RUN`. No saved run contains one.
