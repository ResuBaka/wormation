ALTER TABLE appearance_defaults
    ADD COLUMN dark_logo_mime_type TEXT,
    ADD COLUMN dark_logo_data BYTEA,
    ADD CONSTRAINT appearance_dark_logo CHECK (
        (dark_logo_mime_type IS NULL AND dark_logo_data IS NULL)
        OR (
            dark_logo_mime_type IS NOT NULL
            AND dark_logo_mime_type IN ('image/jpeg', 'image/png', 'image/webp')
            AND dark_logo_data IS NOT NULL
            AND octet_length(dark_logo_data) BETWEEN 1 AND 524288
        )
    );
