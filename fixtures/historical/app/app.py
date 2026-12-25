"""Three documented GitLab incidents, reduced to the statements that caused them. See the .expected.md files."""
from server import main

# service-templates ---------------------------------------------------------------------------------------------
PROJECTS = "CREATE TABLE projects (id bigserial PRIMARY KEY, name text NOT NULL)"
SERVICES = """CREATE TABLE services (id bigserial PRIMARY KEY, project_id bigint, type text NOT NULL,
              active boolean NOT NULL DEFAULT false, {} boolean DEFAULT false)"""


def templates(flag, copy):
    return {
        "POST /admin/templates": (
            201,
            f"INSERT INTO services (type, active, {flag}) VALUES (%(type)s, true, true) RETURNING json_build_object('type', type)",
        ),
        "POST /projects": (
            201,
            f"""WITH project AS (INSERT INTO projects (name) VALUES (%(name)s) RETURNING *), copied AS ({copy})
                SELECT json_build_object('id', id, 'name', name) FROM project""",
        ),
        "GET /projects/{id}/services": (
            200,
            """SELECT json_build_object('services', coalesce(json_agg(type ORDER BY id), '[]'))
               FROM services WHERE project_id = %(id)s""",
        ),
    }


# The old code knows only the old columns.
OLD_COPY = """INSERT INTO services (project_id, type, active, template)
    SELECT project.id, t.type, t.active, false FROM project, services t WHERE t.template AND t.active"""
# `template.dup` copies every column the table has. The new code then resets only "instance".
NEW_COPY = """INSERT INTO services SELECT copy.* FROM project, services t, LATERAL jsonb_populate_record(null::services,
      to_jsonb(t) || jsonb_build_object('id', nextval('services_id_seq'), 'project_id', project.id, 'instance', false)) copy
    WHERE t.instance AND t.active"""
# rename_column_concurrently of GitLab 12.8 and its cleanup.
RENAME = [
    "ALTER TABLE services ADD COLUMN instance boolean DEFAULT false",
    """CREATE FUNCTION rename_template() RETURNS trigger LANGUAGE plpgsql AS $$
       BEGIN NEW.instance := NEW.template; RETURN NEW; END $$;
       CREATE TRIGGER rename_template BEFORE INSERT OR UPDATE ON services FOR EACH ROW EXECUTE FUNCTION rename_template()""",
    "UPDATE services SET instance = template",
]
CLEANUP = [
    "DROP TRIGGER rename_template ON services",
    "DROP FUNCTION rename_template()",
    "ALTER TABLE services DROP COLUMN template",
]

# parallel-builds ------------------------------------------------------------------------------------------------
BUILDS = "CREATE TABLE builds (id bigserial PRIMARY KEY, name text NOT NULL, options jsonb NOT NULL)"


def builds(stored, total):
    return {
        "POST /builds": (
            201,
            f"""INSERT INTO builds (name, options) VALUES (%(name)s, jsonb_build_object('instance', 1, 'parallel', {stored}))
                RETURNING json_build_object('id', id, 'name', name)""",
        ),
        "GET /builds/{id}/variables": (
            200,
            f"""SELECT json_build_object('CI_NODE_INDEX', options->>'instance', 'CI_NODE_TOTAL', {total})
                FROM builds WHERE id = %(id)s""",
        ),
    }


# markdown-cache -------------------------------------------------------------------------------------------------
ISSUES = """CREATE TABLE issues (id bigserial PRIMARY KEY, description text NOT NULL, description_html text NOT NULL,
            cached_markdown_version int NOT NULL)"""


def markdown(version, opening):
    def render(text):
        return f"'{opening}' || {text} || '</p>'"

    row = "json_build_object('id', id, 'description', description, 'description_html', description_html)"
    new = "%(description)s::text"
    return {
        "POST /issues": (
            201,
            f"""INSERT INTO issues (description, description_html, cached_markdown_version)
                VALUES ({new}, {render(new)}, {version}) RETURNING {row}""",
        ),
        # Viewing refreshes a cache of another version, and saves it.
        "GET /issues/{id}": (
            200,
            f"""UPDATE issues SET cached_markdown_version = {version}, description_html =
                  CASE WHEN cached_markdown_version = {version} THEN description_html ELSE {render("description")} END
                WHERE id = %(id)s RETURNING {row}""",
        ),
        # An edit first refreshes a cache of another version, still with the old text. Then text and HTML have both
        # changed, and in that case the HTML is taken for new and not rendered again (removed by merge request 32219).
        "PUT /issues/{id}": (
            200,
            f"""UPDATE issues SET description = {new}, cached_markdown_version = {version}, description_html =
                  CASE WHEN cached_markdown_version = {version} THEN {render(new)} ELSE {render("description")} END
                WHERE id = %(id)s RETURNING {row}""",
        ),
    }


main(
    {
        "service-templates": (
            {"v1": templates("template", OLD_COPY), "v2": templates("instance", NEW_COPY)},
            {
                "fresh-v1": [PROJECTS, SERVICES.format("template")],
                "fresh-v2": [PROJECTS, SERVICES.format("instance")],
                "rename": RENAME,
                "cleanup": CLEANUP,
            },
        ),
        "parallel-builds": (
            {
                "v1": builds("%(parallel)s::int", "options->>'parallel'"),
                "v2": builds(
                    "jsonb_build_object('number', %(parallel)s::int, 'total', %(parallel)s::int)",
                    "coalesce(options->'parallel'->>'total', options->>'parallel')",
                ),
            },
            {"fresh": [BUILDS]},
        ),
        "markdown-cache": (
            {"v1": markdown(19, "<p>"), "v2": markdown(20, '<p dir="auto">')},
            {"fresh": [ISSUES]},
        ),
    }
)
