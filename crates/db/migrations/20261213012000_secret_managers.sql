LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;
CREATE TABLE secret_managers (
    tenant_id uuid NOT NULL, id uuid NOT NULL, name text NOT NULL,
    provider text NOT NULL, origin text NOT NULL, mount text NOT NULL, auth_mount text NOT NULL,
    key_id text NOT NULL, sealed_fields jsonb NOT NULL,
    revision integer NOT NULL DEFAULT 1, checked_at timestamptz, result text,
    PRIMARY KEY (tenant_id, id), UNIQUE (tenant_id, name)
) PARTITION BY LIST (tenant_id);
CREATE TABLE secret_references (
    tenant_id uuid NOT NULL, id uuid NOT NULL, manager_id uuid NOT NULL,
    path text NOT NULL, field_key text NOT NULL, label text NOT NULL,
    PRIMARY KEY (tenant_id, id), UNIQUE (tenant_id, manager_id, path, field_key),
    FOREIGN KEY (tenant_id, manager_id) REFERENCES secret_managers(tenant_id,id)
) PARTITION BY LIST (tenant_id);
DO $$
DECLARE
    app_schema name := current_schema();
    partition record;
    parent text;
BEGIN
    FOREACH parent IN ARRAY ARRAY['secret_managers','secret_references'] LOOP
        FOR partition IN
            SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
            FROM pg_inherits i JOIN pg_class c ON c.oid = i.inhrelid
            JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE i.inhparent = format('%I.flows', app_schema)::regclass
        LOOP
            EXECUTE format('CREATE TABLE %I.%I PARTITION OF %I.%I %s',
                partition.tenant_schema, parent, app_schema, parent, partition.bounds);
        END LOOP;
    END LOOP;
END
$$;
ALTER TABLE credentials ADD COLUMN managed_fields jsonb NOT NULL DEFAULT '{}';
ALTER TABLE oauth_apps ADD COLUMN managed_fields jsonb NOT NULL DEFAULT '{}';
