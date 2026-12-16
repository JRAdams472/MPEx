-- MPE-444 phase 3: conservative machine-readable catalog prevalidation.
-- Product rows already own execution/catalog dimensions outside the immutable
-- artifact stores; categorical product restrictions belong with that catalog
-- metadata. Overlay-owned restrictions use the versioned program artifact's
-- first-class prevalidation field instead.
ALTER TABLE products
    ADD COLUMN prevalidation JSONB;

ALTER TABLE products
    ADD CONSTRAINT products_prevalidation_object_chk
        CHECK (prevalidation IS NULL OR jsonb_typeof(prevalidation) = 'object');
