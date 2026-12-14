-- Missing keys inherit. JSON null means unlimited revisions / disabled budget.
CREATE FUNCTION valid_history_limits(doc jsonb, tenant_scope boolean)
RETURNS boolean LANGUAGE sql IMMUTABLE STRICT AS $$
    SELECT jsonb_typeof(doc) = 'object' AND NOT EXISTS (
        SELECT FROM jsonb_each(doc) AS p(k,v)
        WHERE NOT CASE
          WHEN k NOT IN ('successDays','failureDays','successCount','failureCount','revisions','flowMB')
               AND NOT (tenant_scope AND k='tenantGB') THEN false
          WHEN v='null' THEN k IN ('revisions','flowMB','tenantGB')
          WHEN jsonb_typeof(v) <> 'number' OR v::text !~ '^[1-9][0-9]*$' THEN false
          ELSE v::numeric <= CASE WHEN k LIKE '%Days' THEN 3650 ELSE 2147483647 END
        END
    )
$$;
ALTER TABLE tenant_settings
    ADD COLUMN history_limits jsonb NOT NULL DEFAULT '{}' CHECK(valid_history_limits(history_limits,true)),
    ADD COLUMN history_revision bigint NOT NULL DEFAULT 0,
    ADD COLUMN legacy_history boolean NOT NULL DEFAULT false;
INSERT INTO tenant_settings(tenant_id,legacy_history)
SELECT id,true FROM tenants ON CONFLICT (tenant_id) DO UPDATE SET legacy_history=true;
ALTER TABLE flows
    ADD COLUMN history_limits jsonb NOT NULL DEFAULT '{}' CHECK(valid_history_limits(history_limits,false)),
    ADD COLUMN history_revision bigint NOT NULL DEFAULT 0;

ALTER TABLE runs DROP CONSTRAINT runs_flow_version_fk;
CREATE FUNCTION check_run_revision() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.retry_of IS NOT NULL AND EXISTS (
        SELECT FROM runs WHERE tenant_id=NEW.tenant_id AND flow_id=NEW.flow_id
        AND id=NEW.retry_of AND flow_version=NEW.flow_version AND definition=NEW.definition
    ) THEN RETURN NEW; END IF;
    PERFORM FROM flow_versions WHERE tenant_id=NEW.tenant_id AND flow_id=NEW.flow_id
        AND version=NEW.flow_version FOR KEY SHARE;
    IF NOT FOUND THEN RAISE EXCEPTION 'missing flow revision' USING ERRCODE='23503'; END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER check_run_revision BEFORE INSERT OR UPDATE OF flow_version,flow_id ON runs
FOR EACH ROW WHEN (NEW.flow_version IS NOT NULL) EXECUTE FUNCTION check_run_revision();

CREATE TABLE execution_facts (
    tenant_id uuid NOT NULL, run_id uuid NOT NULL, flow_id uuid NOT NULL,
    created_at timestamptz NOT NULL, trigger text NOT NULL, status run_status NOT NULL,
    duration_us bigint, PRIMARY KEY(tenant_id,run_id),
    FOREIGN KEY(tenant_id,flow_id) REFERENCES flows(tenant_id,id) ON DELETE CASCADE
) PARTITION BY LIST(tenant_id);
CREATE INDEX facts_time ON execution_facts(tenant_id,created_at);
CREATE INDEX facts_flow_time ON execution_facts(tenant_id,flow_id,created_at);
CREATE TABLE execution_buckets (
    tenant_id uuid NOT NULL, flow_id uuid NOT NULL, trigger text NOT NULL, status run_status NOT NULL,
    resolution text NOT NULL CHECK(resolution IN ('hour','day')), created_at timestamptz NOT NULL,
    executions bigint NOT NULL, samples bigint NOT NULL, total_us numeric(38,0) NOT NULL,
    min_us bigint, max_us bigint,
    PRIMARY KEY(tenant_id,flow_id,trigger,status,resolution,created_at),
    FOREIGN KEY(tenant_id,flow_id) REFERENCES flows(tenant_id,id) ON DELETE CASCADE
) PARTITION BY LIST(tenant_id);
CREATE INDEX buckets_time ON execution_buckets(tenant_id,created_at);
DO $$
DECLARE part record; parent text;
BEGIN
    FOR part IN SELECT n.nspname,pg_get_expr(c.relpartbound,c.oid) AS bounds
        FROM pg_inherits i JOIN pg_class c ON c.oid=i.inhrelid
        JOIN pg_namespace n ON n.oid=c.relnamespace WHERE i.inhparent='flows'::regclass
    LOOP
        FOREACH parent IN ARRAY ARRAY['execution_facts','execution_buckets'] LOOP
            EXECUTE format('CREATE TABLE %I.%I PARTITION OF %I.%I %s',
                part.nspname,parent,current_schema(),parent,part.bounds);
        END LOOP;
    END LOOP;
END $$;

CREATE FUNCTION compact_execution_history(as_of timestamptz, batch_size integer)
RETURNS void LANGUAGE plpgsql SET timezone='UTC' AS $$
BEGIN
    WITH selected AS (
        SELECT tenant_id,run_id FROM execution_facts
        WHERE created_at < date_trunc('hour',as_of-interval '30 days')
        ORDER BY created_at LIMIT batch_size FOR UPDATE SKIP LOCKED
    ), facts AS (
        DELETE FROM execution_facts f USING selected s WHERE f.tenant_id=s.tenant_id AND f.run_id=s.run_id
        RETURNING f.*
    ), hours AS (
        SELECT tenant_id,flow_id,trigger,status,resolution,created_at FROM execution_buckets
        WHERE resolution='hour' AND created_at < date_trunc('day',as_of-interval '365 days')
        ORDER BY created_at LIMIT batch_size FOR UPDATE SKIP LOCKED
    ), rolled AS (
        DELETE FROM execution_buckets b USING hours h
        WHERE (b.tenant_id,b.flow_id,b.trigger,b.status,b.resolution,b.created_at)=
              (h.tenant_id,h.flow_id,h.trigger,h.status,h.resolution,h.created_at) RETURNING b.*
    ), contributions AS (
        SELECT tenant_id,flow_id,trigger,status,
            CASE WHEN created_at < date_trunc('day',as_of-interval '365 days') THEN 'day' ELSE 'hour' END AS tier,
            created_at,1 AS executions,(duration_us IS NOT NULL)::int AS samples,
            coalesce(duration_us,0) AS total_us,duration_us AS min_us,duration_us AS max_us FROM facts
        UNION ALL
        SELECT tenant_id,flow_id,trigger,status,'day',created_at,executions,samples,total_us,min_us,max_us FROM rolled
    )
    INSERT INTO execution_buckets AS b
    SELECT tenant_id,flow_id,trigger,status,tier,date_trunc(tier,created_at),
        sum(executions),sum(samples),sum(total_us),min(min_us),max(max_us)
    FROM contributions GROUP BY 1,2,3,4,5,6
    ON CONFLICT(tenant_id,flow_id,trigger,status,resolution,created_at) DO UPDATE SET
        executions=b.executions+excluded.executions,samples=b.samples+excluded.samples,
        total_us=b.total_us+excluded.total_us,min_us=least(b.min_us,excluded.min_us),
        max_us=greatest(b.max_us,excluded.max_us);
END $$;
