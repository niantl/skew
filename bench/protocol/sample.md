# Sample of real migrations (P9-T3)

Drawn by `selection.md` from `frame.csv` on 2026-12-25 by Claude Code, before any of these apps was run. The newest migration of each of the first 30 usable apps.

**Relevant: 5 of 30.** 95% interval (Wilson) 7% to 34%.

| Position | Repository | Newest migration | Relevant |
|---|---|---|---|
| 2 | lmmendes/attic | `backend/migrations/000035_zero_asset_quantity.up.sql` | no: widens a check |
| 3 | itsmylife44/cliproxyapi-dashboard | `dashboard/prisma/migrations/20261203000002_custom_provider_auto_discover/migration.sql` | no: new column |
| 8 | veriteknik/pluggedin-app | `drizzle/0105_waitlist.sql` | no: new table |
| 9 | shopnex-ai/shopnex | `modules/db/migrations/0064_address_suggestions.sql` | no: new table |
| 10 | pr-pm/prpm | `packages/registry/migrations/068_add_snippet_subtype.sql` | no: widens a check |
| 17 | ridafkih/keeper.sh | `packages/database/drizzle/0122_meeting_links_default_on.sql` | yes. Backfills a setting for every calendar; the old version still creates calendars, without the setting (corrected on 2026-12-25 after reading the code: the column itself is new in the same release) |
| 20 | tracecathq/tracecat | `alembic/versions/d7e2b9a4f1c8_add_workspace_slack_udf_channel_bot_id.py` | no: new nullable column |
| 21 | alfredfrancis/ai-chatbot-framework | `backend/acf/migrations/versions/0016_home.py` | no: new tables |
| 22 | gesta-run/subpool | `migrations/027_default_model.sql` | no: new columns |
| 25 | urlaubsverwaltung/urlaubsverwaltung | `src/main/resources/dbchangelogs/changelog-6.30.0-add-tenant-id-indexes.xml` | no: indexes |
| 27 | ai-forever/giga_agent | `backend/giga_agent/models/migrations/2026_07_15_1600-0db16d763b28_backfill_all_members_group.py` | yes. Backfills a group and its members from users, which the old version also creates (it did this at startup) |
| 28 | jupyter-naas/abi | `libs/naas-abi/naas_abi/apps/nexus/apps/api/migrations/0091_ontology_versions.sql` | no: new tables |
| 30 | linagora/openrag | `openrag/services/persistence/migrations/alembic/versions/7a1c3e5b9d20_add_retired_admin_tokens.py` | no: new table and column |
| 34 | zaylora/video-canvas | `backend/migrations/0097_users_locale.sql` | no: new column |
| 36 | nclamvn/viet-erp | `apps/HRM/prisma/migrations/20260305030106_add_kpi_publish_action/migration.sql` | no: new enum value |
| 37 | community-vyprojects/vymanager | `frontend/prisma/migrations/20261222120000_add_api_certificate_pins/migration.sql` | no: new table |
| 45 | team-commonly/commonly | `backend/config/migrations/0048_agent_reviews.sql` | no: new table |
| 48 | xca-sh/xcash | `xcash/core/migrations/0009_systemsettings_scan_interval.py` | no: new columns |
| 51 | picpeak/picpeak | `backend/migrations/core/411_print_lab_tracking_and_events.js` | no: new tables |
| 53 | kolapsis/ackify | `backend/migrations/0021_normalize_signer_emails.up.sql` | yes. Lower-cases emails that the old version still stores as typed, and adds a unique index on them |
| 55 | ctrlplanedev/ctrlplane | `packages/db/drizzle/0196_violet_green_goblin.sql` | no: new enum value |
| 57 | thomasunise/argus | `alembic/versions/20261117_09a1b2c3d4e5_enterprise_readiness_phase2.py` | no: new columns and table |
| 58 | noel-mugisha/identity-provider | `src/main/resources/db/migration/V2__add_mfa_support.sql` | no: new columns and table |
| 60 | stepll2026/onticards | `OntiCards_Api/migrations/versions/0001_baseline.py` | no: empty |
| 63 | gatyushaopensourceteam/gatyusha | `pihost/migrations/0132_activity_queue.sql` | yes. A trigger copies events written by both versions into a new queue, and ids come from a new function |
| 64 | dpro-at/tel-agent | `alembic/versions/2026_09_13_0900-6b2e9d4f1a73_backfill_app_installs.py` | yes. Creates rows from the workspaces and channels that both versions write; the new version refuses without them |
| 70 | digi-uw/openelis-global-2 | `src/main/resources/liquibase/3.6.x.x/073-distribution-lists.xml` | no: new tables |
| 77 | opensuse/osem | `db/migrate/20241121114727_change_comment_subject_limit.rb` | no: text limit |
| 78 | spree/spree | `spree/core/db/migrate/20261225120001_add_store_to_spree_oauth_grants_and_tokens.rb` | no: new nullable columns |
| 80 | hydra-billing/homs | `db/migrate/20220512040821_add_directory_to_user.rb` | no: new column |

**Pilot** (the first 3 relevant ones): ridafkih/keeper.sh, ai-forever/giga_agent, kolapsis/ackify.

## Excluded before position 80 (rule 3)

