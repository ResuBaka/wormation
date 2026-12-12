LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE workspace_files (
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    path text COLLATE "C" NOT NULL CHECK (octet_length(path) BETWEEN 1 AND 512),
    object_id uuid NOT NULL,
    PRIMARY KEY (tenant_id, run_id, path),
    FOREIGN KEY (tenant_id, run_id) REFERENCES runs (tenant_id, id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, object_id) REFERENCES binary_objects (tenant_id, id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

CREATE INDEX workspace_files_by_object ON workspace_files (tenant_id, object_id);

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
        EXECUTE format('CREATE TABLE %I.workspace_files PARTITION OF %I.workspace_files %s',
            partition.tenant_schema, app_schema, partition.bounds);
    END LOOP;
END
$$;

CREATE FUNCTION discard_workspace_files() RETURNS trigger AS $$
BEGIN
    DELETE FROM workspace_files WHERE tenant_id = NEW.tenant_id AND run_id = NEW.id;
    RETURN NEW;
END
$$ LANGUAGE plpgsql;

CREATE TRIGGER runs_discard_workspace_files
    AFTER UPDATE OF status ON runs
    FOR EACH ROW WHEN (OLD.status IS DISTINCT FROM NEW.status
        AND NEW.status IN ('succeeded', 'failed', 'cancelled')
        AND (NEW.data_policy = 'none' OR (NEW.data_policy = 'on_error' AND NEW.status = 'succeeded')))
    EXECUTE FUNCTION discard_workspace_files();
