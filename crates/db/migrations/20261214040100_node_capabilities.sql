-- NULL identifies workers that predate capability reporting.
ALTER TABLE worker_registrations ADD COLUMN node_capabilities text[];
