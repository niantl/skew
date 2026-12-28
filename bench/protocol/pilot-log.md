# Pilot log (P9-T5)

Work was done by Claude Code. Times are clock times and include waiting for other measurements on the same computer.

| App | From | To | What |
|---|---|---|---|
| ackify | 21:02 | 21:07 | Read the change, wrote images, login and scenario |
| keeper.sh | 21:07 | 21:08 | Read the change, wrote services, calendar files, login and scenario |
| giga_agent | 21:08 | 21:08 | **Not integrated.** Read only, never started |

**giga_agent, blocker:** the backend needs a second PostgreSQL database, Redis, Qdrant and the Docker socket. Its Compose file limits one instance to 4 GB. Two instances must run at
the same time, and this computer gives Docker 3.8 GB. Skew also refuses the Docker socket. On a computer with 16 GB it might work without the sandbox feature; nobody
has tried, so there is no estimate in hours that could be relied on.
| ackify | 21:38 | | First run |
| ackify | | 21:46 | Signing key, CSRF answer, 10 rules for times and random values |
| keeper.sh | 21:52 | | First run |
| keeper.sh | | 22:12 | Includes a 1 GB download per image; 18 rules. One false positive: a background job fills in fields, and a rollout step gives it time |
| keeper.sh | 12:36 | 12:43 | Full run read: 42 of 42 valid, 2 confirmed divergences, which the app intends |
