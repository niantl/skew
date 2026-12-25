import os
import sys

import psycopg

STEPS = {
    "fresh": "CREATE TABLE notes (id bigserial PRIMARY KEY, text text NOT NULL, views int NOT NULL DEFAULT 0)",
    "add-index": "CREATE INDEX notes_text ON notes (text)",
}

with psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5) as connection:
    connection.execute(STEPS[sys.argv[1]])
