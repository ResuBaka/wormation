-- One shared installation provider. NULL decision retains deployment configuration.
CREATE TABLE oidc_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    version uuid NOT NULL DEFAULT gen_random_uuid(),
    live_revision uuid, active jsonb, active_tenant uuid REFERENCES tenants(id),
    draft jsonb, draft_tenant uuid REFERENCES tenants(id),
    editor uuid REFERENCES users(id) ON DELETE SET NULL, edited_at timestamptz NOT NULL DEFAULT now(),
    deployment_fingerprint text, deployment_endpoint text,
    test_started_at timestamptz, test_actor uuid, test_session bytea, test_state bytea, test_result text,
    tested_at timestamptz, tested_owner uuid
);
INSERT INTO oidc_settings DEFAULT VALUES;
ALTER TABLE oidc_requests ADD COLUMN revision text NOT NULL DEFAULT '',
    ADD COLUMN test_session bytea, ADD COLUMN test_actor uuid;
ALTER TABLE sessions ADD COLUMN oidc_revision text, ADD COLUMN oidc_tenant uuid,
    ADD COLUMN oidc_verified_at timestamptz;
