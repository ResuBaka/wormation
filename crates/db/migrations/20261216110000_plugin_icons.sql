-- Plan 179: tenant packages ship validated SVG icons. `icon` is the package
-- icon reference (a built-in name or `plugin:<name>`), `icons` maps names to
-- validated glyph trees.
ALTER TABLE plugin_versions ADD COLUMN icon text NOT NULL DEFAULT '';
ALTER TABLE plugin_versions ADD COLUMN icons jsonb NOT NULL DEFAULT '{}'::jsonb;
