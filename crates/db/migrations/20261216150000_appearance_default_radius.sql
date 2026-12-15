ALTER TABLE appearance_defaults
    ALTER COLUMN corner_radius_px SET DEFAULT 6;

-- Existing logo and scheme rows inherited 2px when the radius column was added.
UPDATE appearance_defaults SET corner_radius_px = 6 WHERE corner_radius_px = 2;
