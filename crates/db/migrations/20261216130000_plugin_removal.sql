-- Serialize a new node pin with removal. A writer that waited for a delete
-- must not commit a draft, restore, or queued run for a missing artifact.
CREATE FUNCTION guard_tenant_plugin_pins() RETURNS trigger
LANGUAGE plpgsql SET search_path FROM CURRENT AS $$
DECLARE
    pin text;
BEGIN
    FOR pin IN
        SELECT DISTINCT n->>'type' FROM jsonb_array_elements(NEW.definition->'nodes') n
        WHERE n->>'type' LIKE 'tenantpkg.%' ORDER BY 1
    LOOP
        PERFORM 1 FROM plugin_versions
            WHERE tenant_id=NEW.tenant_id AND pin=ANY(kinds) FOR KEY SHARE;
        IF NOT FOUND THEN
            RAISE EXCEPTION USING ERRCODE='23514', CONSTRAINT='plugin_version_removed',
                MESSAGE='Reinstall the pinned plugin version or switch the node before saving or running.';
        END IF;
    END LOOP;
    RETURN NEW;
END $$;

CREATE TRIGGER flows_guard_plugin_pins BEFORE INSERT OR UPDATE OF definition ON flows
    FOR EACH ROW WHEN (NEW.definition @? '$.nodes[*] ? (@.type starts with "tenantpkg.")')
    EXECUTE FUNCTION guard_tenant_plugin_pins();
CREATE TRIGGER versions_guard_plugin_pins BEFORE INSERT OR UPDATE OF definition ON flow_versions
    FOR EACH ROW WHEN (NEW.definition @? '$.nodes[*] ? (@.type starts with "tenantpkg.")')
    EXECUTE FUNCTION guard_tenant_plugin_pins();
CREATE TRIGGER runs_guard_plugin_pins BEFORE INSERT OR UPDATE OF definition ON runs
    FOR EACH ROW WHEN (NEW.definition @? '$.nodes[*] ? (@.type starts with "tenantpkg.")')
    EXECUTE FUNCTION guard_tenant_plugin_pins();
