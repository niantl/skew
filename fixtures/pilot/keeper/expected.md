# Pilot: ridafkih/keeper.sh 2.34.13 to 2.34.14

**Provenance:** a real release of a real app, chosen by `bench/protocol/sample.md`. It is not a known defect. Written by Claude Code on 2026-12-25 after
reading the migrations and the code change, **before the first run**. The workload is not blind: it was written to touch what the migrations change.

Migrations 0120 to 0122 add a setting to every calendar that keeps meeting links private. Existing calendars get `true`. A new calendar has no value, and then
the setting follows "hide the description". 2.34.13 doesn't know the column, so calendars it creates after the migration have no value either.

## Expected

**No divergence.** A calendar that 2.34.13 creates after the migration behaves like a new calendar of 2.34.14. The reads should always match one of the versions alone
or 2.34.14 on migrated data. The field is missing in answers of 2.34.13; that is the announced change of the release.

A divergence here would be a surprise and must be checked by hand before anything is claimed.

## Changes to the app for the test

None. The published images run with settings from the environment. The calendars come from a small file server. Migrations run as their own step and not when the app
starts (`RUN_MIGRATIONS=false`, a setting of the app).
