LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE internal_table_folders (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    parent_id uuid,
    name text NOT NULL CHECK (char_length(name) BETWEEN 1 AND 120),
    PRIMARY KEY (tenant_id, id),
    CONSTRAINT internal_table_folder_sibling_name UNIQUE NULLS NOT DISTINCT (tenant_id, parent_id, name),
    FOREIGN KEY (tenant_id, parent_id) REFERENCES internal_table_folders (tenant_id, id),
    CHECK (id IS DISTINCT FROM parent_id)
) PARTITION BY LIST (tenant_id);

ALTER TABLE internal_tables
    ADD COLUMN folder_id uuid,
    ADD FOREIGN KEY (tenant_id, folder_id) REFERENCES internal_table_folders (tenant_id, id);

CREATE INDEX internal_tables_folder ON internal_tables (tenant_id, folder_id)
    WHERE folder_id IS NOT NULL;

-- New tenants discover this parent via rustmation_create_tenant_schema.
DO $$
DECLARE
    app_schema name := current_schema();
    part record;
BEGIN
    FOR part IN
        SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhparent = format('%I.internal_tables', app_schema)::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.internal_table_folders PARTITION OF %I.internal_table_folders %s',
            part.tenant_schema, app_schema, part.bounds);
    END LOOP;
END
$$;
