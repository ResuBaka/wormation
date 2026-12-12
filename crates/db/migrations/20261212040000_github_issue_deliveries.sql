ALTER TABLE trigger_registrations
    DROP CONSTRAINT trigger_registrations_kind_check,
    ADD CONSTRAINT trigger_registrations_kind_check
        CHECK (kind IN ('webhook', 'cron', 'poll', 'github_issues')),
    ADD COLUMN delivery_received_at timestamptz,
    ADD COLUMN delivery_outcome text CHECK (delivery_outcome IN ('enqueued', 'duplicate', 'ignored'));

DROP INDEX trigger_webhook_path_idx;
CREATE UNIQUE INDEX trigger_webhook_path_idx ON trigger_registrations (tenant_id, key)
    WHERE kind IN ('webhook', 'github_issues');

ALTER TABLE trigger_deliveries ADD COLUMN expires_at timestamptz;
CREATE INDEX trigger_deliveries_expiry_idx ON trigger_deliveries (expires_at)
    WHERE expires_at IS NOT NULL;
