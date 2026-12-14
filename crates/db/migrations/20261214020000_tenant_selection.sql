ALTER TABLE tenants
    ADD COLUMN description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 500),
    ADD COLUMN tags text[] NOT NULL DEFAULT '{}' CHECK (cardinality(tags) <= 8),
    ADD COLUMN icon text,
    ADD COLUMN updated_at timestamptz NOT NULL DEFAULT now();

CREATE TABLE tenant_logos (
    tenant_id uuid PRIMARY KEY REFERENCES tenants (id) ON DELETE CASCADE,
    mime_type text NOT NULL CHECK (mime_type IN ('image/png', 'image/jpeg', 'image/webp')),
    data bytea NOT NULL CHECK (octet_length(data) BETWEEN 1 AND 524288),
    sha256 bytea NOT NULL CHECK (octet_length(sha256) = 32),
    updated_at timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE sessions ALTER COLUMN tenant_id DROP NOT NULL;
