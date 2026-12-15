-- A reclaimed job starts a fresh download. Only the current lease holder
-- may mark the transition to local component validation.
ALTER TABLE plugin_fetches ADD COLUMN validating boolean NOT NULL DEFAULT false;
