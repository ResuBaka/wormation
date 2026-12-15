ALTER TABLE plugin_marketplace_instances
    DROP CONSTRAINT plugin_marketplace_instances_provider_check,
    ADD CONSTRAINT plugin_marketplace_instances_provider_check
        CHECK (provider IN ('forgejo','gitlab') OR
               (provider='github' AND base_url='https://api.github.com' AND credential_id IS NOT NULL));

-- Preserve IDs, sealed token fields and existing instance references.
UPDATE credentials
SET type = (public_meta->>'provider') || 'Api',
    public_meta = (public_meta - 'provider' - 'root') ||
        jsonb_build_object('baseUrl',rtrim(btrim(public_meta->>'root'),'/'))
WHERE type='marketplaceToken' AND public_meta->>'provider' IN ('forgejo','gitlab')
    AND public_meta ? 'root';
