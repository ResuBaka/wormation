LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE discord_approval_links (
    tenant_id uuid NOT NULL,
    application_id text NOT NULL CHECK (application_id ~ '^[1-9][0-9]{0,19}$'),
    discord_user_id text NOT NULL CHECK (discord_user_id ~ '^[1-9][0-9]{0,19}$'),
    user_id uuid NOT NULL,
    PRIMARY KEY (tenant_id, application_id, user_id),
    UNIQUE (tenant_id, application_id, discord_user_id),
    FOREIGN KEY (tenant_id, user_id) REFERENCES memberships (tenant_id, user_id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

CREATE TABLE discord_approval_buttons (
    tenant_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    run_id uuid NOT NULL,
    node_id text NOT NULL,
    PRIMARY KEY (tenant_id, id),
    UNIQUE (tenant_id, run_id, node_id),
    FOREIGN KEY (tenant_id, run_id) REFERENCES runs (tenant_id, id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

DO $$
DECLARE
    app_schema name := current_schema();
    partition record;
    table_name name;
BEGIN
    FOR partition IN
        SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhparent = format('%I.flows', app_schema)::regclass
    LOOP
        FOREACH table_name IN ARRAY ARRAY['discord_approval_links', 'discord_approval_buttons']
        LOOP
            EXECUTE format('CREATE TABLE %I.%I PARTITION OF %I.%I %s',
                partition.tenant_schema, table_name, app_schema, table_name, partition.bounds);
        END LOOP;
    END LOOP;
END
$$;
