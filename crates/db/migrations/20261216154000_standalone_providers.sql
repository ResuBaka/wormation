-- Data-only releases can approve connection types without enabling code.
ALTER TABLE plugin_versions DROP CONSTRAINT plugin_versions_payload,
    ADD CONSTRAINT plugin_versions_payload CHECK (
        (cardinality(kinds) = 0 AND octet_length(component) = 0
         AND provider_pin IS NOT NULL AND provider_installation IS NULL
         AND NOT enabled AND NOT allow_credential)
        OR
        (cardinality(kinds) BETWEEN 1 AND 64 AND octet_length(component) BETWEEN 1 AND 25165824
         AND (provider_pin IS NULL) = (provider_installation IS NULL))
    );

CREATE OR REPLACE FUNCTION capture_plugin_contract() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    SELECT plugin_contract(p, NEW.type) || jsonb_build_object('provider_pin', p.provider_pin),
           CASE WHEN cardinality(p.kinds)=0 THEN p.installation ELSE p.provider_installation END
      INTO NEW.plugin_contract, NEW.provider_installation
      FROM plugin_versions p
     WHERE p.tenant_id = NEW.tenant_id AND p.credential_recipes ? NEW.type;
    RETURN NEW;
END $$;

-- Host-side credential forms, tests and refreshes can look up an approved
-- provider recipe. No executable version binds these recipe IDs to a node.
CREATE OR REPLACE VIEW runtime_plugin_grants AS
SELECT tenant_id,credential_recipes,approved_types,approved_hosts,hosts_from_credentials
FROM plugin_versions WHERE enabled OR cardinality(kinds)=0
UNION ALL
SELECT tenant_id,credential_recipes,approved_types,approved_hosts,hosts_from_credentials
FROM enabled_dev_plugins;

-- Keep management access distinct from consumer links. Only accounts
-- created directly on a provider have the same owner and provider UUID.
CREATE VIEW approved_provider_accounts AS
SELECT c.tenant_id,c.id,c.type
FROM credentials c JOIN plugin_versions p ON p.tenant_id=c.tenant_id
    AND p.installation=c.provider_installation AND cardinality(p.kinds)=0
WHERE c.plugin_contract->>'installation'=p.installation::text
  AND c.type=ANY(p.approved_types)
  AND (p.hosts_from_credentials AND NOT (p.credential_recipes->c.type->'definition' ? 'origin')
       OR coalesce(p.credential_recipes->c.type->'definition'->>'origin',c.public_meta->>'origin')
          = ANY(SELECT 'https://' || h FROM unnest(p.approved_hosts) h));

ALTER VIEW active_plugin_credentials RENAME TO consumer_credential_grants;
CREATE VIEW active_plugin_credentials AS
SELECT g.* FROM consumer_credential_grants g
JOIN credentials c ON c.tenant_id=g.tenant_id AND c.id=g.id
WHERE c.provider_installation IS NULL
   OR c.provider_installation::text <> c.plugin_contract->>'installation'
   OR EXISTS (SELECT FROM approved_provider_accounts a WHERE a.tenant_id=c.tenant_id AND a.id=c.id);
