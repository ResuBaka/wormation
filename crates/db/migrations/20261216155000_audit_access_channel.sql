-- Historical events and writes from older replicas have no reliable attribution.
ALTER TABLE audit_events ADD COLUMN access_channel text NOT NULL DEFAULT 'unknown';
