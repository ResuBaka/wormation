ALTER TABLE appearance_defaults
    ADD COLUMN corner_radius_px INTEGER NOT NULL DEFAULT 2
    CHECK (corner_radius_px IN (0, 2, 4, 6, 8));
