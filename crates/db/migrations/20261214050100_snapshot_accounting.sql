-- NULL means not yet measured. Totals are derived from indexed sizes rather
-- than contending on a single tenant counter on every completion.
ALTER TABLE runs ADD COLUMN snapshot_bytes bigint CHECK(snapshot_bytes>=0);
CREATE INDEX snapshots_unmeasured ON runs(tenant_id,id)
    WHERE status IN ('succeeded','failed','cancelled') AND snapshot_bytes IS NULL;
CREATE INDEX snapshots_pool ON runs(tenant_id,flow_id,(status='succeeded'),created_at,id)
    INCLUDE(snapshot_bytes) WHERE status IN ('succeeded','failed','cancelled');
CREATE INDEX snapshots_oldest ON runs(tenant_id,created_at,id)
    INCLUDE(flow_id,snapshot_bytes) WHERE status IN ('succeeded','failed','cancelled');
CREATE INDEX snapshots_flow_age ON runs(tenant_id,flow_id,finished_at,id)
    WHERE status IN ('succeeded','failed','cancelled');

CREATE VIEW history_policy AS
SELECT f.tenant_id,f.id AS flow_id,coalesce(s.legacy_history,false) AS legacy,
    s.retention_days,s.max_runs_per_flow,
    '{"successDays":7,"successCount":100,"failureDays":30,"failureCount":100,"revisions":20,"flowMB":null,"tenantGB":null}'::jsonb
        || coalesce(s.history_limits,'{}') || f.history_limits AS limits
FROM flows f LEFT JOIN tenant_settings s ON s.tenant_id=f.tenant_id
WHERE f.package_name IS NULL;

CREATE VIEW snapshot_usage AS
SELECT p.tenant_id,p.flow_id,count(*) AS snapshots,count(r.snapshot_bytes) AS measured,
       coalesce(sum(r.snapshot_bytes),0)::bigint AS bytes
FROM history_policy p JOIN runs r ON r.tenant_id=p.tenant_id AND r.flow_id=p.flow_id
WHERE r.status IN ('succeeded','failed','cancelled')
GROUP BY p.tenant_id,p.flow_id;

CREATE FUNCTION snapshot_size(r runs) RETURNS bigint LANGUAGE sql STABLE AS $$
    SELECT octet_length(r.definition::text)::bigint + coalesce(octet_length(r.input::text),0)
        + coalesce(octet_length(r.response::text),0) + coalesce(octet_length(r.settings::text),0)
        + coalesce(octet_length(r.variables::text),0) + coalesce(octet_length(r.error),0)
        + coalesce((SELECT sum(octet_length(items::text)::bigint+coalesce(octet_length(lineage::text),0))
            FROM node_run_outputs WHERE tenant_id=r.tenant_id AND run_id=r.id),0)
        + coalesce((SELECT sum(octet_length(row_to_json(n)::text)) FROM node_runs n
            WHERE tenant_id=r.tenant_id AND run_id=r.id),0)
        + coalesce((SELECT sum(octet_length(row_to_json(t)::text)) FROM run_trace_segments t
            WHERE tenant_id=r.tenant_id AND run_id=r.id),0)
        + coalesce((SELECT sum(size) FROM binary_objects WHERE tenant_id=r.tenant_id AND run_id=r.id),0)
        + coalesce((SELECT sum(octet_length(step::text)) FROM agent_steps WHERE tenant_id=r.tenant_id AND run_id=r.id),0)
        + coalesce((SELECT sum(octet_length(prompt::text)) FROM run_approvals WHERE tenant_id=r.tenant_id AND run_id=r.id),0)
        + coalesce((SELECT sum(octet_length(output::text)) FROM subflow_calls WHERE tenant_id=r.tenant_id AND parent_run_id=r.id),0)
$$;
CREATE FUNCTION invalidate_snapshot() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    NEW.snapshot_bytes=NULL;
    RETURN NEW;
END $$;
CREATE TRIGGER invalidate_snapshot BEFORE UPDATE OF status,input,definition,response,settings,variables,error ON runs
FOR EACH ROW EXECUTE FUNCTION invalidate_snapshot();

CREATE FUNCTION invalidate_snapshot_child() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE owner_id uuid; run_key uuid;
BEGIN
    IF TG_OP='DELETE' THEN
        owner_id=OLD.tenant_id;
        IF TG_ARGV[0]='parent' THEN run_key=OLD.parent_run_id; ELSE run_key=OLD.run_id; END IF;
    ELSE
        owner_id=NEW.tenant_id;
        IF TG_ARGV[0]='parent' THEN run_key=NEW.parent_run_id; ELSE run_key=NEW.run_id; END IF;
    END IF;
    UPDATE runs SET snapshot_bytes=NULL WHERE tenant_id=owner_id AND id=run_key AND snapshot_bytes IS NOT NULL;
    RETURN NULL;
END $$;
DO $$
DECLARE parent text;
BEGIN
    FOREACH parent IN ARRAY ARRAY['node_runs','node_run_outputs','run_trace_segments','binary_objects','agent_steps','run_approvals'] LOOP
        EXECUTE format('CREATE TRIGGER invalidate_size AFTER INSERT OR UPDATE OR DELETE ON %I
            FOR EACH ROW EXECUTE FUNCTION invalidate_snapshot_child()',parent);
    END LOOP;
END $$;
CREATE TRIGGER invalidate_size AFTER INSERT OR UPDATE OR DELETE ON subflow_calls
FOR EACH ROW EXECUTE FUNCTION invalidate_snapshot_child('parent');
