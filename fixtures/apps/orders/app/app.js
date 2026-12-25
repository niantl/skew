// V1 calls the free text of an order "note". V2 stores it as "comment", writes both columns and reads the new one.
// Usage: node app.js serve v1|v2, or node app.js migrate <step>
const http = require("node:http");
const { Client } = require("pg");

const row = (text) =>
  `json_build_object('id', id, 'item', item, 'quantity', quantity, 'paid', paid, 'note', ${text})`;

// Each route: status, SQL with one JSON result, and the names of its parameters.
const routes = (text, set, columns, values) => ({
  "POST /orders/bulk": [201, `WITH new AS (INSERT INTO orders (item, quantity, note)
    SELECT 'bulk-' || n, n, 'bulk note ' || n FROM generate_series(1, $1::int) n RETURNING 1)
    SELECT json_build_object('created', count(*)) AS body FROM new`, ["count"]],
  "POST /orders": [201, `INSERT INTO orders (item, quantity, ${columns}) VALUES ($1, $2, ${values}) RETURNING ${row(text)} AS body`,
    ["item", "quantity", "note"]],
  "GET /orders/{id}": [200, `SELECT ${row(text)} AS body FROM orders WHERE id = $1`, ["id"]],
  "PUT /orders/{id}/note": [200, `UPDATE orders SET ${set} WHERE id = $1 RETURNING ${row(text)} AS body`, ["id", "note"]],
  "POST /orders/{id}/payment": [200, `UPDATE orders SET paid = true WHERE id = $1 RETURNING ${row(text)} AS body`, ["id"]],
  "GET /items/{item}": [200, `SELECT coalesce(json_agg(${row(text)} ORDER BY id), '[]') AS body FROM orders WHERE item = $1`, ["item"]],
});
const versions = {
  v1: routes("note", "note = $2::text", "note", "$3::text"),
  v2: routes("coalesce(comment, note)", "note = $2::text, comment = $2::text", "note, comment", "$3::text, $3::text"),
};

const TABLE = `CREATE TABLE orders (id bigserial PRIMARY KEY, item text NOT NULL, quantity int NOT NULL,
  paid boolean NOT NULL DEFAULT false, note text NOT NULL)`;
const EXPAND = "ALTER TABLE orders ADD COLUMN comment text";
// V1 doesn't know the new column, so the database keeps it up to date.
const SYNC = `CREATE FUNCTION copy_note() RETURNS trigger LANGUAGE plpgsql AS $$
  BEGIN NEW.comment := NEW.note; RETURN NEW; END $$;
  CREATE TRIGGER copy_note BEFORE INSERT OR UPDATE OF note ON orders FOR EACH ROW EXECUTE FUNCTION copy_note()`;
const steps = {
  "fresh-v1": [TABLE],
  "fresh-v2": [TABLE, EXPAND, SYNC],
  expand: [EXPAND, SYNC],
  backfill: ["UPDATE orders SET comment = note WHERE comment IS NULL"],
};

async function withDatabase(work) {
  const client = new Client({ connectionString: process.env.DATABASE_URL, connectionTimeoutMillis: 5000 });
  await client.connect();
  try {
    return await work(client);
  } finally {
    await client.end();
  }
}

async function answer(table, request) {
  if (request.url === "/health") return [200, { status: "ok" }];
  let text = "";
  for await (const part of request) text += part;
  for (const [route, [status, sql, names]] of Object.entries(table)) {
    const [method, path] = route.split(" ");
    const match = new RegExp(`^${path.replace(/{(\w+)}/g, "(?<$1>[^/]+)")}$`).exec(request.url);
    if (!match || method !== request.method) continue;
    const values = { ...JSON.parse(text || "{}"), ...match.groups };
    const result = await withDatabase((c) => c.query(sql, names.map((n) => values[n])));
    if (result.rows.length) return [status, result.rows[0].body];
  }
  return [404, { error: "not found" }];
}

const [mode, name] = process.argv.slice(2);
if (mode === "migrate") {
  withDatabase(async (c) => {
    await c.query("BEGIN");
    for (const statement of steps[name]) await c.query(statement);
    await c.query("COMMIT");
  }).catch((error) => {
    console.error(error.message);
    process.exit(1);
  });
} else {
  http
    .createServer((request, response) =>
      answer(versions[name], request)
        .catch((error) => [500, { error: error.code ?? error.name }])
        .then(([status, body]) => {
          response.writeHead(status, { "Content-Type": "application/json", Connection: "close" });
          response.end(JSON.stringify(body));
        }),
    )
    .listen(8080, "0.0.0.0");
}
