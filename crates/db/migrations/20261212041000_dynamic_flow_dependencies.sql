ALTER TABLE subflow_calls ADD COLUMN target_flow_id uuid;

CREATE OR REPLACE FUNCTION rustmation_flow_call_targets(definition jsonb)
RETURNS TABLE (target text, call_sites bigint)
LANGUAGE sql IMMUTABLE PARALLEL SAFE AS $$
    SELECT calls.target, count(*)
    FROM jsonb_array_elements(definition->'nodes') AS nodes(node)
    CROSS JOIN LATERAL (
        SELECT DISTINCT CASE WHEN pg_input_is_valid(id, 'uuid') THEN (id::uuid)::text ELSE id END AS target
        FROM (
            SELECT node->'config'->>'flowId' AS id
            WHERE node->'config'->>'mode' IS DISTINCT FROM 'dynamic'
            UNION ALL
            SELECT entry->>'value'
            FROM jsonb_array_elements(
                CASE WHEN node->'config'->>'mode' = 'dynamic'
                       AND jsonb_typeof(node->'config'->'targets') = 'array'
                     THEN node->'config'->'targets' ELSE '[]'::jsonb END
            ) AS aliases(entry)
        ) ids WHERE nullif(btrim(id), '') IS NOT NULL
    ) calls
    WHERE node->>'type' = 'core.executeFlow' AND node->'disabled' IS DISTINCT FROM 'true'::jsonb
    GROUP BY calls.target
$$;
