ALTER TABLE credential_jobs
    ALTER COLUMN credential_id DROP NOT NULL,
    DROP CONSTRAINT credential_jobs_kind_check,
    ADD CONSTRAINT credential_jobs_kind_check CHECK (kind IN
        ('test', 'draft_test', 'oauth_exchange', 'models', 'database_catalog', 'mcp_tools')),
    ADD CONSTRAINT credential_jobs_credential_id_check CHECK (
        kind = 'draft_test' OR credential_id IS NOT NULL
    ),
    ADD COLUMN draft_meta jsonb;
