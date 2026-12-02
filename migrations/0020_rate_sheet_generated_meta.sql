-- MPE-401 phase 5: generation-time provenance for index-generated rate
-- sheets. The ladder spec alone does not record which par anchor, margin,
-- or product rate source produced it; those values can change later without
-- regenerating the sheet. Persisting them beside generated_spec lets the
-- admin UI describe the sheet as-generated rather than as-currently-configured.

ALTER TABLE rate_sheets ADD COLUMN generated_meta JSONB;
