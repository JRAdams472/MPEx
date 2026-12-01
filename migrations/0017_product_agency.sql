-- MPE-364: agency dimension on products. Conventional execution splits
-- FNMA/FHLMC; government products identify their GNMA backing program.
-- `non-agency` covers jumbo/portfolio rows. This is catalog metadata plus
-- eval context (`product.agency`) — program appliesTo filtering uses it.
ALTER TABLE products ADD COLUMN agency TEXT NOT NULL DEFAULT 'non-agency';
ALTER TABLE products ADD CONSTRAINT products_agency_check
  CHECK (agency IN ('fnma', 'fhlmc', 'gnma-fha', 'gnma-va', 'gnma-usda', 'non-agency'));

UPDATE products SET agency = 'fnma' WHERE loan_type = 'conventional';
UPDATE products SET agency = 'gnma-fha' WHERE loan_type = 'fha';
UPDATE products SET agency = 'gnma-va' WHERE loan_type = 'va';
UPDATE products SET agency = 'gnma-usda' WHERE loan_type = 'usda';
