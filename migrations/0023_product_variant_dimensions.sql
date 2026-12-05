-- MPE-414 phase 2: complete the product-dimension metadata needed to
-- describe variant execution truthfully. Exact terms and ARM fixed periods
-- landed in 0022; these columns carry the remaining catalog dimensions without
-- making any of them Rust rule branches. ARM margin/cap values remain nullable
-- until source-driven agency catalog phases supply authoritative content.
ALTER TABLE products
    ADD COLUMN product_family TEXT NOT NULL DEFAULT 'unclassified',
    ADD COLUMN investor TEXT,
    ADD COLUMN arm_index TEXT,
    ADD COLUMN arm_margin DOUBLE PRECISION,
    ADD COLUMN arm_cap_family TEXT,
    ADD COLUMN interest_only TEXT NOT NULL DEFAULT 'none';

ALTER TABLE products
    ADD CONSTRAINT products_product_family_nonempty_chk
        CHECK (btrim(product_family) <> ''),
    ADD CONSTRAINT products_arm_margin_chk
        CHECK (arm_margin IS NULL OR (arm_margin >= 0 AND arm_margin < 20)),
    ADD CONSTRAINT products_interest_only_chk
        CHECK (interest_only IN ('none', 'optional', 'required'));

UPDATE products
SET product_family = CASE
    WHEN code LIKE 'JUMBO%' THEN 'jumbo'
    WHEN agency IN ('fnma', 'fhlmc') THEN 'conforming'
    WHEN agency = 'gnma-fha' THEN 'fha'
    WHEN agency = 'gnma-va' THEN 'va'
    WHEN agency = 'gnma-usda' THEN 'usda'
    ELSE 'non-agency'
END
WHERE product_family = 'unclassified';

UPDATE products
SET investor = CASE agency
    WHEN 'fnma' THEN 'fannie-mae'
    WHEN 'fhlmc' THEN 'freddie-mac'
    WHEN 'gnma-fha' THEN 'gnma'
    WHEN 'gnma-va' THEN 'gnma'
    WHEN 'gnma-usda' THEN 'gnma'
    ELSE investor
END
WHERE investor IS NULL;

UPDATE products
SET arm_index = 'SOFR'
WHERE amortization = 'arm'
  AND arm_index IS NULL;
