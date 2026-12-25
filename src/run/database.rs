//! Databases in the run's own PostgreSQL. There is no way to name any other server.

use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::time::{Duration, Instant};

use postgres::error::SqlState;
use postgres::fallible_iterator::FallibleIterator;
use postgres::{Client, Config, NoTls};
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::journal::{Journal, Resource};
use super::session::Session;
use super::{Failure, HarnessError, RunIdentity};
use crate::explore::Tables;
use crate::scenario::Version;

const START_LIMIT: Duration = Duration::from_secs(90);
/// PostgreSQL waits 5 s for other sessions to leave a template, so this must be well above that.
const STATEMENT_LIMIT: Duration = Duration::from_secs(60);

/// How to reach the run's server: through the forwarder from here, by name from the run's network.
#[derive(Clone)]
pub(super) struct Server {
    pub container: String,
    pub host: String,
    pub port: u16,
    pub admin_password: String,
    pub app_password: String,
}

#[derive(Debug)]
pub struct DatabaseHandle {
    name: String,
    url: String,
}

impl DatabaseHandle {
    pub fn name(&self) -> &str {
        &self.name
    }

    /// For apps, inside the run's network.
    pub(super) fn url(&self) -> &str {
        &self.url
    }
}

/// A database with a version's empty schema. Nothing can connect to it any more.
#[derive(Debug)]
pub struct Template(DatabaseHandle);

/// Equal when every user table holds the same rows, in any physical order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprint(String);

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

pub struct Databases {
    admin: Client,
    server: Server,
    identity: RunIdentity,
    journal: Rc<RefCell<Journal>>,
}

impl Server {
    // shortcut: a server that stops answering without closing the connection is only noticed by TCP;
    // run queries on a thread with its own limit if that ever happens.
    fn connect(&self, database: &str) -> Result<Client, postgres::Error> {
        Config::new()
            .host("127.0.0.1")
            .port(self.port)
            .user("postgres")
            .password(&self.admin_password)
            .dbname(database)
            .connect_timeout(Duration::from_secs(5))
            .tcp_user_timeout(STATEMENT_LIMIT)
            .options(&format!(
                "-c statement_timeout={}",
                STATEMENT_LIMIT.as_millis()
            ))
            .connect(NoTls)
    }

    fn open(&self, stage: &'static str, database: &str) -> Result<Client, HarnessError> {
        self.connect(database)
            .map_err(|e| sql_error(stage, database, e))
    }

    /// Waits for the server, then sets up the role that apps use.
    pub fn prepare(&self) -> Result<(), HarnessError> {
        let stage = "starting PostgreSQL";
        let start = Instant::now();
        let mut admin = loop {
            match self.connect("postgres") {
                Ok(client) => break client,
                Err(e) if start.elapsed() > START_LIMIT => {
                    return Err(sql_error(stage, &self.container, e));
                }
                Err(_) => std::thread::sleep(Duration::from_millis(100)),
            }
        };
        // The password is hexadecimal, so it needs no quoting.
        let role = format!("CREATE ROLE app LOGIN PASSWORD '{}'", self.app_password);
        for sql in [
            role.as_str(),
            // Every role may connect to every database until this is taken from PUBLIC.
            "REVOKE CONNECT ON DATABASE postgres FROM PUBLIC",
            "REVOKE CONNECT ON DATABASE template1 FROM PUBLIC",
        ] {
            admin
                .batch_execute(sql)
                .map_err(|e| sql_error(stage, &self.container, e))?;
        }
        Ok(())
    }
}

impl Databases {
    pub(super) fn connect(
        server: &Server,
        identity: &RunIdentity,
        journal: Rc<RefCell<Journal>>,
    ) -> Result<Databases, HarnessError> {
        Ok(Databases {
            admin: server.open("connecting to PostgreSQL", "postgres")?,
            server: server.clone(),
            identity: identity.clone(),
            journal,
        })
    }

