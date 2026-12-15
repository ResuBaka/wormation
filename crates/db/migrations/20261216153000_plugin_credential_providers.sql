-- Data-only releases cannot be activated. The pin names an immutable
-- provider contract; the FK also pins this tenant's exact installation.
ALTER TABLE plugin_versions
    ADD COLUMN provider_pin text,
    ADD COLUMN provider_installation uuid,
    ADD FOREIGN KEY (tenant_id, provider_installation)
        REFERENCES plugin_versions (tenant_id, installation),
    DROP CONSTRAINT plugin_versions_kinds_check,
    DROP CONSTRAINT plugin_versions_component_check,
    ADD CONSTRAINT plugin_versions_payload CHECK (
        (cardinality(kinds) = 0 AND octet_length(component) = 0
         AND provider_pin IS NOT NULL AND provider_installation IS NULL
         AND NOT enabled AND cardinality(approved_types) = 0)
        OR
        (cardinality(kinds) BETWEEN 1 AND 64 AND octet_length(component) BETWEEN 1 AND 25165824
         AND (provider_pin IS NULL) = (provider_installation IS NULL))
    );

CREATE UNIQUE INDEX plugin_provider_pin ON plugin_versions (tenant_id, provider_pin)
    WHERE cardinality(kinds) = 0;
CREATE INDEX plugin_provider_dependents ON plugin_versions (tenant_id, provider_installation)
    WHERE provider_installation IS NOT NULL;

-- A saved credential may outlive its originating consumer. Keep its provider
-- alive independently of links and retain its pin in the contract snapshot.
ALTER TABLE credentials ADD COLUMN provider_installation uuid,
    ADD FOREIGN KEY (tenant_id, provider_installation)
        REFERENCES plugin_versions (tenant_id, installation);
CREATE INDEX credential_provider_dependents ON credentials (tenant_id, provider_installation)
    WHERE provider_installation IS NOT NULL;

CREATE OR REPLACE FUNCTION capture_plugin_contract() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
    SELECT plugin_contract(p, NEW.type) || jsonb_build_object('provider_pin', p.provider_pin),
           p.provider_installation
      INTO NEW.plugin_contract, NEW.provider_installation
      FROM plugin_versions p
     WHERE p.tenant_id = NEW.tenant_id AND p.credential_recipes ? NEW.type
       AND cardinality(p.kinds) > 0;
    RETURN NEW;
END $$;
