LOCK TABLE tenants IN SHARE ROW EXCLUSIVE MODE;

CREATE TABLE workflow_conversations (
    tenant_id uuid NOT NULL,
    id uuid NOT NULL,
    user_id uuid NOT NULL,
    flow_id uuid NOT NULL,
    updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    expires_at timestamptz NOT NULL DEFAULT clock_timestamp() + interval '30 days',
    PRIMARY KEY (tenant_id, id),
    FOREIGN KEY (tenant_id, user_id) REFERENCES memberships (tenant_id, user_id) ON DELETE CASCADE,
    FOREIGN KEY (tenant_id, flow_id) REFERENCES flows (tenant_id, id) ON DELETE CASCADE
) PARTITION BY LIST (tenant_id);

CREATE INDEX workflow_conversations_by_user
    ON workflow_conversations (tenant_id, user_id, updated_at DESC, id DESC);
CREATE INDEX workflow_conversations_by_flow ON workflow_conversations (tenant_id, flow_id);
CREATE INDEX workflow_conversations_expiry ON workflow_conversations (expires_at);

CREATE TABLE workflow_chat_turns (
    tenant_id uuid NOT NULL,
    conversation_id uuid NOT NULL,
    id uuid NOT NULL,
    turn integer NOT NULL CHECK (turn BETWEEN 1 AND 32),
    run_id uuid NOT NULL, -- Transcript remains available after run retention.
    reply_node text NOT NULL,
    message text NOT NULL CHECK (octet_length(message) BETWEEN 1 AND 8192),
    reply text CHECK (octet_length(reply) BETWEEN 1 AND 16384),
    status run_status NOT NULL DEFAULT 'queued' CHECK (status IN ('queued', 'succeeded', 'failed', 'cancelled')),
    created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    PRIMARY KEY (tenant_id, conversation_id, id),
    UNIQUE (tenant_id, conversation_id, turn),
    UNIQUE (tenant_id, run_id),
    FOREIGN KEY (tenant_id, conversation_id) REFERENCES workflow_conversations (tenant_id, id) ON DELETE CASCADE,
    CHECK ((status = 'succeeded') = (reply IS NOT NULL))
) PARTITION BY LIST (tenant_id);

DO $$
DECLARE
    app_schema name := current_schema();
    partition record;
    parent text;
BEGIN
    FOR partition IN
        SELECT n.nspname AS tenant_schema, pg_get_expr(c.relpartbound, c.oid) AS bounds
        FROM pg_inherits i
        JOIN pg_class c ON c.oid = i.inhrelid
        JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE i.inhparent = format('%I.flows', app_schema)::regclass
    LOOP
        FOREACH parent IN ARRAY ARRAY['workflow_conversations', 'workflow_chat_turns'] LOOP
            EXECUTE format('CREATE TABLE %I.%I PARTITION OF %I.%I %s',
                partition.tenant_schema, parent, app_schema, parent, partition.bounds);
        END LOOP;
    END LOOP;
END
$$;

-- Capture the configured reply before the execution-data policy can remove it.
-- All terminal paths, including cancellation before the worker claims the run,
-- record a transcript outcome in the same transaction as the run transition.
CREATE FUNCTION collect_workflow_chat_reply() RETURNS trigger AS $$
DECLARE
    reply_text text;
BEGIN
    IF NEW.status = 'succeeded' THEN
        SELECT o.items -> 0 ->> 'text' INTO reply_text
        FROM workflow_chat_turns t
        JOIN node_run_outputs o ON o.tenant_id = t.tenant_id AND o.run_id = t.run_id
            AND o.node_id = t.reply_node AND o.port = 'main'
        WHERE t.tenant_id = NEW.tenant_id AND t.run_id = NEW.id
            AND o.item_count = 1 AND jsonb_typeof(o.items -> 0 -> 'text') = 'string'
            AND octet_length(o.items -> 0 ->> 'text') BETWEEN 1 AND 16384;
    END IF;
    UPDATE workflow_chat_turns
    SET reply = reply_text,
        status = CASE WHEN NEW.status = 'succeeded' AND reply_text IS NULL
                      THEN 'failed'::run_status ELSE NEW.status END
    WHERE tenant_id = NEW.tenant_id AND run_id = NEW.id AND status = 'queued';
    RETURN NEW;
END
$$ LANGUAGE plpgsql;

CREATE TRIGGER runs_collect_workflow_chat_reply
    BEFORE UPDATE OF status ON runs
    FOR EACH ROW WHEN (NEW.trigger = 'conversation' AND OLD.status IS DISTINCT FROM NEW.status
        AND NEW.status IN ('succeeded', 'failed', 'cancelled'))
    EXECUTE FUNCTION collect_workflow_chat_reply();