    /// Creates a database with the version's schema, by running the scenario's own schema command.
    pub fn build_template(
        &mut self,
        s: &mut Session,
        v: Version,
    ) -> Result<Template, HarnessError> {
        let stage = "building a template";
        let db = self.create_empty()?;
        let schema = s.scenario().schema.get(v).clone();
        let output = s.run_command(&schema.service, &schema.command, &db)?;
        if output.code != Some(0) {
            let detail = format!("the {v} schema command failed: {}", output.stderr.trim());
            return Err(HarnessError::failed(stage, db.name, detail));
        }
        // Apps own the database, so without this they could still connect to it and change it.
        self.execute(
            stage,
            &db.name,
            &format!("ALTER DATABASE {} ALLOW_CONNECTIONS false", db.name),
        )?;
        Ok(Template(db))
    }

    pub fn clone_from(&mut self, t: &Template) -> Result<DatabaseHandle, HarnessError> {
        self.create(Some(&t.0.name))
    }

    pub(super) fn create_empty(&mut self) -> Result<DatabaseHandle, HarnessError> {
        self.create(None)
    }

    fn create(&mut self, template: Option<&str>) -> Result<DatabaseHandle, HarnessError> {
        let stage = "creating a database";
        let random = super::random_hex(4).map_err(|e| HarnessError::failed(stage, "name", e))?;
        // Only hexadecimal digits and '_', so the name needs no quoting.
        let name = format!("skew_{}_{random}", self.identity.id);
        let resource = self.resource(&name);
        self.record(|j| j.intend(&resource))?;
        let template = template
            .map(|t| format!(" TEMPLATE {t}"))
            .unwrap_or_default();
        // A clone takes over neither the owner, nor the revoked right, nor the comment.
        for sql in [
            format!("CREATE DATABASE {name} OWNER app{template}"),
            format!("REVOKE CONNECT ON DATABASE {name} FROM PUBLIC"),
            format!("COMMENT ON DATABASE {name} IS '{}'", self.identity.token),
        ] {
            self.execute(stage, &name, &sql)?;
        }
        self.record(|j| j.created(&resource))?;
        let Server {
            host, app_password, ..
        } = &self.server;
        let url = format!("postgresql://app:{app_password}@{host}:5432/{name}");
        Ok(DatabaseHandle { name, url })
    }

    pub fn fingerprint(&mut self, db: &DatabaseHandle) -> Result<Fingerprint, HarnessError> {
        let stage = "fingerprinting";
        let fail = |e| sql_error(stage, &db.name, e);
        let mut client = self.server.open(stage, &db.name)?;
        let tables = client
            .query(
                "SELECT format('%I.%I', schemaname, tablename) FROM pg_tables
                 WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1",
                &[],
            )
            .map_err(fail)?;
        let mut hash = Sha256::new();
        // Lengths keep neighbouring values apart: "ab", "c" must differ from "a", "bc".
        let mut add = |text: &str| {
            hash.update((text.len() as u64).to_le_bytes());
            hash.update(text);
        };
        for table in &tables {
            let table: &str = table.get(0);
            add(table);
            let sql = format!("SELECT t::text FROM {table} t ORDER BY t::text COLLATE \"C\"");
            let mut rows = client
                .query_raw(&sql, std::iter::empty::<&str>())
                .map_err(fail)?;
            let mut count = 0u64;
            while let Some(row) = rows.next().map_err(fail)? {
                add(row.get(0));
                count += 1;
            }
            add(&count.to_string());
        }
        client.close().map_err(fail)?;
        Ok(Fingerprint(
            hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
        ))
    }

