LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

ALTER TABLE credential_jobs DROP CONSTRAINT credential_jobs_kind_check,
    ADD CONSTRAINT credential_jobs_kind_check CHECK (kind IN
        ('test','oauth_exchange','models','database_catalog','mcp_tools')),
    ADD COLUMN mcp_tools jsonb;

CREATE TABLE agent_skills (
    tenant_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    name text NOT NULL,
    revision integer NOT NULL CHECK (revision >= 0),
    description text NOT NULL,
    instructions text NOT NULL,
    aliases text[] NOT NULL,
    archived boolean NOT NULL DEFAULT false,
    actor text NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id,id),
    UNIQUE (tenant_id,name,revision)
) PARTITION BY LIST (tenant_id);

DO $$
DECLARE
    app_schema name := current_schema();
    partition record;
BEGIN
    FOR partition IN
        SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhparent = format('%I.flows', app_schema)::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.agent_skills PARTITION OF %I.agent_skills %s',
            partition.tenant_schema, app_schema, partition.bounds);
    END LOOP;
END
$$;

ALTER TABLE agent_steps ADD COLUMN pending_remote boolean NOT NULL DEFAULT false;
