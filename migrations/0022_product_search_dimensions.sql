-- MPE-413 phase 1: product-search dimensions and execution lanes.
-- products.term_months remains the pricing/eligibility term-bucket anchor;
-- exact_term_months is the candidate's actual term. ARM fixed periods and
-- supported underwriting execution paths are catalog metadata so search can
-- build per-product contexts without treating them as borrower facts.
ALTER TABLE products
    ADD COLUMN exact_term_months INTEGER,
    ADD COLUMN arm_initial_fixed_months INTEGER,
    ADD COLUMN execution_paths JSONB NOT NULL DEFAULT '[]'::jsonb;

ALTER TABLE products
    ADD CONSTRAINT products_exact_term_months_chk
        CHECK (exact_term_months IS NULL OR exact_term_months > 0),
    ADD CONSTRAINT products_arm_initial_fixed_months_chk
        CHECK (arm_initial_fixed_months IS NULL OR arm_initial_fixed_months > 0),
    ADD CONSTRAINT products_execution_paths_chk
        CHECK (jsonb_typeof(execution_paths) = 'array');

UPDATE products
SET exact_term_months = CASE
    WHEN code IN ('FNMA20', 'FHLMC20') THEN 240
    WHEN code IN ('FNMA10', 'FHLMC10') THEN 120
    ELSE term_months
END
WHERE exact_term_months IS NULL;

UPDATE products
SET arm_initial_fixed_months = CASE
    WHEN code IN ('FNMA5ARM', 'FHLMC5ARM', 'FHA5ARM', 'VA5ARM') THEN 60
    WHEN code IN ('FNMA7ARM', 'FHLMC7ARM', 'CONV75ARM') THEN 84
    WHEN code IN ('FNMA10ARM', 'FHLMC10ARM') THEN 120
    ELSE arm_initial_fixed_months
END
WHERE amortization = 'arm'
  AND arm_initial_fixed_months IS NULL;

UPDATE products
SET execution_paths = CASE
    WHEN agency = 'fnma' THEN '["du", "manual"]'::jsonb
    WHEN agency = 'fhlmc' THEN '["lpa", "manual"]'::jsonb
    WHEN agency IN ('gnma-fha', 'gnma-va', 'gnma-usda') THEN '["manual", "streamline"]'::jsonb
    ELSE '["manual"]'::jsonb
END
WHERE execution_paths = '[]'::jsonb;
