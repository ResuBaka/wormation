CREATE TABLE plugin_marketplace_instances (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    name text NOT NULL CHECK (length(name) BETWEEN 1 AND 80),
    provider text NOT NULL CHECK (provider IN ('forgejo','gitlab')),
    base_url text NOT NULL,
    credential_id uuid,
    enabled boolean NOT NULL DEFAULT true,
    revision bigint NOT NULL DEFAULT 1,
    PRIMARY KEY (tenant_id,id),
    UNIQUE (tenant_id,base_url),
    FOREIGN KEY (tenant_id,credential_id) REFERENCES credentials(tenant_id,id)
) PARTITION BY LIST(tenant_id);
CREATE UNIQUE INDEX marketplace_instance_name ON plugin_marketplace_instances(tenant_id, lower(name));

DO $$
DECLARE part record;
BEGIN
    FOR part IN
        SELECT n.nspname,pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace WHERE i.inhparent='flows'::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.plugin_marketplace_instances PARTITION OF %I.plugin_marketplace_instances %s',
            part.nspname,current_schema(),part.bounds);
    END LOOP;
END $$;

ALTER TABLE plugin_fetches
    ADD COLUMN instance_id uuid,
    ADD COLUMN instance_revision bigint,
    ADD CHECK ((instance_id IS NULL) = (instance_revision IS NULL)),
    ADD CHECK (instance_id IS NULL OR source_id IS NULL),
    ADD FOREIGN KEY (tenant_id,instance_id) REFERENCES plugin_marketplace_instances(tenant_id,id) ON DELETE CASCADE;
CREATE INDEX plugin_fetch_instance ON plugin_fetches(tenant_id,instance_id) WHERE instance_id IS NOT NULL;
