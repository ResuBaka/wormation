ALTER TABLE plugin_versions
    ADD COLUMN credential_recipes jsonb NOT NULL DEFAULT '{}',
    ADD COLUMN approved_types text[] NOT NULL DEFAULT '{}',
    ADD CONSTRAINT plugin_credential_subset CHECK (
        jsonb_typeof(credential_recipes) = 'object'
        AND credential_recipes ?& approved_types
        AND (NOT requests_credential OR credential_recipes = '{}')
    );
