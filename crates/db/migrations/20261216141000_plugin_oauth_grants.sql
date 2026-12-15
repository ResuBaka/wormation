-- Plan 182: an OAuth client-credentials plugin type is usable only while the
-- host of its fixed token URL is approved, like a fixed origin.
CREATE OR REPLACE VIEW active_plugin_credentials AS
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
            = ANY(SELECT 'https://' || h FROM unnest(p.approved_hosts) h))
    AND (NOT (p.credential_recipes->r.recipe->'definition'->'auth' ? 'token_url')
        OR substring(p.credential_recipes->r.recipe->'definition'->'auth'->>'token_url'
            from '^[a-z][a-z0-9+.-]*://([^/?#:@]+)') = ANY(p.approved_hosts));
