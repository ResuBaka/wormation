ALTER TABLE plugin_versions ADD COLUMN provenance jsonb;
ALTER TABLE plugin_versions ADD COLUMN manifest_hash bytea;

CREATE TABLE plugin_sources (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    name text NOT NULL,
    repository text NOT NULL,
    package text NOT NULL,
    credential_id uuid,
    revision bigint NOT NULL DEFAULT 1,
    PRIMARY KEY (tenant_id,id),
    UNIQUE (tenant_id,name),
    UNIQUE (tenant_id,repository),
    FOREIGN KEY (tenant_id,credential_id) REFERENCES credentials(tenant_id,id)
) PARTITION BY LIST(tenant_id);

CREATE TABLE plugin_fetches (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    actor_id uuid NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    source_id uuid,
    source_revision bigint,
    request jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz NOT NULL DEFAULT now()+interval '15 minutes',
    lease uuid,
    lease_until timestamptz,
    result jsonb,
    error text,
    bundle bytea CHECK (octet_length(bundle) BETWEEN 1 AND 34603008),
    PRIMARY KEY(tenant_id,id),
    FOREIGN KEY (tenant_id,source_id) REFERENCES plugin_sources(tenant_id,id) ON DELETE CASCADE
) PARTITION BY LIST(tenant_id);
CREATE INDEX plugin_fetch_pending ON plugin_fetches(created_at) WHERE result IS NULL AND error IS NULL;
CREATE INDEX plugin_fetch_expiration ON plugin_fetches(expires_at);
DO $$
DECLARE part record; parent text;
BEGIN
    FOR part IN SELECT n.nspname,pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace WHERE i.inhparent='flows'::regclass
    LOOP
        FOREACH parent IN ARRAY ARRAY['plugin_sources','plugin_fetches'] LOOP
            EXECUTE format('CREATE TABLE %I.%I PARTITION OF %I.%I %s',
                part.nspname,parent,current_schema(),parent,part.bounds);
        END LOOP;
    END LOOP;
END $$;
