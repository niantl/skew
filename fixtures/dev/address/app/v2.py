"""V2 writes both columns and reads the JSONB one. Rows that were never converted fall back to the text."""
from server import serve

ADDRESS = "coalesce(address_json->>'line', address)"
JSON = "jsonb_build_object('line', %(address)s::text)"

serve(
    insert=f"INSERT INTO customers (name, address, address_json) VALUES (%(name)s, %(address)s, {JSON})"
    f" RETURNING id, name, {ADDRESS}",
    update=f"UPDATE customers SET address = %(address)s, address_json = {JSON} WHERE id = %(id)s"
    f" RETURNING id, name, {ADDRESS}",
    select=f"SELECT id, name, {ADDRESS} FROM customers WHERE id = %(id)s",
)
