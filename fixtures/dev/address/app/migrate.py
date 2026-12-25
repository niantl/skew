import os
import sys

import psycopg

V1 = "CREATE TABLE customers (id bigserial PRIMARY KEY, name text NOT NULL, address text NOT NULL)"
EXPAND = "ALTER TABLE customers ADD COLUMN address_json jsonb"
COPY_ON_WRITE = """
CREATE FUNCTION copy_address() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW.address_json := jsonb_build_object('line', NEW.address);
  RETURN NEW;
END $$;
CREATE TRIGGER copy_address BEFORE INSERT OR UPDATE OF address ON customers
  FOR EACH ROW EXECUTE FUNCTION copy_address()
"""
STEPS = {
    "fresh-v1": [V1],
    "fresh-v2": [V1, EXPAND],
    "expand": [EXPAND],
    "expand-and-sync": [EXPAND, COPY_ON_WRITE],
    "backfill": [
        "UPDATE customers SET address_json = jsonb_build_object('line', address) WHERE address_json IS NULL"
    ],
}

with psycopg.connect(os.environ["DATABASE_URL"], connect_timeout=5) as connection:
    for statement in STEPS[sys.argv[1]]:
        connection.execute(statement)
