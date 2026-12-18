-- MPE-450 phase 8: products become immutable versioned artifacts.
--
-- Before this migration the products table was the one evaluation input that
-- mutated in place: edits UPDATEd rows, seeds upserted them, and hash-chained
-- audit events were the only governance record. Every other evaluation input
-- already resolves through point-in-time artifact rows keyed
-- (key, status, env, published_at). This migration:
--
--   1. creates product_versions with the exact artifact shape programs use —
--      the full product definition rides in spec JSONB so a published row is
--      a byte-complete reproduction of the product at that instant;
--   2. backfills the current catalog as the published baseline in ALL four
--      lanes. Products historically had no env dimension — evaluation in any
--      lane saw the same catalog — so publishing the baseline everywhere is
--      the exact behavior-preserving resolution;
--   3. slims products to an identity registry (id/code/timestamps) so foreign
--      keys (decisions.product_code, base_product_code, seed references) keep
--      a permanent target even for products later deactivated. The definition
--      columns move into the versioned spec; no parallel mutable read path
--      survives.

CREATE TABLE product_versions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    key TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'draft', -- draft | published
    env TEXT NOT NULL DEFAULT 'dev' CHECK (env IN ('dev', 'qa', 'uat', 'prod')),
    published_at TIMESTAMPTZ,
    publication_id UUID REFERENCES publications (id),
    spec JSONB NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT product_versions_published_at CHECK (status <> 'published' OR published_at IS NOT NULL),
    CONSTRAINT product_versions_spec_object_chk CHECK (jsonb_typeof(spec) = 'object')
);

CREATE UNIQUE INDEX uniq_product_versions_draft ON product_versions (key) WHERE status = 'draft';
CREATE UNIQUE INDEX uniq_product_versions_pub ON product_versions (key, publication_id) WHERE status = 'published';
CREATE INDEX idx_product_versions_resolution ON product_versions (env, key, status, published_at DESC);

-- Baseline backfill: one publication per lane, every current catalog row
-- stamped as its published row in that lane. The spec preserves every
-- definition column verbatim under camelCase keys — the same keying the
-- product-search request/response contract already uses.
DO $$
DECLARE
    lane TEXT;
    pub_id UUID;
    stamp TIMESTAMPTZ := now();
BEGIN
    IF EXISTS (SELECT 1 FROM products) THEN
        FOR lane IN SELECT unnest(ARRAY['dev', 'qa', 'uat', 'prod'])
        LOOP
            INSERT INTO publications (label, env, published_at)
            VALUES ('Product catalog baseline (migration 0028)', lane, stamp)
            RETURNING id INTO pub_id;

            INSERT INTO product_versions
                (key, status, env, published_at, publication_id, spec)
            SELECT
                p.code,
                'published',
                lane,
                stamp,
                pub_id,
                jsonb_strip_nulls(jsonb_build_object(
                    'name', p.name,
                    'description', p.description,
                    'loanType', p.loan_type,
                    'amortization', p.amortization,
                    'termMonths', p.term_months,
                    'exactTermMonths', p.exact_term_months,
                    'armInitialFixedMonths', p.arm_initial_fixed_months,
                    'active', p.active,
                    'agency', p.agency,
                    'executionPaths', p.execution_paths,
                    'productFamily', p.product_family,
                    'investor', p.investor,
                    'armIndex', p.arm_index,
                    'armMargin', p.arm_margin,
                    'armCapFamily', p.arm_cap_family,
                    'interestOnly', p.interest_only,
                    'catalogLane', p.catalog_lane,
                    'rateSheetKey', p.rate_sheet_key,
                    'prevalidation', p.prevalidation,
                    'eligibilityBase', p.eligibility_base,
                    'mndLabel', p.mnd_label,
                    'baseProductCode', p.base_product_code,
                    'rateAdjustment', p.rate_adjustment,
                    'margin', p.margin
                ))
            FROM products p;
        END LOOP;
    END IF;
END $$;

-- The registry keeps identity only. Definition columns are gone so no
-- mutable parallel read path can silently diverge from the versioned
-- catalog; anything still reading them fails loudly in testing rather than
-- drifting in production.
ALTER TABLE products
    DROP COLUMN name,
    DROP COLUMN loan_type,
    DROP COLUMN amortization,
    DROP COLUMN term_months,
    DROP COLUMN description,
    DROP COLUMN active,
    DROP COLUMN mnd_label,
    DROP COLUMN rate_adjustment,
    DROP COLUMN eligibility_base,
    DROP COLUMN agency,
    DROP COLUMN margin,
    DROP COLUMN exact_term_months,
    DROP COLUMN arm_initial_fixed_months,
    DROP COLUMN execution_paths,
    DROP COLUMN product_family,
    DROP COLUMN investor,
    DROP COLUMN arm_index,
    DROP COLUMN arm_margin,
    DROP COLUMN arm_cap_family,
    DROP COLUMN interest_only,
    DROP COLUMN catalog_lane,
    DROP COLUMN rate_sheet_key,
    DROP COLUMN prevalidation;

-- base_product_code was a self-FK on the mutable table; the registry keeps
-- no definition columns, and publish-time validation owns referential
-- integrity for the versioned spec instead.
ALTER TABLE products DROP COLUMN base_product_code;

-- The sheet-key registration trigger predates versioning and referenced
-- products.name for the display name. The registry carries identity only, so
-- the key itself is the display name until an operator edits the registry
-- row directly.
CREATE OR REPLACE FUNCTION register_product_rate_sheet_key()
RETURNS trigger AS $$
BEGIN
    INSERT INTO rate_sheet_keys (key, display_name)
    VALUES (NEW.code, NEW.code)
    ON CONFLICT (key) DO NOTHING;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;