    /// The rows that a query returns, at most this many. It runs as the app's role and can't write.
    pub fn read_rows(
        &self,
        db: &DatabaseHandle,
        sql: &str,
        most: usize,
        limit: Duration,
    ) -> Result<Vec<Value>, String> {
        let text = |e: postgres::Error| match e.as_db_error() {
            Some(e) => e.message().to_string(),
            None => e.to_string(),
        };
        let mut client = self.server.connect(&db.name).map_err(text)?;
        let mut t = client
            .build_transaction()
            .read_only(true)
            .start()
            .map_err(text)?;
        let limit = limit.as_millis();
        t.batch_execute(&format!(
            "SET LOCAL statement_timeout = {limit}; SET LOCAL ROLE app"
        ))
        .map_err(text)?;
        // The line break ends a comment on the query's last line.
        let sql = sql.trim().trim_end_matches(';');
        let sql = format!("SELECT to_jsonb(q)::text FROM (\n{sql}\n) q LIMIT {most}");
        let rows = t.query(&sql, &[]).map_err(text)?;
        rows.iter()
            .map(|r| serde_json::from_str(r.get(0)).map_err(|e| e.to_string()))
            .collect()
    }

    /// The first rows of every table.
    pub fn tables(&self, db: &DatabaseHandle) -> Result<Tables, String> {
        const MOST: usize = 1_000; // shortcut: later rows are not compared; raise it if a workload needs more
        let names = "SELECT format('%I.%I', schemaname, tablename) AS name FROM pg_tables
                     WHERE schemaname NOT IN ('pg_catalog', 'information_schema') ORDER BY 1";
        let mut tables = Tables::new();
        for name in self.read_rows(db, names, MOST, STATEMENT_LIMIT)? {
            let name = name["name"].as_str().unwrap_or_default();
            let sql = format!("SELECT * FROM {name} t ORDER BY t::text");
            tables.insert(
                name.into(),
                self.read_rows(db, &sql, MOST, STATEMENT_LIMIT)?,
            );
        }
        Ok(tables)
    }

