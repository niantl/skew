"""Five planted defects. "v2" and "backfill" are the faulty ones, "v2-fixed" and "backfill-fixed" are not."""
from server import main


def sync(table, old, new, value):
    """V1 doesn't know the new column, so a trigger fills it whenever V1 writes the old one."""
    return f"""
        CREATE FUNCTION sync() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN NEW.{new} := {value}; RETURN NEW; END $$;
        CREATE TRIGGER sync BEFORE INSERT OR UPDATE OF {old} ON {table} FOR EACH ROW EXECUTE FUNCTION sync()"""


# partial-dual-write: the e-mail address moves from "email" to "contact".
def emails(value, insert, update):
    row = f"json_build_object('id', id, 'name', name, 'email', {value})"
    return {
        "POST /customers": (201, f"INSERT INTO customers {insert} RETURNING {row}"),
        "GET /customers/{id}": (200, f"SELECT {row} FROM customers WHERE id = %(id)s"),
        "PUT /customers/{id}/email": (200, f"UPDATE customers SET {update} WHERE id = %(id)s RETURNING {row}"),
        "PUT /customers/{id}/name": (200, f"UPDATE customers SET name = %(name)s WHERE id = %(id)s RETURNING {row}"),
    }


BOTH = "(name, email, contact) VALUES (%(name)s, %(email)s, %(email)s)"
EMAIL_TABLE = "CREATE TABLE customers (id bigserial PRIMARY KEY, name text NOT NULL, email text NOT NULL)"
# Only a write of the old column alone comes from V1.
EMAIL_EXPAND = [
    "ALTER TABLE customers ADD COLUMN contact text",
    sync("customers", "email", "contact", "NEW.email"),
]
partial_dual_write = (
    {
        "v1": emails("email", "(name, email) VALUES (%(name)s, %(email)s)", "email = %(email)s"),
        "v2": emails("coalesce(contact, email)", BOTH, "contact = %(email)s"),
        "v2-fixed": emails("coalesce(contact, email)", BOTH, "contact = %(email)s, email = %(email)s"),
    },
    {
        "fresh-v1": [EMAIL_TABLE],
        "fresh-v2": [EMAIL_TABLE, *EMAIL_EXPAND],
        "expand": EMAIL_EXPAND,
        "backfill": ["UPDATE customers SET contact = email WHERE contact IS NULL"],
    },
)


# name-split: "name" becomes "first" and "rest".
def names(value, columns, values, update):
    row = f"json_build_object('id', id, 'name', {value}, 'city', city)"
    return {
        "POST /customers": (
            201,
            f"INSERT INTO customers (name, city{columns}) VALUES (%(name)s, %(city)s{values}) RETURNING {row}",
        ),
        "GET /customers/{id}": (200, f"SELECT {row} FROM customers WHERE id = %(id)s"),
        "PUT /customers/{id}/name": (
            200,
            f"UPDATE customers SET name = %(name)s{update} WHERE id = %(id)s RETURNING {row}",
        ),
        "PUT /customers/{id}/city": (200, f"UPDATE customers SET city = %(city)s WHERE id = %(id)s RETURNING {row}"),
    }


FIRST = "split_part({0}, ' ', 1)"
REST = "substr({0}, strpos({0}, ' ') + 1)"
NAME = "%(name)s::text"
NAME_TABLE = "CREATE TABLE customers (id bigserial PRIMARY KEY, name text NOT NULL, city text NOT NULL)"
NAME_EXPAND = [
    "ALTER TABLE customers ADD COLUMN first text, ADD COLUMN rest text",
    sync("customers", "name", "first", f"{FIRST.format('NEW.name')}; NEW.rest := {REST.format('NEW.name')}"),
]
new_name = f"{FIRST.format(NAME)}, {REST.format(NAME)}"
name_split = (
    {
        "v1": names("name", "", "", ""),
        "v2": names(
            "coalesce(first || ' ' || rest, name)",
            ", first, rest",
            f", {new_name}",
            f", first = {FIRST.format(NAME)}, rest = {REST.format(NAME)}",
        ),
    },
    {
        "fresh-v1": [NAME_TABLE],
        "fresh-v2": [NAME_TABLE, *NAME_EXPAND],
        "expand": NAME_EXPAND,
        "backfill": [
            "UPDATE customers SET first = split_part(name, ' ', 1), rest = split_part(name, ' ', 2) WHERE first IS NULL"
        ],
        "backfill-fixed": [
            f"UPDATE customers SET first = {FIRST.format('name')}, rest = {REST.format('name')} WHERE first IS NULL"
        ],
    },
)


# status-default: V1 leaves "status" empty for a pending order. V2 always stores a "state".
def states(value, columns, values, update):
    row = f"json_build_object('id', id, 'item', item, 'status', {value})"
    return {
        "POST /orders": (201, f"INSERT INTO orders (item{columns}) VALUES (%(item)s{values}) RETURNING {row}"),
        "GET /orders/{id}": (200, f"SELECT {row} FROM orders WHERE id = %(id)s"),
        "PUT /orders/{id}/status": (200, f"UPDATE orders SET {update} WHERE id = %(id)s RETURNING {row}"),
    }


