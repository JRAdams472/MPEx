-- MPE-343: products gain eligibility_base — the full decision key of the
-- shared base eligibility decision (e.g. 'eligibility.base.conventionalFixed')
-- composed with the product's own thin decision at eval time. NULL = no base;
-- the product decision alone decides (legacy behavior).
ALTER TABLE products ADD COLUMN eligibility_base text;
