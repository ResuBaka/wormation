LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

ALTER TABLE trigger_registrations
    DROP CONSTRAINT trigger_registrations_kind_check,
    ADD CONSTRAINT trigger_registrations_kind_check
        CHECK (kind IN ('webhook', 'cron', 'poll', 'github_issues', 'strava_activity'));

CREATE INDEX trigger_strava_route_idx ON trigger_registrations (tenant_id, key)
    WHERE kind = 'strava_activity';

CREATE TABLE strava_athletes (
    tenant_id uuid NOT NULL,
    application_id bigint NOT NULL CHECK (application_id > 0),
    athlete_id bigint NOT NULL CHECK (athlete_id > 0),
    linked_at timestamptz NOT NULL DEFAULT statement_timestamp(),
    PRIMARY KEY (tenant_id, application_id, athlete_id)
) PARTITION BY LIST (tenant_id);

DO $$
DECLARE
    app_schema name := current_schema();
    partition record;
BEGIN
    FOR partition IN
        SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhparent = format('%I.flows', app_schema)::regclass
    LOOP
        EXECUTE format('CREATE TABLE %I.strava_athletes PARTITION OF %I.strava_athletes %s',
            partition.tenant_schema, app_schema, partition.bounds);
    END LOOP;
END
$$;
