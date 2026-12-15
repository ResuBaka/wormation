-- Plan 176: administrators may approve hosts beyond a package's requested hosts
-- when the manifest declares `tenant_hosts`.
ALTER TABLE plugin_versions ADD COLUMN tenant_hosts boolean NOT NULL DEFAULT false;

DO $$
DECLARE
    name text;
BEGIN
    SELECT conname INTO name FROM pg_constraint
     WHERE conrelid = 'plugin_versions'::regclass AND contype = 'c'
       AND pg_get_constraintdef(oid) = 'CHECK ((approved_hosts <@ requested_hosts))';
    IF name IS NOT NULL THEN
        EXECUTE format('ALTER TABLE plugin_versions DROP CONSTRAINT %I', name);
    END IF;
END $$;

ALTER TABLE plugin_versions ADD CONSTRAINT plugin_approved_hosts CHECK (
    (tenant_hosts OR approved_hosts <@ requested_hosts)
    AND cardinality(approved_hosts) <= 32
);
