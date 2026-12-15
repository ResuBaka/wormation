-- The operator opts in once. Each link pins its own canonical project,
-- including existing links whose old root may have been a parent directory.
ALTER TABLE plugin_dev_settings ADD COLUMN enabled boolean NOT NULL DEFAULT false;
UPDATE plugin_dev_links SET root = path WHERE root <> path;
CREATE OR REPLACE VIEW enabled_dev_plugins AS
SELECT d.*, coalesce((manifest->>'hosts_from_credentials')::boolean,false) hosts_from_credentials
FROM plugin_dev_links d JOIN plugin_dev_settings s ON s.enabled;
ALTER TABLE plugin_dev_settings DROP COLUMN roots;
