ALTER TABLE plugin_versions
    ADD COLUMN installation uuid NOT NULL DEFAULT gen_random_uuid(),
    ADD COLUMN signer text,
    ADD UNIQUE (tenant_id, installation);

-- Retain only the original public contract, never a component or secret.
ALTER TABLE credentials ADD COLUMN plugin_contract jsonb;

CREATE FUNCTION plugin_contract(p plugin_versions, recipe text) RETURNS jsonb
LANGUAGE sql STABLE AS $$
    SELECT jsonb_build_object('package',p.package,'version',p.version,
        'installation',p.installation,'signer',coalesce(p.signer,
            CASE WHEN p.provenance->'package'->>'signed'='true' THEN 'unknown-legacy-signer' END),
        'tenant_hosts',p.tenant_hosts,'hosts_from_credentials',p.hosts_from_credentials,
        'definition',p.credential_recipes->recipe->'definition')
$$;

UPDATE credentials c SET plugin_contract = plugin_contract(p,c.type)
FROM plugin_versions p WHERE p.tenant_id=c.tenant_id AND p.credential_recipes ? c.type;

CREATE FUNCTION capture_plugin_contract() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    SELECT plugin_contract(p,NEW.type) INTO NEW.plugin_contract FROM plugin_versions p
    WHERE p.tenant_id=NEW.tenant_id AND p.credential_recipes ? NEW.type;
    RETURN NEW;
END $$;
CREATE TRIGGER capture_plugin_contract BEFORE INSERT ON credentials
    FOR EACH ROW WHEN (NEW.type LIKE 'plugin:%') EXECUTE FUNCTION capture_plugin_contract();

CREATE TABLE plugin_credential_links (
    tenant_id uuid NOT NULL,
    credential_id uuid NOT NULL,
    installation uuid NOT NULL,
    recipe text NOT NULL,
    actor uuid,
    granted_at timestamptz NOT NULL DEFAULT now(),
    revoked_at timestamptz,
    PRIMARY KEY (tenant_id,credential_id,installation),
    FOREIGN KEY (tenant_id,credential_id) REFERENCES credentials(tenant_id,id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id,installation) REFERENCES plugin_versions(tenant_id,installation) ON DELETE CASCADE
) PARTITION BY LIST(tenant_id);
CREATE INDEX plugin_credential_installation ON plugin_credential_links(tenant_id,installation);
DO $$
DECLARE part record;
BEGIN
    FOR part IN SELECT n.nspname,pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace WHERE i.inhparent='flows'::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.plugin_credential_links PARTITION OF %I.plugin_credential_links %s',
            part.nspname,current_schema(),part.bounds);
    END LOOP;
END $$;

-- Only current grants count. Check the actual origin, not merely whether
-- another host was approved for the type.
CREATE VIEW active_plugin_credentials AS
SELECT c.tenant_id,c.id,p.installation,r.recipe
FROM credentials c
JOIN plugin_versions p ON p.tenant_id=c.tenant_id AND p.enabled
JOIN LATERAL unnest(p.approved_types) r(recipe) ON true
WHERE c.plugin_contract IS NOT NULL AND
    (c.plugin_contract->>'installation'=p.installation::text AND c.type=r.recipe
     OR EXISTS (SELECT FROM plugin_credential_links l WHERE l.tenant_id=c.tenant_id
        AND l.credential_id=c.id AND l.installation=p.installation AND l.recipe=r.recipe AND l.revoked_at IS NULL))
    AND (p.hosts_from_credentials AND NOT (p.credential_recipes->r.recipe->'definition' ? 'origin')
        OR coalesce(p.credential_recipes->r.recipe->'definition'->>'origin',c.public_meta->>'origin')
            = ANY(SELECT 'https://' || h FROM unnest(p.approved_hosts) h));
