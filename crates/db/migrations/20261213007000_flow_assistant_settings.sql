ALTER TABLE assistant_settings ADD COLUMN enabled boolean NOT NULL DEFAULT false;

-- Preserve explicit assistant models and any credential model already in use.
WITH configured AS (
    SELECT s.tenant_id,
           COALESCE(NULLIF(s.model, ''), btrim(c.public_meta->>'model')) AS model
    FROM assistant_settings s
    JOIN credentials c ON c.tenant_id = s.tenant_id AND c.id = s.credential_id
)
UPDATE assistant_settings s
SET enabled = true, model = configured.model
FROM configured
WHERE s.tenant_id = configured.tenant_id AND octet_length(configured.model) BETWEEN 1 AND 200;
