-- MPE-415 phase 3: separate source-controlled realistic catalog rows from
-- regression-fixture products that tests insert into shared dev databases.
-- The lane is catalog metadata, not an environment promotion lane: default
-- product search scans `live`; callers may explicitly request a test product
-- or select the additive `test` catalog lane for fixture work.
ALTER TABLE products
    ADD COLUMN catalog_lane TEXT NOT NULL DEFAULT 'live';

ALTER TABLE products
    ADD CONSTRAINT products_catalog_lane_chk
        CHECK (catalog_lane IN ('live', 'test'));

-- Existing shared dev databases may already carry these integration-test
-- fixtures. Fresh databases normally will not; the UPDATE is intentionally
-- harmless in that case. Test inserts after this migration also write the
-- lane explicitly so reseeding does not depend on this one-time list.
UPDATE products
SET catalog_lane = 'test'
WHERE code IN (
    'CONV30', 'CONV15', 'CONV75ARM', 'DERV30', 'MANUALX', 'MARGINTEST', 'OVRTEST', 'OVRT30',
    'ENVP', 'P8ETEST', 'P2TEST', 'P4TEST', 'P4PATCH', 'P4BENCH',
    'P45TEST', 'P7CTEST', 'P7DTEST', 'BFBASE', 'BFDERIVED', 'BFMANUAL', 'BFAUDIT'
);
