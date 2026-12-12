LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE workflow_git_checkouts (
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    state jsonb NOT NULL CHECK (jsonb_typeof(state) = 'object' AND octet_length(state::text) <= 524288),
    PRIMARY KEY (tenant_id, run_id),
    FOREIGN KEY (tenant_id, run_id) REFERENCES runs (tenant_id, id) ON DELETE CASCADE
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
        EXECUTE format('CREATE TABLE %I.workflow_git_checkouts PARTITION OF %I.workflow_git_checkouts %s',
            partition.tenant_schema, app_schema, partition.bounds);
    END LOOP;
END
$$;

CREATE OR REPLACE FUNCTION discard_workspace_files() RETURNS trigger AS $$
BEGIN
    DELETE FROM workspace_files WHERE tenant_id = NEW.tenant_id AND run_id = NEW.id;
    DELETE FROM workflow_git_checkouts WHERE tenant_id = NEW.tenant_id AND run_id = NEW.id;
    RETURN NEW;
END
$$ LANGUAGE plpgsql;
