# Limitations

Limits of the approach itself are in section 33 of the plan.

Known after P0:

- **IPv6 isolation and macOS are NOT VERIFIED.**
- **Native Linux is partially verified.** The [CI workflow on GitHub](https://github.com/niantl/skew/actions/runs/52493292468) passed on Ubuntu 24.04 on 2026-12-29, with the
  demonstration. The full Docker suite and the separate network experiments ran only in WSL2 with Docker Desktop.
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

Known after P6:

- Containers are reused only for services that are marked read-only. For other apps a schedule takes about 20 to 45 s.
- A delay that is the same in every rerun, such as a background job, can look like a divergence (seen with keeper.sh).
- An intended difference between existing and new data is reported as a divergence until a rule allows it.
- The factors of a divergence hold for one schedule of one scenario. Only one change at a time is tried, so two changes that
  each remove it alone are both reported, but a cause that needs two changes at once is not found.
- Only the first 5 failures of a check get their factors, and at most 3 new positions of each transition are run. The report
  says what was not tested.
- The probe check compares the tables right after the answer. A change that an app makes later is missed.
- Database rows are shown, not judged, and at most 1,000 rows of each table are read.

- A migration that fails only after traffic is reported as a divergence if it fails again in 3 of 3 reruns (ADR 013).
- Rules are checked against small examples and generated data, not yet against real apps.
- `skew plan` estimates its time from measurements on one laptop.
