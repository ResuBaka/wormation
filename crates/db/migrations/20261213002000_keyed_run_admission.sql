CREATE SEQUENCE run_admission_order;

ALTER TABLE runs
    ADD COLUMN admission_key bytea,
    ADD COLUMN admission_order bigint,
    ADD CONSTRAINT runs_admission_pair_check CHECK (
        (admission_key IS NULL AND admission_order IS NULL)
        OR (admission_key IS NOT NULL AND octet_length(admission_key) = 32 AND admission_order IS NOT NULL)
    );

CREATE INDEX runs_admission_queue_idx
    ON runs (tenant_id, flow_id, admission_key, admission_order)
    WHERE admission_key IS NOT NULL AND started_at IS NULL AND status IN ('queued', 'waiting');

-- A claim retains ownership while delayed or eligible for stale-worker recovery.
CREATE UNIQUE INDEX runs_admission_owner_idx
    ON runs (tenant_id, flow_id, admission_key)
    WHERE admission_key IS NOT NULL AND started_at IS NOT NULL
      AND status IN ('queued', 'waiting', 'running');

CREATE FUNCTION set_run_admission_key() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    path text := NEW.settings->>'admission_key_path';
    key jsonb;
    key_type text;
    key_value text;
BEGIN
    IF NEW.mode <> 'trigger' OR NEW.parent_run_id IS NOT NULL OR path IS NULL THEN
        RETURN NEW;
    END IF;

    key := NEW.input #> string_to_array(path, '.');
    key_type := jsonb_typeof(key);
    IF key_type = 'string' THEN
        key_value := key #>> '{}';
    ELSIF key_type = 'number' THEN
        key_value := trim_scale((key #>> '{}')::numeric)::text;
    END IF;

    IF key_value IS NULL OR btrim(key_value, E' \t\r\n') = '' OR octet_length(key_value) > 256 THEN
        NEW.status := 'failed';
        NEW.error := 'Run admission key is missing or invalid; the configured path must select a non-empty string or number of at most 256 bytes.';
        NEW.finished_at := statement_timestamp();
    ELSE
        NEW.admission_key := sha256(convert_to(key_type || ':' || key_value, 'UTF8'));
        NEW.admission_order := nextval('run_admission_order');
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER runs_set_admission_key
    BEFORE INSERT ON runs FOR EACH ROW
    EXECUTE FUNCTION set_run_admission_key();

CREATE OR REPLACE VIEW dispatchable_runs AS
SELECT r.id, r.tenant_id, r.flow_id, r.priority, r.run_after
FROM runs r
WHERE r.status IN ('queued', 'waiting') AND (
    r.run_after <= now()
    OR (r.awaiting_node IS NOT NULL AND NOT EXISTS (
        SELECT 1 FROM subflow_calls c WHERE c.parent_run_id = r.id
          AND c.tenant_id = r.tenant_id AND c.node_id = r.awaiting_node
          AND c.attempt = r.awaiting_attempt AND c.status IS NULL
    ))
) AND (
    -- Unstarted successors wait even if an earlier run is not yet runnable.
    r.admission_key IS NULL OR r.started_at IS NOT NULL OR (
        NOT EXISTS (
            SELECT 1 FROM runs owner
            WHERE owner.tenant_id = r.tenant_id AND owner.flow_id = r.flow_id
              AND owner.admission_key = r.admission_key AND owner.started_at IS NOT NULL
              AND owner.status IN ('queued', 'waiting', 'running')
        )
        AND NOT EXISTS (
            SELECT 1 FROM runs older
            WHERE older.tenant_id = r.tenant_id AND older.flow_id = r.flow_id
              AND older.admission_key = r.admission_key AND older.started_at IS NULL
              AND older.status IN ('queued', 'waiting')
              AND older.admission_order < r.admission_order
        )
    )
);

CREATE TRIGGER runs_wake_admission_waiters
    AFTER UPDATE OF status ON runs FOR EACH ROW
    WHEN (OLD.admission_key IS NOT NULL AND OLD.status IN ('queued', 'waiting', 'running')
        AND NEW.status IN ('succeeded', 'failed', 'cancelled'))
    EXECUTE FUNCTION notify_run_queued();
