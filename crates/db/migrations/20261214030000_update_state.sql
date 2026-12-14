CREATE TABLE installation_update_state (
    singleton BOOLEAN PRIMARY KEY DEFAULT TRUE CHECK (singleton),
    source_url TEXT NOT NULL,
    etag TEXT,
    last_modified TEXT,
    changelog_sha256 TEXT,
    changelog_text TEXT,
    checked_at TIMESTAMPTZ,
    succeeded_at TIMESTAMPTZ,
    last_error TEXT,
    lease_until TIMESTAMPTZ
);
