CREATE TABLE custom_color_schemes (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name TEXT NOT NULL CHECK (char_length(btrim(name)) BETWEEN 1 AND 60),
    mode TEXT NOT NULL CHECK (mode IN ('light', 'dark')),
    tokens JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX custom_color_schemes_mode_lower_name_idx
    ON custom_color_schemes (mode, lower(name));

ALTER TABLE appearance_defaults
    ADD COLUMN light_custom_scheme_id UUID REFERENCES custom_color_schemes(id) ON DELETE SET NULL,
    ADD COLUMN dark_custom_scheme_id UUID REFERENCES custom_color_schemes(id) ON DELETE SET NULL;

-- Allow non-flow assistant jobs (such as AI color scheme generation) to run through the
-- existing worker-executed, tenant-budgeted assistant_jobs queue.
ALTER TABLE assistant_jobs
    ALTER COLUMN flow_id DROP NOT NULL,
    ADD COLUMN kind TEXT NOT NULL DEFAULT 'flow' CHECK (kind IN ('flow', 'color_scheme')),
    ADD CONSTRAINT assistant_jobs_kind_flow_check CHECK (
        (kind = 'flow' AND flow_id IS NOT NULL)
        OR (kind <> 'flow' AND flow_id IS NULL)
    );
