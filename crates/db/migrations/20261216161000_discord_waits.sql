LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;
CREATE TABLE discord_waits (
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    node_id text NOT NULL,
    reference uuid NOT NULL DEFAULT gen_random_uuid(),
    application text NOT NULL,
    channel text NOT NULL,
    responder text NOT NULL,
    modal boolean NOT NULL,
    message text,
    deadline timestamptz NOT NULL,
    response jsonb,
    answered_at timestamptz,
    PRIMARY KEY (tenant_id,run_id,node_id),
    UNIQUE (tenant_id,reference),
    FOREIGN KEY (tenant_id,run_id) REFERENCES runs(tenant_id,id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);
DO $$
DECLARE
    app_schema name := current_schema();
    p record;
BEGIN
    FOR p IN SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace
        WHERE i.inhparent=format('%I.flows',app_schema)::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.discord_waits PARTITION OF %I.discord_waits %s',
            p.tenant_schema,app_schema,p.bounds);
    END LOOP;
END $$;