STATE_TABLE = "CREATE TABLE orders (id bigserial PRIMARY KEY, item text NOT NULL, status text)"


def state_expand(default):
    return [
        f"ALTER TABLE orders ADD COLUMN state text NOT NULL DEFAULT '{default}'",
        """
        CREATE FUNCTION sync() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN NEW.state := NEW.status; RETURN NEW; END $$;
        CREATE TRIGGER sync BEFORE UPDATE OF status ON orders FOR EACH ROW EXECUTE FUNCTION sync()""",
    ]


status_default = (
    {
        "v1": states("coalesce(status, 'pending')", "", "", "status = %(status)s"),
        "v2": states("state", ", state", ", 'pending'", "status = %(status)s, state = %(status)s"),
    },
    {
        "fresh-v1": [STATE_TABLE],
        "fresh-v2": [STATE_TABLE, *state_expand("active")],
        "expand": state_expand("active"),
        "expand-fixed": state_expand("pending"),
        "backfill": ["UPDATE orders SET state = status WHERE status IS NOT NULL"],
    },
)


# late-backfill: both versions read "comment" first and "note" second. V1 writes "note", V2 writes "comment".
def comments(insert, update):
    row = "json_build_object('id', id, 'item', item, 'note', coalesce(comment, note))"
    return {
        "POST /orders": (201, f"INSERT INTO orders (item, {insert}) VALUES (%(item)s, %(note)s) RETURNING {row}"),
        "GET /orders/{id}": (200, f"SELECT {row} FROM orders WHERE id = %(id)s"),
        "PUT /orders/{id}/note": (200, f"UPDATE orders SET {update} WHERE id = %(id)s RETURNING {row}"),
        "PUT /orders/{id}/item": (200, f"UPDATE orders SET item = %(item)s WHERE id = %(id)s RETURNING {row}"),
    }


NOTE_TABLE = "CREATE TABLE orders (id bigserial PRIMARY KEY, item text NOT NULL, note text, comment text)"
NOTE_EXPAND = "CREATE INDEX orders_comment ON orders (comment)"
late_backfill = (
    {"v1": comments("note", "note = %(note)s, comment = NULL"), "v2": comments("comment", "comment = %(note)s")},
    {
        "fresh-v1": [NOTE_TABLE],
        "fresh-v2": [NOTE_TABLE, NOTE_EXPAND],
        "expand": [NOTE_EXPAND],
        "backfill": ["UPDATE orders SET comment = note"],
        "backfill-fixed": ["UPDATE orders SET comment = note WHERE comment IS NULL"],
    },
)


# price-units: V1 stores whole euros. The faulty V2 stores cents in the same column and marks the row.
def prices(value, columns, values, update):
    row = f"json_build_object('id', id, 'item', item, 'price', {value})"
    return {
        "POST /orders": (201, f"INSERT INTO orders (item, {columns}) VALUES (%(item)s, {values}) RETURNING {row}"),
        "GET /orders/{id}": (200, f"SELECT {row} FROM orders WHERE id = %(id)s"),
        "PUT /orders/{id}/price": (200, f"UPDATE orders SET {update} WHERE id = %(id)s RETURNING {row}"),
        "PUT /orders/{id}/item": (200, f"UPDATE orders SET item = %(item)s WHERE id = %(id)s RETURNING {row}"),
    }


PRICE = "%(price)s::int"
PRICE_TABLE = "CREATE TABLE orders (id bigserial PRIMARY KEY, item text NOT NULL, price int NOT NULL)"
PRICE_EXPAND = "ALTER TABLE orders ADD COLUMN unit text"
CENTS_EXPAND = ["ALTER TABLE orders ADD COLUMN cents int", sync("orders", "price", "cents", "NEW.price * 100")]
price_units = (
    {
        "v1": prices("price", "price", PRICE, f"price = {PRICE}"),
        "v2": prices(
            "CASE WHEN unit = 'cent' THEN price / 100 ELSE price END",
            "price, unit",
            f"{PRICE} * 100, 'cent'",
            f"price = {PRICE} * 100, unit = 'cent'",
        ),
        "v2-fixed": prices(
            "coalesce(cents / 100, price)",
            "price, cents",
            f"{PRICE}, {PRICE} * 100",
            f"price = {PRICE}, cents = {PRICE} * 100",
        ),
    },
    {
        "fresh-v1": [PRICE_TABLE],
        "fresh-v2": [PRICE_TABLE, PRICE_EXPAND],
        "fresh-v2-fixed": [PRICE_TABLE, *CENTS_EXPAND],
        "expand": [PRICE_EXPAND],
        "expand-fixed": CENTS_EXPAND,
        "backfill": ["UPDATE orders SET price = price * 100, unit = 'cent' WHERE unit IS NULL"],
        "backfill-fixed": ["UPDATE orders SET cents = price * 100 WHERE cents IS NULL"],
    },
)

main(
    {
        "partial-dual-write": partial_dual_write,
        "name-split": name_split,
        "status-default": status_default,
        "late-backfill": late_backfill,
        "price-units": price_units,
    }
)
