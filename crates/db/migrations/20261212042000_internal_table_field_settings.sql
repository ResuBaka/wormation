ALTER TABLE internal_tables ADD COLUMN icon text;

ALTER TABLE internal_table_columns
    ADD COLUMN settings jsonb,
    DROP CONSTRAINT internal_table_columns_kind_check,
    ADD CONSTRAINT internal_table_columns_kind_check CHECK (kind IN (
        'int', 'bigint', 'float', 'boolean', 'varchar', 'text', 'json',
        'date', 'datetime', 'timestamp', 'time', 'money', 'link',
        'rating', 'color', 'single_select'
    ));
