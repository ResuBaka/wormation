CREATE TABLE queue_runtime_config (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    queue_backend text NOT NULL DEFAULT 'postgres',
    event_bus text NOT NULL DEFAULT 'postgres',
    execution_store text NOT NULL DEFAULT 'postgres',
    use_outbox boolean NOT NULL DEFAULT false,
    suppress_pg_notify_queue boolean NOT NULL DEFAULT false,
    suppress_pg_notify_events boolean NOT NULL DEFAULT false
);
INSERT INTO queue_runtime_config DEFAULT VALUES;
ALTER TABLE worker_registrations ADD COLUMN queue_backend text, ADD COLUMN execution_store text;

CREATE TABLE run_dispatch_outbox (
    seq bigserial PRIMARY KEY,
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    flow_id uuid NOT NULL,
    priority smallint NOT NULL,
    run_after timestamptz NOT NULL,
    admission_key bytea,
    admission_order bigint,
    created_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (tenant_id, run_id) REFERENCES runs(tenant_id,id) ON DELETE CASCADE
) WITH (autovacuum_vacuum_scale_factor=0.01,autovacuum_vacuum_threshold=100);
CREATE INDEX run_dispatch_due ON run_dispatch_outbox(run_after,seq);
CREATE INDEX run_dispatch_run ON run_dispatch_outbox(tenant_id,run_id);

-- A notification is only a hint to re-read status. Coalesce multiple changes
-- within one transaction without losing a newer change during relay delivery.
CREATE UNLOGGED TABLE run_event_outbox (
    seq bigserial PRIMARY KEY,
    tenant_id uuid NOT NULL,
    run_id uuid NOT NULL,
    UNIQUE (tenant_id,run_id)
) WITH (autovacuum_vacuum_scale_factor=0.01,autovacuum_vacuum_threshold=100);

CREATE TABLE kafka_partition_leases (
    namespace text NOT NULL,
    topic text NOT NULL,
    partition_id integer NOT NULL,
    owner uuid,
    generation bigint NOT NULL DEFAULT 0,
    expires_at timestamptz NOT NULL DEFAULT '-infinity',
    next_offset bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (namespace,topic,partition_id)
);

CREATE OR REPLACE FUNCTION notify_run_event() RETURNS trigger AS $$
DECLARE
    run uuid;
BEGIN
    IF TG_TABLE_NAME = 'runs' THEN run := NEW.id; ELSE run := NEW.run_id; END IF;
    IF (SELECT suppress_pg_notify_events FROM queue_runtime_config) THEN
        INSERT INTO run_event_outbox(tenant_id,run_id) VALUES(NEW.tenant_id,run)
        ON CONFLICT(tenant_id,run_id) DO UPDATE SET seq=EXCLUDED.seq;
    ELSE
        PERFORM pg_notify('run_events',run::text);
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE FUNCTION dispatch_wake(t uuid, r uuid) RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    IF (SELECT use_outbox FROM queue_runtime_config) THEN
        INSERT INTO run_dispatch_outbox(tenant_id,run_id,flow_id,priority,run_after,admission_key,admission_order)
        SELECT tenant_id,id,flow_id,priority,
               CASE WHEN awaiting_node IS NOT NULL THEN now() ELSE run_after END, admission_key,admission_order
          FROM runs WHERE tenant_id=t AND id=r AND status IN ('queued','waiting')
           AND (isfinite(run_after) OR awaiting_node IS NOT NULL);
    ELSE
        PERFORM pg_notify('runs_queued',r::text);
    END IF;
END;
$$;

CREATE OR REPLACE FUNCTION notify_run_queued() RETURNS trigger AS $$
DECLARE
    successor uuid;
BEGIN
    IF TG_NAME = 'runs_wake_admission_waiters' THEN
        IF (SELECT use_outbox FROM queue_runtime_config) THEN
            SELECT id INTO successor FROM runs
             WHERE tenant_id=NEW.tenant_id AND flow_id=NEW.flow_id AND admission_key=NEW.admission_key
               AND started_at IS NULL AND status IN ('queued','waiting')
             ORDER BY admission_order LIMIT 1;
            IF FOUND THEN PERFORM dispatch_wake(NEW.tenant_id,successor); END IF;
        ELSE
            PERFORM pg_notify('runs_queued',NEW.id::text);
        END IF;
    ELSIF (SELECT use_outbox FROM queue_runtime_config) THEN
        IF isfinite(NEW.run_after) OR NEW.awaiting_node IS NOT NULL THEN
            INSERT INTO run_dispatch_outbox(tenant_id,run_id,flow_id,priority,run_after,admission_key,admission_order)
            VALUES(NEW.tenant_id,NEW.id,NEW.flow_id,NEW.priority,
                   CASE WHEN NEW.awaiting_node IS NOT NULL THEN now() ELSE NEW.run_after END,
                   NEW.admission_key,NEW.admission_order);
        END IF;
    ELSIF TG_OP='INSERT' OR OLD.status = 'waiting' THEN
        PERFORM pg_notify('runs_queued',NEW.id::text);
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
CREATE TRIGGER runs_rescheduled_notify AFTER UPDATE OF status,run_after ON runs
    FOR EACH ROW WHEN (NEW.status IN ('queued','waiting') AND
        (NEW.status IS DISTINCT FROM OLD.status OR NEW.run_after IS DISTINCT FROM OLD.run_after))
    EXECUTE FUNCTION notify_run_queued();

-- Keep the existing package/subflow result handling; route the parent wake
-- through the same transactional dispatch path as every other producer.
DO $$
DECLARE
    body text := pg_get_functiondef('collect_subflow_result()'::regprocedure);
    wake text := 'pg_notify(''runs_queued'', NEW.parent_run_id::text)';
BEGIN
    IF position(wake IN body)=0 THEN RAISE EXCEPTION 'missing parent wake'; END IF;
    EXECUTE replace(body,wake,'dispatch_wake(NEW.tenant_id,NEW.parent_run_id)');
END;
$$;
