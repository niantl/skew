import os
import sys
import time

import psycopg

step = sys.argv[1]
if step == "fail":
    sys.exit("this migration always fails")
if step == "hang":
    time.sleep(600)
sql = {"fresh": "CREATE TABLE items (id serial PRIMARY KEY)", "change": "ANALYZE items"}[step]
with psycopg.connect(os.environ["DATABASE_URL"], autocommit=True) as connection:
    connection.execute(sql)
