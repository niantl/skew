# P0-T3: network isolation

- **Claim:** an app on an internal Docker network can't reach outside addresses or the Windows host, while Skew can
  still reach the app and the app can reach PostgreSQL.
- **Status:** PASS, all eight checks, for IPv4 and TCP on this computer. IPv6 and native Linux are NOT VERIFIED.
- **Approved layout (ADR 007):** see "Final run" below. The `plain` and `isolated` runs came before that decision.
- **Commands:** `docs/evidence/p0/network-experiment.sh plain <journal>` and `... isolated <journal>`
- **Environment:** Docker Desktop 4.99.0, engine 29.9.3, WSL2 kernel 5.15.167.4. Commit: uncommitted.
- **Started:** 2026-12-25T04:59:23Z (plain, 67 s) and 05:00:30Z (isolated, 87 s)
- **Raw output:** `network-raw-plain.txt`, `network-raw-isolated.txt`; resource journals `network-journal-*.txt`

`plain` is `docker network create --internal`. `isolated` adds
`-o com.docker.network.bridge.gateway_mode_ipv4=isolated`.

| # | Check | Needed | Plain | Isolated | Positive control |
|---|---|---|---|---|---|
| 1 | Outside address, 1.1.1.1:443 | Fails | PASS | PASS | A normal network connects |
| 2 | Outside name, example.com | Fails | PASS (SERVFAIL) | PASS (SERVFAIL) | A normal network resolves it |
| 3 | Containers find each other by name | Works | PASS | PASS | not needed |
| 4 | WSL2 reaches the app through a forwarder on 127.0.0.1 | Works | PASS | PASS | not needed |
| 5 | Forwarder still works after the app is replaced | Works | PASS | PASS | Fails with no app; new app had a new address |
| 6 | Internal-only app runs SQL on PostgreSQL | Works | PASS | PASS | Same container still can't get out |
| 7 | Another device reaches the published port | Fails | not tested | PASS (owner's phone) | The phone opened the control page, before and after |
| 8 | App reaches the Windows host | Fails | PASS | PASS | A normal network reads from the same Windows listener, before and after |
| + | App reaches the Docker VM (not in the plan) | Fails | **FAIL: reachable** | PASS | A normal network connects, before and after |

## Final run: the approved layout, PostgreSQL 18

`network-experiment.sh approved`, raw output `network-raw-approved.txt`. PostgreSQL is on the isolated network only, and the
app and PostgreSQL each have a forwarder with one fixed target.

- Checks 1 to 6 and 8 PASS, and the Docker VM is unreachable.
- PostgreSQL's own container has no outside access.
- Neither forwarder works as a proxy: an HTTP `CONNECT` through the app's forwarder was answered with 400 by the app itself,
  one through the database's forwarder got no HTTP answer, and a SOCKS greeting got no SOCKS reply.
- `network-raw-approved-run1.txt` is an earlier run with the same results, except that its probe of the Docker VM used an empty
  address and so tested nothing. The final run fixes that.

## Check 7: owner-reported phone test

**Source: the owner's observations on 2026-12-25, not a log.** Service: `phone-test.sh`, run `e500b197`, isolated network and
pinned forwarder. The address is left out here.

| Step | Device | Page | Observed |
|---|---|---|---|
| 1 | Windows | Test, on 127.0.0.1 | Opened |
| 2 | Windows | Control | Opened |
| 3 | Phone | Control, published on all addresses | Opened |
| 4 | Phone | Test, published on 127.0.0.1 only | Failed to load |
| 5 | Phone | Control again | Opened |

The control opened before and after, so the Wi-Fi and the firewall weren't the reason for step 4. This covers one phone, one
network and the app's forwarder. The database's forwarder is published the same way but wasn't tried from the phone.
`phone-test.sh stop` reported nothing left, and both ports then refused connections.

## Failing closed

`fail-closed-experiment.sh`, raw output `fail-closed-raw.txt`. The approved setup was accepted. Five wrong ones were refused:
`--internal` alone, not internal, a misspelled option, an invalid mode, and IPv6 switched on. **Docker silently accepted the
misspelled option** and made a weaker network, so Skew must check the result. This is a script; P1 has to build it into Skew.

## Finding: `--internal` alone leaves the Docker VM reachable

In plain mode Docker gives the bridge an address inside its VM (`172.23.0.1`), and an internal-only container
connected to a process listening there. Any container of any project that publishes a port on all interfaces, or uses
host networking, may be reachable that way. In isolated mode the bridge has no address, the VM's address on the other
network was unreachable, and all other results stayed the same. ADR 007 therefore proposes `isolated`.

## Limits

- IPv4 and TCP only, plus DNS through Docker's resolver. Native Linux and CI weren't tested.
- Forwarders are attached to both networks, so **they** can reach outside. See `egress.md` for PostgreSQL.
- Isolation applies to running containers, not to image builds.

## Earlier runs and corrections to the script

- `network-raw-run1.txt` (run 5270fc39): first version, plain mode. All checks gave the same results. My 110-second
  limit stopped it during cleanup; I removed the leftovers after checking their run label.
- A second run reported the VM as unreachable in plain mode. That was wrong: the listener accepted one connection
  only, so the probe used a dead port. The listener now stays up, and the control runs before and after. That run's
  output was replaced by the final run.
- A run of both modes at once overloaded the computer and hit the time limit. The final runs were one at a time.
- Windows and WSL2 addresses are replaced by placeholders in raw output.

## Concepts

- **Internal network:** a private virtual switch with no default route, so packets for other networks have nowhere to go.
- **Container DNS:** Docker's resolver at `127.0.0.11` turns container names into current addresses. On an internal
  network it doesn't answer outside names.
- **Forwarder:** a small `socat` container on both networks. It looks the app's name up again for every connection, so
  it survives the app being replaced.
