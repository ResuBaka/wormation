-- One-way cutover, deliberately separate from expanding the schema. Activate
-- only while all application connections are drained. A downgrade must use
-- the pre-cutover backup, not merely unset an environment variable.
CREATE TABLE node_behavior_epoch (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    activated_at timestamptz NOT NULL DEFAULT now()
);

CREATE FUNCTION guard_behavior_epoch() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF current_setting('wormation.behavior_epoch', true) IS DISTINCT FROM '1' THEN
        RAISE EXCEPTION 'incompatible Wormation replica; upgrade before accessing versioned workflows';
    END IF;
    IF TG_OP = 'DELETE' THEN RETURN OLD; END IF;
    RETURN NEW;
END $$;

CREATE FUNCTION guard_unversioned_definition() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.definition @? '$.nodes[*].behaviorVersion' THEN
        RAISE EXCEPTION 'node behavior versions require a coordinated cutover';
    END IF;
    RETURN NEW;
END $$;

CREATE TRIGGER legacy_definition BEFORE INSERT OR UPDATE OF definition ON flows
    FOR EACH ROW EXECUTE FUNCTION guard_unversioned_definition();
CREATE TRIGGER legacy_definition BEFORE INSERT OR UPDATE OF definition ON flow_versions
    FOR EACH ROW EXECUTE FUNCTION guard_unversioned_definition();
CREATE TRIGGER legacy_definition BEFORE INSERT OR UPDATE OF definition ON runs
    FOR EACH ROW EXECUTE FUNCTION guard_unversioned_definition();

CREATE FUNCTION activate_node_behavior_versions() RETURNS void LANGUAGE plpgsql AS $$
BEGIN
    LOCK TABLE node_behavior_epoch IN ACCESS EXCLUSIVE MODE;
    IF EXISTS (SELECT FROM node_behavior_epoch) THEN RETURN; END IF;
    LOCK TABLE flows, flow_versions, runs, worker_registrations IN ACCESS EXCLUSIVE MODE NOWAIT;
    IF EXISTS (SELECT FROM worker_registrations WHERE NOT stopped AND last_seen_at > now() - interval '2 minutes')
       OR EXISTS (SELECT FROM runs WHERE status = 'running') THEN
        RAISE EXCEPTION 'drain workers and running executions first';
    END IF;
    DROP TRIGGER legacy_definition ON flows;
    DROP TRIGGER legacy_definition ON flow_versions;
    DROP TRIGGER legacy_definition ON runs;
    CREATE TRIGGER behavior_epoch BEFORE INSERT OR UPDATE OR DELETE ON flows
        FOR EACH ROW EXECUTE FUNCTION guard_behavior_epoch();
    CREATE TRIGGER behavior_epoch BEFORE INSERT OR UPDATE OR DELETE ON flow_versions
        FOR EACH ROW EXECUTE FUNCTION guard_behavior_epoch();
    CREATE TRIGGER behavior_epoch BEFORE INSERT OR UPDATE OR DELETE ON flow_package_releases
        FOR EACH ROW EXECUTE FUNCTION guard_behavior_epoch();
    CREATE TRIGGER behavior_epoch BEFORE INSERT OR UPDATE OF status, definition OR DELETE ON runs
        FOR EACH ROW EXECUTE FUNCTION guard_behavior_epoch();
    CREATE TRIGGER behavior_epoch BEFORE INSERT OR UPDATE ON worker_registrations
        FOR EACH ROW EXECUTE FUNCTION guard_behavior_epoch();
    INSERT INTO node_behavior_epoch DEFAULT VALUES;
END $$;
REVOKE ALL ON FUNCTION activate_node_behavior_versions() FROM PUBLIC;

-- Administrative inventory only. Expand one definition at a time inside
-- Postgres; do not send configurations, payloads or credentials to clients.
CREATE FUNCTION node_behavior_references(owner_id uuid)
RETURNS TABLE(source text, kind text, behavior bigint, uses bigint)
LANGUAGE sql STABLE AS $$
    WITH documents AS (
        SELECT 'draft' AS scope, definition FROM flows WHERE tenant_id = owner_id
        UNION ALL
        SELECT CASE WHEN v.version = f.published_version THEN 'published' ELSE 'history' END, v.definition
        FROM flow_versions v JOIN flows f ON f.tenant_id = v.tenant_id AND f.id = v.flow_id
        WHERE v.tenant_id = owner_id
        UNION ALL
        SELECT 'run:' || status::text, definition FROM runs WHERE tenant_id = owner_id
        UNION ALL
        SELECT 'package', member->'definition'
        FROM flow_package_releases r
        CROSS JOIN LATERAL jsonb_array_elements(NULLIF(r.artifact,'')::jsonb->'members') member
        WHERE r.tenant_id = owner_id
    )
    SELECT scope, node->>'type', (node->>'behaviorVersion')::bigint, count(*)
    FROM documents CROSS JOIN LATERAL jsonb_array_elements(definition->'nodes') node
    GROUP BY 1,2,3
$$;
