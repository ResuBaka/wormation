-- Plan 177: credentials of origin-less plugin types may point to any public
-- HTTPS origin when the manifest declares `hosts_from_credentials`.
ALTER TABLE plugin_versions ADD COLUMN hosts_from_credentials boolean NOT NULL DEFAULT false;