    /// Changes when a table, column, index, constraint, trigger or function does.
    pub fn schema_fingerprint(&mut self, db: &DatabaseHandle) -> Result<Fingerprint, HarnessError> {
        let stage = "fingerprinting the schema";
        let fail = |e| sql_error(stage, &db.name, e);
        let sql = "
            WITH mine AS (SELECT oid FROM pg_namespace WHERE nspname !~ '^pg_' AND nspname <> 'information_schema')
            SELECT md5(coalesce(string_agg(line, chr(10) ORDER BY line COLLATE \"C\"), '')) FROM (
                SELECT format('%s %s %s %s %s %s', c.oid::regclass, c.relkind, a.attname, format_type(a.atttypid, a.atttypmod),
                              a.attnotnull, pg_get_expr(d.adbin, d.adrelid)) AS line
                  FROM pg_class c LEFT JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum > 0 AND NOT a.attisdropped
                  LEFT JOIN pg_attrdef d ON d.adrelid = c.oid AND d.adnum = a.attnum
                 WHERE c.relnamespace IN (SELECT oid FROM mine)
                UNION ALL SELECT pg_get_indexdef(indexrelid) FROM pg_index i JOIN pg_class c ON c.oid = i.indexrelid
                 WHERE c.relnamespace IN (SELECT oid FROM mine)
                UNION ALL SELECT format('%s %s %s', conrelid::regclass, conname, pg_get_constraintdef(oid)) FROM pg_constraint
                 WHERE connamespace IN (SELECT oid FROM mine)
                UNION ALL SELECT pg_get_triggerdef(t.oid) FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid
                 WHERE NOT tgisinternal AND c.relnamespace IN (SELECT oid FROM mine)
                UNION ALL SELECT format('%s %s', oid::regprocedure, prosrc) FROM pg_proc
                 WHERE pronamespace IN (SELECT oid FROM mine)
            ) all_lines";
        let mut client = self.server.open(stage, &db.name)?;
        let hash = client.query_one(sql, &[]).map_err(fail)?.get(0);
        client.close().map_err(fail)?;
        Ok(Fingerprint(hash))
    }

    /// Drops a database of this run. The name and the token must both match.
    pub fn drop(&mut self, db: DatabaseHandle) -> Result<(), HarnessError> {
        let stage = "dropping a database";
        let not_owned =
            |found: String| HarnessError::new(stage, &db.name, Failure::NotOwned { found });
        if !db.name.starts_with(&format!("skew_{}_", self.identity.id)) {
            return Err(not_owned("a name from outside the run".into()));
        }
        let sql =
            "SELECT shobj_description(oid, 'pg_database') FROM pg_database WHERE datname = $1";
        let row = self
            .admin
            .query_opt(sql, &[&db.name])
            .map_err(|e| sql_error(stage, &db.name, e))?;
        let comment: Option<String> = row.and_then(|r| r.get(0));
        if comment.as_deref() != Some(&self.identity.token) {
            return Err(not_owned("a missing or different token".into()));
        }
        self.execute(
            stage,
            &db.name,
            &format!("DROP DATABASE {} WITH (FORCE)", db.name),
        )?;
        let resource = self.resource(&db.name);
        self.record(|j| j.removed(&resource))
    }

    fn resource(&self, name: &str) -> Resource {
        Resource::Database {
            container: self.server.container.clone(),
            name: name.into(),
        }
    }

    fn execute(&mut self, stage: &'static str, name: &str, sql: &str) -> Result<(), HarnessError> {
        self.admin
            .batch_execute(sql)
            .map_err(|e| sql_error(stage, name, e))
    }

    fn record(
        &self,
        write: impl FnOnce(&mut Journal) -> Result<(), super::journal::JournalError>,
    ) -> Result<(), HarnessError> {
        write(&mut self.journal.borrow_mut())
            .map_err(|e| HarnessError::new("recording", &self.identity.id, e))
    }
}

fn sql_error(stage: &'static str, name: &str, e: postgres::Error) -> HarnessError {
    if e.code() == Some(&SqlState::OBJECT_IN_USE) {
        return HarnessError::failed(
            stage,
            name,
            format!(
                "something is still connected to the database: {}",
                detail(&e)
            ),
        );
    }
    HarnessError::failed(stage, name, detail(&e))
}

/// The library's own text for a server error is only "db error".
fn detail(e: &postgres::Error) -> String {
    e.as_db_error()
        .map_or_else(|| e.to_string(), |db| db.to_string())
}

#[cfg(all(test, feature = "docker-tests"))]
mod docker_tests {
    use super::*;
    use crate::run::testing::stable;

    /// One session for all of them, because starting it takes far longer than each check.
    struct Fixture {
        databases: Databases,
        template: Template,
        session: Session,
        _dir: tempfile::TempDir,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let mut session = stable(dir.path(), |_| {});
        let mut databases = session.databases().unwrap();
        let template = databases.build_template(&mut session, Version::V1).unwrap();
        Fixture {
            databases,
            template,
            session,
            _dir: dir,
        }
    }

    impl Fixture {
        fn clone(&mut self) -> DatabaseHandle {
            self.databases.clone_from(&self.template).unwrap()
        }

        fn sql(&self, db: &str, sql: &str) {
            self.databases
                .server
                .connect(db)
                .unwrap()
                .batch_execute(sql)
                .unwrap();
        }

        fn number(&self, db: &str, sql: &str) -> i64 {
            self.databases
                .server
                .connect(db)
                .unwrap()
                .query_one(sql, &[])
                .unwrap()
                .get(0)
        }

        fn as_app(&self, db: &str) -> Result<Client, postgres::Error> {
            let server = &self.databases.server;
            Config::new()
                .host("127.0.0.1")
                .port(server.port)
                .user("app")
                .password(&server.app_password)
                .dbname(db)
                .connect(NoTls)
        }
    }

    const INSERT: &str = "INSERT INTO notes (text) VALUES ('a')";

    #[test]
    fn clones() {
        let mut f = fixture();
        // clone_is_empty_v1_schema
        let (a, b) = (f.clone(), f.clone());
        assert_eq!(f.number(a.name(), "SELECT count(*) FROM notes"), 0);
        // clones_are_independent
        f.sql(a.name(), INSERT);
        assert_eq!(f.number(a.name(), "SELECT count(*) FROM notes"), 1);
        assert_eq!(f.number(b.name(), "SELECT count(*) FROM notes"), 0);
        // sequences_restart_in_each_clone
        f.sql(a.name(), INSERT);
        f.sql(b.name(), INSERT);
        assert_eq!(f.number(a.name(), "SELECT max(id) FROM notes"), 2);
        assert_eq!(f.number(b.name(), "SELECT max(id) FROM notes"), 1);
        // fingerprint_changes_on_update
        let c = f.clone();
        let empty = f.databases.fingerprint(&c).unwrap();
        f.sql(c.name(), "INSERT INTO notes (text) VALUES ('a'), ('b')");
        let two = f.databases.fingerprint(&c).unwrap();
        assert_ne!(empty, two);
        f.sql(c.name(), "UPDATE notes SET text = 'x' WHERE id = 1");
        assert_ne!(f.databases.fingerprint(&c).unwrap(), two);
        // fingerprint_ignores_physical_row_order: an update moves the row to the end of the table
        f.sql(c.name(), "UPDATE notes SET text = 'a' WHERE id = 1");
        assert_eq!(f.databases.fingerprint(&c).unwrap(), two);
        // A dropped database is gone, and the others are not.
        let name = c.name().to_string();
        f.databases.drop(c).unwrap();
        assert!(f.databases.server.connect(&name).is_err());
        assert_eq!(f.number(b.name(), "SELECT count(*) FROM notes"), 1);
        f.session.finish().unwrap();
    }

    #[test]
    fn ownership_and_permissions() {
        let mut f = fixture();
        let db = f.clone();
        // app_role_is_not_superuser, and it can't run programs on the server
        let mut app = f.as_app(db.name()).unwrap();
        let elevated = "SELECT rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls FROM pg_roles WHERE rolname = current_user";
        assert!(!app.query_one(elevated, &[]).unwrap().get::<_, bool>(0));
        let denied = app
            .batch_execute("COPY (SELECT 1) TO PROGRAM 'true'")
            .unwrap_err();
        assert_eq!(denied.code(), Some(&SqlState::INSUFFICIENT_PRIVILEGE));
        drop(app);
        // The app can open its own database only: not the server's, and not the template.
        for other in ["postgres", "template1", f.template.0.name()] {
            assert!(f.as_app(other).is_err(), "the app could connect to {other}");
        }
        let public = format!(
            "SELECT count(*) FROM pg_database d, aclexplode(d.datacl) a WHERE d.datname = '{}' AND a.grantee = 0 AND a.privilege_type = 'CONNECT'",
            db.name()
        );
        assert_eq!(f.number("postgres", &public), 0);
        // drop_refuses_wrong_token
        f.sql(
            "postgres",
            &format!("COMMENT ON DATABASE {} IS 'another token'", db.name()),
        );
        let name = db.name().to_string();
        let error = f.databases.drop(db).unwrap_err();
        assert!(matches!(error.failure, Failure::NotOwned { .. }), "{error}");
        assert!(f.databases.server.connect(&name).is_ok());
        // drop_refuses_unowned_name, even with the right token
        f.sql("postgres", "CREATE DATABASE precious");
        f.sql(
            "postgres",
            &format!(
                "COMMENT ON DATABASE precious IS '{}'",
                f.databases.identity.token
            ),
        );
        let precious = DatabaseHandle {
            name: "precious".into(),
            url: String::new(),
        };
        let error = f.databases.drop(precious).unwrap_err();
        assert!(matches!(error.failure, Failure::NotOwned { .. }), "{error}");
        assert!(f.databases.server.connect("precious").is_ok());
        // template_with_open_session_reports_clear_error
        let template = f.template.0.name().to_string();
        f.sql(
            "postgres",
            &format!("ALTER DATABASE {template} ALLOW_CONNECTIONS true"),
        );
        let open = f.databases.server.connect(&template).unwrap();
        let error = f.databases.clone_from(&f.template).unwrap_err().to_string();
        assert!(
            error.contains("still connected") && error.contains("being accessed by other users"),
            "{error}"
        );
        drop(open);
        f.session.finish().unwrap();
    }
}
