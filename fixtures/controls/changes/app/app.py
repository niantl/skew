"""Twelve legitimate changes. No order of steps shows a user anything wrong."""
from server import main

CUSTOMERS = "CREATE TABLE customers (id bigserial PRIMARY KEY, name text NOT NULL, email text NOT NULL)"
SMALL_CHANGE = ["ALTER TABLE customers ADD COLUMN source text"]
MARK_OLD = ["UPDATE customers SET source = 'before' WHERE source IS NULL"]


def customers(row="json_build_object('id', id, 'name', name, 'email', email)", more=None, touch=""):
    """The API that most controls start from."""
    return {
        "POST /customers": (
            201,
            f"INSERT INTO customers (name, email) VALUES (%(name)s, %(email)s) RETURNING {row}",
        ),
        "GET /customers/{id}": (200, f"SELECT {row} FROM customers WHERE id = %(id)s"),
        "PUT /customers/{id}/email": (
            200,
            f"UPDATE customers SET email = %(email)s{touch} WHERE id = %(id)s RETURNING {row}",
        ),
        **(more or {}),
    }


def steps(table=CUSTOMERS, expand=SMALL_CHANGE, backfill=MARK_OLD):
    return {"fresh-v1": [table], "fresh-v2": [table, *expand], "expand": expand, "backfill": backfill}


def listing(value, order):
    return {"GET /customers": (200, f"SELECT json_build_object('items', json_agg({value} ORDER BY {order})) FROM customers")}


def sync(old, new, value):
    """Fills the new column whenever V1 writes the old one."""
    return f"""
        CREATE FUNCTION sync() RETURNS trigger LANGUAGE plpgsql AS $$
        BEGIN NEW.{new} := {value}; RETURN NEW; END $$;
        CREATE TRIGGER sync BEFORE INSERT OR UPDATE OF {old} ON customers FOR EACH ROW EXECUTE FUNCTION sync()"""


ITEM = "json_build_object('id', id, 'name', name)"
UUIDS = CUSTOMERS.replace("bigserial PRIMARY KEY", "uuid PRIMARY KEY DEFAULT gen_random_uuid()")
TIMES = CUSTOMERS.replace("email text NOT NULL", "email text NOT NULL, changed timestamptz NOT NULL DEFAULT clock_timestamp()")
# With a time zone, as RFC 3339 wants it.
CHANGED = "json_build_object('id', id, 'name', name, 'email', email, 'changed', changed)"

# renamed-field: "name" becomes "full_name", in the database and in the answers.
RENAME = ["ALTER TABLE customers ADD COLUMN full_name text", sync("name", "full_name", "NEW.name")]

# decimal-notation: V2 stores the credit with two decimals.
CREDIT = CUSTOMERS.replace("email text NOT NULL", "email text NOT NULL, credit numeric(9,1) NOT NULL DEFAULT 12.5")
CREDIT_EXPAND = [
    "ALTER TABLE customers ADD COLUMN credit_exact numeric(9,2)",
    sync("credit", "credit_exact", "NEW.credit"),
]

# text-id: V2 sends the number of the account manager as text, under a new name.
MANAGER = CUSTOMERS.replace("email text NOT NULL", "email text NOT NULL, manager bigint NOT NULL DEFAULT 70")

# declared-rounding: V1 cuts the monthly share off, V2 rounds it.
YEARLY = CUSTOMERS.replace("email text NOT NULL", "email text NOT NULL, yearly int NOT NULL DEFAULT 200")


def share(function):
    return f"json_build_object('id', id, 'email', email, 'monthly', {function}(yearly / 12.0, 2))"


# batched-backfill: the e-mail address moves to "contact", in batches that skip what is done.
CONTACT = ["ALTER TABLE customers ADD COLUMN contact text", sync("email", "contact", "NEW.email")]
BATCHES = """
DO $$
DECLARE done int;
BEGIN
  LOOP
    UPDATE customers SET contact = email WHERE id IN
      (SELECT id FROM customers WHERE contact IS NULL ORDER BY id LIMIT 100);
    GET DIAGNOSTICS done = ROW_COUNT;
    EXIT WHEN done = 0;
  END LOOP;
END $$
"""
LOAD = {
    "POST /customers/bulk": (
        201,
        """WITH new AS (INSERT INTO customers (name, email)
           SELECT 'Bulk ' || n, 'bulk' || n || '@example.test' FROM generate_series(1, %(count)s) n RETURNING 1)
           SELECT json_build_object('created', count(*)) FROM new""",
    )
}

main(
    {
        "random-uuid": ({"v1": customers(), "v2": customers()}, steps(UUIDS)),
        "timestamps": (
            {v: customers(CHANGED, touch=", changed = clock_timestamp()") for v in ("v1", "v2")},
            steps(TIMES),
        ),
        "unordered-list": (
            {"v1": customers(more=listing(ITEM, "id")), "v2": customers(more=listing(ITEM, "name, id DESC"))},
            steps(),
        ),
        "new-field": (
            {
                "v1": customers(),
                "v2": customers("json_build_object('id', id, 'name', name, 'email', email, 'domain', split_part(email, '@', 2))"),
            },
            steps(),
        ),
        "renamed-field": (
            {
                "v1": customers(),
                "v2": customers("json_build_object('id', id, 'full_name', coalesce(full_name, name), 'email', email)"),
            },
            steps(expand=RENAME, backfill=["UPDATE customers SET full_name = name WHERE full_name IS NULL"]),
        ),
        "decimal-notation": (
            {
                "v1": customers("json_build_object('id', id, 'email', email, 'credit', credit)"),
                "v2": customers(
                    "json_build_object('id', id, 'email', email, 'credit', coalesce(credit_exact, credit)::numeric(9,2))"
                ),
            },
            steps(CREDIT, CREDIT_EXPAND, ["UPDATE customers SET credit_exact = credit WHERE credit_exact IS NULL"]),
        ),
        "text-id": (
            {
                "v1": customers("json_build_object('id', id, 'email', email, 'manager_id', manager)"),
                "v2": customers("json_build_object('id', id, 'email', email, 'manager', manager::text)"),
            },
            steps(MANAGER),
        ),
        "declared-rounding": ({"v1": customers(share("trunc")), "v2": customers(share("round"))}, steps(YEARLY)),
        "random-token": (
            {
                v: customers("json_build_object('id', id, 'email', email, 'token', md5(random()::text))")
                for v in ("v1", "v2")
            },
            steps(),
        ),
        "batched-backfill": (
            {
                "v1": customers(more=LOAD),
                "v2": customers("json_build_object('id', id, 'name', name, 'email', coalesce(contact, email))", LOAD),
            },
            steps(expand=CONTACT, backfill=[BATCHES]),
        ),
        "nullable-column": ({"v1": customers(), "v2": customers()}, steps()),
        "undefined-order": (
            {v: customers(more={**LOAD, **listing(ITEM, "random()")}) for v in ("v1", "v2")},
            steps(),
        ),
    }
)
