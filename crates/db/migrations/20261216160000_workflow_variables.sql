LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;
CREATE TABLE workflow_variables (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    flow_id uuid,
    manual boolean NOT NULL,
    name text COLLATE "C" NOT NULL CHECK (name ~ '^[A-Za-z_][A-Za-z0-9_]{0,63}$'),
    value jsonb NOT NULL,
    bytes integer NOT NULL CHECK (bytes BETWEEN 1 AND 16384),
    revision uuid NOT NULL DEFAULT gen_random_uuid(),
    updated_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    writer text NOT NULL CHECK (writer IN ('user','workflow')),
    UNIQUE NULLS NOT DISTINCT (tenant_id,flow_id,manual,name),
    FOREIGN KEY (tenant_id,flow_id) REFERENCES flows(tenant_id,id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

CREATE TABLE run_stacks (
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    name text COLLATE "C" NOT NULL,
    depth integer NOT NULL CHECK (depth BETWEEN 1 AND 1024),
    bytes integer NOT NULL CHECK (bytes BETWEEN 1 AND 1048576),
    PRIMARY KEY (tenant_id,run_id,name),
    FOREIGN KEY (tenant_id,run_id) REFERENCES runs(tenant_id,id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);
CREATE TABLE stack_entries (
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    name text COLLATE "C" NOT NULL,
    position integer NOT NULL,
    value jsonb NOT NULL,
    bytes integer NOT NULL CHECK (bytes BETWEEN 1 AND 16384),
    PRIMARY KEY (tenant_id,run_id,name,position),
    FOREIGN KEY (tenant_id,run_id,name) REFERENCES run_stacks(tenant_id,run_id,name) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

DO $$
DECLARE
    app_schema name := current_schema();
    p record;
    parent text;
BEGIN
    FOR p IN SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace
        WHERE i.inhparent=format('%I.flows',app_schema)::regclass
    LOOP
        FOREACH parent IN ARRAY ARRAY['workflow_variables','run_stacks','stack_entries'] LOOP
            EXECUTE format('CREATE TABLE %I.%I PARTITION OF %I.%I %s',
                p.tenant_schema,parent,app_schema,parent,p.bounds);
        END LOOP;
    END LOOP;
END $$;

ALTER TABLE runs ADD COLUMN used_stacks boolean NOT NULL DEFAULT false;
CREATE FUNCTION cleanup_run_stacks() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    DELETE FROM run_stacks WHERE tenant_id=NEW.tenant_id AND run_id=NEW.id;
    RETURN NULL;
END $$;
CREATE TRIGGER terminal_stack_cleanup AFTER UPDATE OF status ON runs
    FOR EACH ROW WHEN (NEW.used_stacks AND NEW.status IN ('succeeded','failed','cancelled','skipped'))
    EXECUTE FUNCTION cleanup_run_stacks();
