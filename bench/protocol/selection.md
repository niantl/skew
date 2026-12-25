# How real migrations are selected, version 1

Part of `protocol-v1`. No repository had been searched or opened for this purpose when it was written.

1. **Sampling frame.** Public GitHub repositories that match all of these on the day of the search: at least 100 stars; a commit
   in the last 24 months; an open-source licence; main language Python, JavaScript, TypeScript, Go, Ruby, Java or PHP; a Compose
   file in the repository that uses a `postgres` image; a folder of database migrations. The queries, date and complete result are saved.
2. **Order.** Repositories are sorted by the SHA-256 of `skew-protocol-v1:20261225:<owner>/<name>` in lowercase. They are
   examined in that order. No one may skip one without writing down which rule excluded it.
3. **An app is usable** if it has an HTTP API that returns JSON, starts from its Compose setup, has at least two versions that can
   still be built or downloaded, and allows login by script or needs none. Checking takes at most 60 minutes for each app.
4. **A migration is relevant** if all of these hold: old and new app versions run at the same time during a normal rolling
   deployment; it adds, moves, splits, merges or converts data that both versions read or write through the API; it runs in
   sequential steps. Adding an index, or a column no old version touches, isn't relevant.
5. **Sample for threshold 8.** The first 30 migrations found by taking the newest migration of each usable app, in the order of
   rule 2. The number of relevant ones is reported out of 30.
6. **Pilot set.** The first 3 relevant migrations from different apps.
7. **Held-out set.** The next 10 relevant migrations from different apps. Only repository name, commit and migration file name are
   recorded. Nobody opens them before P14.
8. **Too few.** If the frame ends early, the numbers found are reported as they are. The criteria aren't relaxed.
9. **Historical defects** come from public issues or postmortems. A case is suitable by the definition in protocol 23.2. The search
   terms, dates and time spent are logged.
