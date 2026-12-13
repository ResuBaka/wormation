LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE oauth_apps (
    tenant_id       uuid NOT NULL,
    id              uuid NOT NULL,
    provider_id     text NOT NULL,
    name            text NOT NULL,
    client_id       text NOT NULL,
    key_id          text NOT NULL,
    sealed_fields   jsonb NOT NULL DEFAULT '{}',
    external_fields jsonb NOT NULL DEFAULT '{}',
    public_meta     jsonb NOT NULL DEFAULT '{}',
    created_by      uuid NOT NULL,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (tenant_id, id)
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
        EXECUTE format('CREATE TABLE %I.oauth_apps PARTITION OF %I.oauth_apps %s',
            partition.tenant_schema, app_schema, partition.bounds);
    END LOOP;
END
$$;

ALTER TABLE credentials
    ADD COLUMN oauth_app_id uuid,
    ADD CONSTRAINT credentials_oauth_app_fkey
        FOREIGN KEY (tenant_id, oauth_app_id) REFERENCES oauth_apps (tenant_id, id) ON DELETE RESTRICT;

CREATE INDEX credentials_oauth_app_idx ON credentials (tenant_id, oauth_app_id)
    WHERE oauth_app_id IS NOT NULL;
