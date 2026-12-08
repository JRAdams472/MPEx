-- MPE-424 phase 12: first-class non-agency investor catalog metadata.
-- Investor rows are catalog metadata, not executable rules. Executable
-- eligibility/pricing content remains immutable decisions/programs/matrices/
-- rate sheets in the normal draft -> publish -> promote lifecycle.
CREATE TABLE investors (
    code TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('agency', 'investor', 'tenant')),
    owner TEXT NOT NULL DEFAULT 'platform',
    content_class TEXT NOT NULL CHECK (content_class IN ('production', 'representative', 'synthetic')),
    active BOOLEAN NOT NULL DEFAULT TRUE,
    notes TEXT NOT NULL DEFAULT '',
    metadata JSONB NOT NULL DEFAULT '{}'::jsonb,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT investors_name_nonempty_chk CHECK (btrim(name) <> ''),
    CONSTRAINT investors_owner_nonempty_chk CHECK (btrim(owner) <> ''),
    CONSTRAINT investors_metadata_object_chk CHECK (jsonb_typeof(metadata) = 'object')
);

-- Products normally use a same-keyed rate sheet. Investor catalogs may share
-- a versioned sheet across several products; NULL preserves the existing
-- product-code association.
ALTER TABLE products
    ADD COLUMN rate_sheet_key TEXT;

ALTER TABLE products
    ADD CONSTRAINT products_rate_sheet_key_nonempty_chk
        CHECK (rate_sheet_key IS NULL OR btrim(rate_sheet_key) <> '');

-- Preserve migrated catalogs even when they already carry tenant/investor
-- codes unknown to the platform seed. Unknown codes are representative until
-- an owner reviews and reclassifies them; the well-known agency execution
-- owners are explicit production registry rows.
INSERT INTO investors (code, name, kind, owner, content_class, active, notes, metadata)
SELECT DISTINCT investor, investor, 'investor', 'platform', 'representative', true,
       'Migrated pre-existing investor code pending owner review.',
       jsonb_build_object('migrationStatus','pre-existing-unreviewed')
FROM products
WHERE investor IS NOT NULL
ON CONFLICT (code) DO NOTHING;

INSERT INTO investors (code, name, kind, owner, content_class, active, notes, metadata) VALUES
('fannie-mae','Fannie Mae','agency','platform','production',true,'Agency execution owner for FNMA products.','{}'::jsonb),
('freddie-mac','Freddie Mac','agency','platform','production',true,'Agency execution owner for FHLMC products.','{}'::jsonb),
('gnma','Ginnie Mae government programs','agency','platform','production',true,'Government execution owner dimension for FHA/VA/USDA products.','{}'::jsonb)
ON CONFLICT (code) DO UPDATE SET
    name = EXCLUDED.name,
    kind = EXCLUDED.kind,
    owner = EXCLUDED.owner,
    content_class = EXCLUDED.content_class,
    active = EXCLUDED.active,
    notes = EXCLUDED.notes,
    metadata = EXCLUDED.metadata,
    updated_at = now();

ALTER TABLE products
    ADD CONSTRAINT products_investor_fkey
        FOREIGN KEY (investor) REFERENCES investors (code);

CREATE INDEX idx_products_investor ON products (investor);

-- Rate-sheet keys are catalog-owned identities. Before phase 12 the sheet
-- key itself referenced products(code), which made shared investor sheets
-- impossible. Register every pre-existing sheet key, then retarget the sheet
-- foreign key at the registry. Historical rows stay in place; this changes
-- only the association invariant for future writes.
CREATE TABLE rate_sheet_keys (
    key TEXT PRIMARY KEY,
    display_name TEXT NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT rate_sheet_keys_display_name_nonempty_chk CHECK (btrim(display_name) <> '')
);

INSERT INTO rate_sheet_keys (key, display_name)
SELECT key, key
FROM (
    SELECT DISTINCT key FROM rate_sheets
    UNION
    SELECT code AS key FROM products
) existing_keys
ON CONFLICT (key) DO NOTHING;

ALTER TABLE products
    ADD CONSTRAINT products_rate_sheet_key_fkey
        FOREIGN KEY (rate_sheet_key) REFERENCES rate_sheet_keys (key);

ALTER TABLE rate_sheets
    DROP CONSTRAINT rate_sheets_key_fkey;

ALTER TABLE rate_sheets
    ADD CONSTRAINT rate_sheets_key_fkey
        FOREIGN KEY (key) REFERENCES rate_sheet_keys (key);

-- Product-code sheets remain the default association. Registering product
-- codes automatically preserves that legacy contract for seed/importer rows;
-- shared investor keys are still created explicitly before use.
CREATE OR REPLACE FUNCTION register_product_rate_sheet_key()
RETURNS trigger AS $$
BEGIN
    INSERT INTO rate_sheet_keys (key, display_name)
    VALUES (NEW.code, NEW.name)
    ON CONFLICT (key) DO NOTHING;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER products_register_rate_sheet_key
    AFTER INSERT ON products
    FOR EACH ROW
    EXECUTE FUNCTION register_product_rate_sheet_key();
