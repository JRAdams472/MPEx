-- MPE-346: backfill shared eligibility-base wiring for seed-managed products.
-- Migration 0009 pre-inserted VA30 before the seed file gained
-- eligibility_base in MPE-343, and seeds use ON CONFLICT DO NOTHING — fresh
-- databases otherwise leave VA30 without a base decision. With exact-term
-- product decisions removed in phase 5, that row must compose against the
-- shared VA base like every other product. NULL-only backfill preserves any
-- deliberate environment-specific override.
UPDATE products
SET eligibility_base = CASE code
    WHEN 'CONV30' THEN 'eligibility.base.conventionalFixed'
    WHEN 'CONV15' THEN 'eligibility.base.conventionalFixed'
    WHEN 'CONV75ARM' THEN 'eligibility.base.conventionalArm'
    WHEN 'FHA30' THEN 'eligibility.base.fha'
    WHEN 'FHA15' THEN 'eligibility.base.fha'
    WHEN 'VA30' THEN 'eligibility.base.va'
    WHEN 'JUMBO30' THEN 'eligibility.base.jumbo'
END
WHERE eligibility_base IS NULL
  AND code IN ('CONV30', 'CONV15', 'CONV75ARM', 'FHA30', 'FHA15', 'VA30', 'JUMBO30');
