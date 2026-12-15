ALTER TABLE node_runs ADD COLUMN plugin_digest text;

-- Only the server writes the gate. Workers never interpret filesystem paths.
CREATE TABLE plugin_dev_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    roots text[] NOT NULL
);
INSERT INTO plugin_dev_settings (roots) VALUES ('{}');

CREATE TABLE plugin_dev_links (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    package text NOT NULL,
    installation uuid NOT NULL DEFAULT gen_random_uuid(),
    root text NOT NULL,
    path text NOT NULL,
    component_path text NOT NULL,
    manifest jsonb NOT NULL,
    digest bytea NOT NULL CHECK (octet_length(digest)=32),
    component bytea NOT NULL CHECK (octet_length(component) BETWEEN 1 AND 25165824),
    kinds text[] NOT NULL,
    approved_hosts text[] NOT NULL,
    extra_hosts text[] NOT NULL,
    credential_recipes jsonb NOT NULL,
    approved_types text[] NOT NULL,
    allow_credential boolean NOT NULL,
    icons jsonb NOT NULL,
    last_checked_at timestamptz NOT NULL DEFAULT now(),
    last_built_at timestamptz NOT NULL DEFAULT now(),
    last_error text,
    failed_digest bytea,
    created_by uuid,
    PRIMARY KEY (tenant_id, package)
) PARTITION BY LIST(tenant_id);
DO $$
DECLARE part record;
BEGIN
    FOR part IN SELECT n.nspname,pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace WHERE i.inhparent='flows'::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.plugin_dev_links PARTITION OF %I.plugin_dev_links %s',
            part.nspname,current_schema(),part.bounds);
    END LOOP;
END $$;

CREATE VIEW enabled_dev_plugins AS
SELECT d.*, coalesce((manifest->>'hosts_from_credentials')::boolean,false) hosts_from_credentials
FROM plugin_dev_links d JOIN plugin_dev_settings s ON d.root=ANY(s.roots);

-- Never offer a local credential for reuse by a distributed package.
ALTER VIEW active_plugin_credentials RENAME TO active_package_credentials;
CREATE VIEW active_plugin_credentials AS
SELECT * FROM active_package_credentials
UNION ALL
SELECT c.tenant_id,c.id,d.installation,c.type
FROM credentials c JOIN enabled_dev_plugins d
  ON c.tenant_id=d.tenant_id AND c.type=ANY(d.approved_types)
WHERE (d.hosts_from_credentials AND NOT (d.credential_recipes->c.type->'definition' ? 'origin'))
   OR coalesce(d.credential_recipes->c.type->'definition'->>'origin',c.public_meta->>'origin')
      = ANY(SELECT 'https://' || h FROM unnest(d.approved_hosts) h);

CREATE VIEW runtime_plugin_grants AS
SELECT tenant_id,credential_recipes,approved_types,approved_hosts,hosts_from_credentials
FROM plugin_versions WHERE enabled
UNION ALL
SELECT tenant_id,credential_recipes,approved_types,approved_hosts,hosts_from_credentials
FROM enabled_dev_plugins;
