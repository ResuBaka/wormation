LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE trigger_samples (
    tenant_id uuid NOT NULL,
    id uuid NOT NULL DEFAULT gen_random_uuid(),
    actor_id uuid NOT NULL,
    flow_id uuid NOT NULL,
    node_id text NOT NULL,
    draft_key bytea NOT NULL,
    source text NOT NULL CHECK (source IN ('example', 'captured', 'retained')),
    status text NOT NULL CHECK (status IN
        ('pending', 'reading', 'ready', 'empty', 'oversized', 'unavailable', 'source_error', 'timed_out')),
    input jsonb,
    original_input boolean NOT NULL DEFAULT true,
    oversized_request boolean NOT NULL DEFAULT false,
    retained_run_id uuid,
    worker_source jsonb,
    captured_at timestamptz NOT NULL DEFAULT now(),
    wait_until timestamptz NOT NULL DEFAULT now() + interval '2 minutes',
    expires_at timestamptz NOT NULL DEFAULT now() + interval '15 minutes',
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, flow_id) REFERENCES flows (tenant_id, id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, retained_run_id) REFERENCES runs (tenant_id, id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

CREATE UNIQUE INDEX trigger_samples_pending ON trigger_samples (tenant_id, actor_id, flow_id, node_id)
    WHERE status IN ('pending', 'reading');
CREATE INDEX trigger_samples_expiry ON trigger_samples (expires_at);
CREATE INDEX trigger_samples_work ON trigger_samples (captured_at, id)
    WHERE worker_source IS NOT NULL AND status = 'pending';
CREATE INDEX trigger_samples_flow ON trigger_samples (tenant_id, flow_id);
CREATE INDEX trigger_samples_retained_run ON trigger_samples (tenant_id, retained_run_id)
    WHERE retained_run_id IS NOT NULL;

DO $$
DECLARE
    app_schema name := current_schema();
    part record;
BEGIN
    FOR part IN
        SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhparent = format('%I.flows', app_schema)::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.trigger_samples PARTITION OF %I.trigger_samples %s',
            part.tenant_schema, app_schema, part.bounds);
    END LOOP;
END
$$;

-- Existing run listeners are user-owned. Capture listeners bind their actor
-- through the sample, which can also be opened by a delegated API token.
ALTER TABLE webhook_listeners
    ALTER COLUMN user_id DROP NOT NULL,
    ADD COLUMN sample_id uuid,
    ADD FOREIGN KEY (tenant_id, sample_id) REFERENCES trigger_samples (tenant_id, id) ON DELETE CASCADE,
    ADD CHECK (sample_id IS NOT NULL OR user_id IS NOT NULL);
CREATE INDEX webhook_listeners_sample ON webhook_listeners (tenant_id, sample_id) WHERE sample_id IS NOT NULL;