| Position | Repository | Reason |
|---|---|---|
| 1 | centrifugal/phpcent | library, tool, template or service without its own PostgreSQL migrations |
| 4 | shukiv/jabali-panel | its migrations are for MySQL |
| 5 | dzungtran/echo-rest-api | library, tool, template or service without its own PostgreSQL migrations |
| 6 | cneuralnetwork/kharcha | library, tool, template or service without its own PostgreSQL migrations |
| 7 | osmantic/ods | library, tool, template or service without its own PostgreSQL migrations |
| 11 | finaldie/auto-news | library, tool, template or service without its own PostgreSQL migrations |
| 12 | quelmap-inc/quelmap | library, tool, template or service without its own PostgreSQL migrations |
| 13 | tinyfish-io/bigset-oss | library, tool, template or service without its own PostgreSQL migrations |
| 14 | yjl9903/animegarden | Compose starts only the database and Redis |
| 15 | tarsil/saffier | library, tool, template or service without its own PostgreSQL migrations |
| 16 | karnerth/mermerd | library, tool, template or service without its own PostgreSQL migrations |
| 18 | muni-town/roomy | library, tool, template or service without its own PostgreSQL migrations |
| 19 | ai-secure/decodingtrust-agent-platform | library, tool, template or service without its own PostgreSQL migrations |
| 23 | apache/gravitino | Compose starts only test dependencies, not the server |
| 24 | dymmond/edgy | library, tool, template or service without its own PostgreSQL migrations |
| 26 | templatus/templatus-hotwire | library, tool, template or service without its own PostgreSQL migrations |
| 29 | hasura/graphql-engine | library, tool, template or service without its own PostgreSQL migrations |
| 31 | rhoboro/async-fastapi-sqlalchemy | library, tool, template or service without its own PostgreSQL migrations |
| 32 | betterstack-community/betternews-hono-tanstack | library, tool, template or service without its own PostgreSQL migrations |
| 33 | liblaber/ai | library, tool, template or service without its own PostgreSQL migrations |
| 35 | nimblehq/rails-templates | library, tool, template or service without its own PostgreSQL migrations |
| 38 | adonisjs/lucid | library, tool, template or service without its own PostgreSQL migrations |
| 39 | miantiao-me/ssh-ai-chat | library, tool, template or service without its own PostgreSQL migrations |
| 40 | pawurb/rails-pg-extras | library, tool, template or service without its own PostgreSQL migrations |
| 41 | supallm/supallm | library, tool, template or service without its own PostgreSQL migrations |
| 42 | code-100-precent/lingecho-app | its newest migration is for MySQL |
| 43 | sajjadium/ctf-archives | library, tool, template or service without its own PostgreSQL migrations |
| 44 | alisharify7/preconfigured-docker-compose | library, tool, template or service without its own PostgreSQL migrations |
| 46 | cybertec-postgresql/pg_hardstorage | library, tool, template or service without its own PostgreSQL migrations |
| 47 | julien-r44/verrou | library, tool, template or service without its own PostgreSQL migrations |
| 49 | simplyblock/vela | library, tool, template or service without its own PostgreSQL migrations |
| 50 | dymmond/ravyn | library, tool, template or service without its own PostgreSQL migrations |
| 52 | andreax79/airflow-code-editor | library, tool, template or service without its own PostgreSQL migrations |
| 54 | btw-so/btw | no migrations found |
| 56 | cedarjs/cedar | library, tool, template or service without its own PostgreSQL migrations |
| 59 | backenly/backenly | no ordinary sequence of app migrations found |
| 61 | kanmu/dgw | library, tool, template or service without its own PostgreSQL migrations |
| 62 | batiste/django-page-cms | library, tool, template or service without its own PostgreSQL migrations |
| 65 | efforg/action-center-platform | no Compose file for the app; HTML pages, not JSON |
| 66 | sunnev/openregex | library, tool, template or service without its own PostgreSQL migrations |
| 67 | deeppavlov/chatsky | library, tool, template or service without its own PostgreSQL migrations |
| 68 | bakrianoo/fastapi-ignite | library, tool, template or service without its own PostgreSQL migrations |
| 69 | agiflow/aicode-toolkit | library, tool, template or service without its own PostgreSQL migrations |
| 71 | streamerhelper/web-server | Compose starts only the dependencies |
| 72 | docs-plus/docs.plus | needs a second stack (Supabase) that its Compose file does not start |
| 73 | demondamon/agenticx | Compose starts only the dependencies |
| 74 | pawurb/ruby-pg-extras | library, tool, template or service without its own PostgreSQL migrations |
| 75 | zws-im/zws | Compose starts only the database and Redis |
| 76 | bugsnag/bugsnag-ruby | library, tool, template or service without its own PostgreSQL migrations |
| 79 | digitranslab/allama | library, tool, template or service without its own PostgreSQL migrations |

## Limits

- Usability was judged from Compose files, READMEs and releases. None of the 30 was started for it, so some may turn out not to be usable.
- "Newest" is the last by number or date in the file name, or the last added by commit where names are random.
- An early version of `bench/facts.py` missed seven folders with unusual names (18, 23, 25, 42, 58, 59, 70). They were checked by hand up to position 86.
- New enum values (36, 55) can break an old client that reads them. By the letter of rule 4 they are not relevant, so the number may be too low.
- GitHub returns at most 1,000 files per search, so the frame is incomplete. The population is filtered (open source, Compose, 100 stars) and cannot show how common such migrations are in industry.
- One assistant classified everything. Nobody has checked it.

## Held-out set

Incomplete. gatyushaopensourceteam/gatyusha (63) and dpro-at/tel-agent (64) are the next relevant ones. The other 8 have not been drawn. Checkpoint B does not need them; P14 does.
