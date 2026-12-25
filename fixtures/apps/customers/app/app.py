"""V1 keeps the address as text. V2 keeps it as JSONB, writes both columns and reads the new one."""
from server import main

V1 = "json_build_object('id', id, 'name', name, 'address', address)"
V2 = "json_build_object('id', id, 'name', name, 'address', coalesce(address_json->>'line', address))"
JSON = "jsonb_build_object('line', %(address)s::text)"


def routes(row, columns="", values="", update=""):
    return {
        "POST /customers/bulk": (
            201,
            f"""WITH new AS (INSERT INTO customers (name, address)
                SELECT 'Bulk ' || n, n || ' Bulk Lane' FROM generate_series(1, %(count)s) n RETURNING 1)
                SELECT json_build_object('created', count(*)) FROM new""",
        ),
        "POST /customers": (
            201,
            f"INSERT INTO customers (name, address{columns}) VALUES (%(name)s, %(address)s{values}) RETURNING {row}",
        ),
        "GET /customers/{id}": (200, f"SELECT {row} FROM customers WHERE id = %(id)s"),
        "PUT /customers/{id}/address": (
            200,
            f"UPDATE customers SET address = %(address)s{update} WHERE id = %(id)s RETURNING {row}",
        ),
        "PUT /customers/{id}/name": (200, f"UPDATE customers SET name = %(name)s WHERE id = %(id)s RETURNING {row}"),
        "GET /named/{name}": (
            200,
            f"SELECT coalesce(json_agg({row} ORDER BY id), '[]') FROM customers WHERE name = %(name)s",
        ),
    }


TABLE = "CREATE TABLE customers (id bigserial PRIMARY KEY, name text NOT NULL, address text NOT NULL)"
EXPAND = "ALTER TABLE customers ADD COLUMN address_json jsonb"
# V1 doesn't know the new column, so the database keeps it up to date.
SYNC = """
CREATE FUNCTION copy_address() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  NEW.address_json := jsonb_build_object('line', NEW.address);
  RETURN NEW;
END $$;
CREATE TRIGGER copy_address BEFORE INSERT OR UPDATE OF address ON customers
  FOR EACH ROW EXECUTE FUNCTION copy_address()
"""

main(
    {"v1": routes(V1), "v2": routes(V2, ", address_json", f", {JSON}", f", address_json = {JSON}")},
    {
        "fresh-v1": [TABLE],
        "fresh-v2": [TABLE, EXPAND, SYNC],
        "expand": [EXPAND, SYNC],
        "backfill": [
            "UPDATE customers SET address_json = jsonb_build_object('line', address) WHERE address_json IS NULL"
        ],
    },
)
