-- Transient worker queue, including anonymous endpoints without a credential.
CREATE TABLE graphql_schema_jobs (
    tenant_id uuid NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    actor_id uuid NOT NULL,
    id uuid PRIMARY KEY,
    endpoint text NOT NULL,
    credential_id uuid,
    credential_version timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    claimed boolean NOT NULL DEFAULT false,
    schema_json text,
    error text,
    FOREIGN KEY (tenant_id, credential_id) REFERENCES credentials(tenant_id, id) ON DELETE CASCADE
);
CREATE INDEX graphql_schema_expiry ON graphql_schema_jobs(created_at);
CREATE INDEX graphql_schema_pending ON graphql_schema_jobs(created_at) WHERE NOT claimed;
