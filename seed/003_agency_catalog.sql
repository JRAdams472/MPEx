-- MPE-364: representative full agency catalog on the compositional machinery.
-- Values demonstrate published program structure; they are not confidential
-- investor pricing grids. Idempotent draft upserts keep reseeding safe.

INSERT INTO products (code) VALUES
  ('FNMA30'),
  ('FNMA20'),
  ('FNMA15'),
  ('FNMA10'),
  ('FNMA5ARM'),
  ('FNMA7ARM'),
  ('FNMA10ARM'),
  ('FHLMC30'),
  ('FHLMC20'),
  ('FHLMC15'),
  ('FHLMC10'),
  ('FHLMC5ARM'),
  ('FHLMC7ARM'),
  ('FHLMC10ARM'),
  ('FHA5ARM'),
  ('VA15'),
  ('VA5ARM'),
  ('USDA30')
ON CONFLICT (code) DO NOTHING;

INSERT INTO product_versions (key, status, env, spec) VALUES
  ('FNMA30', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 30-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'FNMA conforming fixed, 21-30yr bucket',
      'mndLabel', '30 Yr. Fixed',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fnma',
      'exactTermMonths', 360,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FNMA20', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 20-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'FNMA 20-year fixed riding the 30yr bucket curve',
      'mndLabel', NULL,
      'baseProductCode', 'FNMA30',
      'rateAdjustment', -0.125,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fnma',
      'exactTermMonths', 240,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FNMA15', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 15-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 180,
      'description', 'FNMA conforming fixed, 10-15yr bucket',
      'mndLabel', '15 Yr. Fixed',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fnma',
      'exactTermMonths', 180,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FNMA10', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 10-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 180,
      'description', 'FNMA 10-year fixed riding the 15yr bucket curve',
      'mndLabel', NULL,
      'baseProductCode', 'FNMA15',
      'rateAdjustment', -0.125,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fnma',
      'exactTermMonths', 120,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FNMA5ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 5/6mo SOFR ARM',
      'loanType', 'conventional',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FNMA 5/6mo SOFR ARM',
      'mndLabel', NULL,
      'baseProductCode', 'FNMA7ARM',
      'rateAdjustment', -0.375,
      'eligibilityBase', 'eligibility.base.conventionalArm',
      'agency', 'fnma',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 60,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FNMA7ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 7/6mo SOFR ARM',
      'loanType', 'conventional',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FNMA 7/6mo SOFR ARM',
      'mndLabel', '7/6 SOFR ARM',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.conventionalArm',
      'agency', 'fnma',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 84,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FNMA10ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Fannie Mae 10/6mo SOFR ARM',
      'loanType', 'conventional',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FNMA 10/6mo SOFR ARM',
      'mndLabel', NULL,
      'baseProductCode', 'FNMA7ARM',
      'rateAdjustment', 0.0,
      'eligibilityBase', 'eligibility.base.conventionalArm',
      'agency', 'fnma',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 120,
      'executionPaths', '["du","manual"]'::jsonb
    ))),
  ('FHLMC30', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 30-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'FHLMC conforming fixed, 21-30yr bucket',
      'mndLabel', '30 Yr. Fixed',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fhlmc',
      'exactTermMonths', 360,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHLMC20', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 20-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'FHLMC 20-year fixed riding the 30yr bucket curve',
      'mndLabel', NULL,
      'baseProductCode', 'FHLMC30',
      'rateAdjustment', -0.125,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fhlmc',
      'exactTermMonths', 240,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHLMC15', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 15-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 180,
      'description', 'FHLMC conforming fixed, 10-15yr bucket',
      'mndLabel', '15 Yr. Fixed',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fhlmc',
      'exactTermMonths', 180,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHLMC10', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 10-Year Fixed',
      'loanType', 'conventional',
      'amortization', 'fixed',
      'termMonths', 180,
      'description', 'FHLMC 10-year fixed riding the 15yr bucket curve',
      'mndLabel', NULL,
      'baseProductCode', 'FHLMC15',
      'rateAdjustment', -0.125,
      'eligibilityBase', 'eligibility.base.conventionalFixed',
      'agency', 'fhlmc',
      'exactTermMonths', 120,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHLMC5ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 5/6mo SOFR ARM',
      'loanType', 'conventional',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FHLMC 5/6mo SOFR ARM',
      'mndLabel', NULL,
      'baseProductCode', 'FHLMC7ARM',
      'rateAdjustment', -0.375,
      'eligibilityBase', 'eligibility.base.conventionalArm',
      'agency', 'fhlmc',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 60,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHLMC7ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 7/6mo SOFR ARM',
      'loanType', 'conventional',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FHLMC 7/6mo SOFR ARM',
      'mndLabel', '7/6 SOFR ARM',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.conventionalArm',
      'agency', 'fhlmc',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 84,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHLMC10ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Freddie Mac 10/6mo SOFR ARM',
      'loanType', 'conventional',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FHLMC 10/6mo SOFR ARM',
      'mndLabel', NULL,
      'baseProductCode', 'FHLMC7ARM',
      'rateAdjustment', 0.0,
      'eligibilityBase', 'eligibility.base.conventionalArm',
      'agency', 'fhlmc',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 120,
      'executionPaths', '["lpa","manual"]'::jsonb
    ))),
  ('FHA5ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'FHA 5/1 ARM',
      'loanType', 'fha',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'FHA 5/1 adjustable-rate representative GNMA ARM curve',
      'mndLabel', NULL,
      'baseProductCode', 'FHA30',
      'rateAdjustment', -0.375,
      'eligibilityBase', 'eligibility.base.fha',
      'agency', 'gnma-fha',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 60,
      'executionPaths', '["manual","streamline"]'::jsonb
    ))),
  ('VA15', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'VA 15-Year Fixed',
      'loanType', 'va',
      'amortization', 'fixed',
      'termMonths', 180,
      'description', 'VA-guaranteed fixed-rate, 15y — derived off VA30',
      'mndLabel', NULL,
      'baseProductCode', 'VA30',
      'rateAdjustment', -0.25,
      'eligibilityBase', 'eligibility.base.va',
      'agency', 'gnma-va',
      'exactTermMonths', 180,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["manual","streamline"]'::jsonb
    ))),
  ('VA5ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'VA 5/1 ARM',
      'loanType', 'va',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'VA 5/1 adjustable-rate representative GNMA ARM curve',
      'mndLabel', NULL,
      'baseProductCode', 'VA30',
      'rateAdjustment', -0.375,
      'eligibilityBase', 'eligibility.base.va',
      'agency', 'gnma-va',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 60,
      'executionPaths', '["manual","streamline"]'::jsonb
    ))),
  ('USDA30', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'USDA 30-Year Fixed',
      'loanType', 'usda',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'USDA Section 502 Guaranteed fixed-rate, 30y',
      'mndLabel', '30 Yr. FHA',
      'baseProductCode', NULL,
      'rateAdjustment', 0,
      'eligibilityBase', 'eligibility.base.usda',
      'agency', 'gnma-usda',
      'exactTermMonths', 360,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["manual","streamline"]'::jsonb
    )))
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET
  spec = EXCLUDED.spec,
  updated_at = now();

-- Seed-order normalization: migration 0017 runs before 001_demo.sql on fresh
-- databases, so the original demo rows arrive with the column default. The
-- legacy CONV/JUMBO rows remain non-agency regression fixtures; government
-- rows are part of the real agency catalog.
UPDATE product_versions SET spec = jsonb_set(spec, '{agency}', to_jsonb('non-agency'::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','JUMBO30');
UPDATE product_versions SET spec = jsonb_set(spec, '{catalogLane}', to_jsonb('test'::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM');
UPDATE product_versions SET spec = jsonb_set(spec, '{agency}', to_jsonb('gnma-fha'::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('FHA30','FHA15');
UPDATE product_versions SET spec = jsonb_set(spec, '{agency}', to_jsonb('gnma-va'::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key = 'VA30';

-- Seeded rows can predate the search-dimension columns. Fresh databases insert
-- them after migration 0022, so backfill missing catalog metadata here rather
-- than relying on migration-time rows that do not yet exist. The WHERE list is
-- deliberate: test-lane fixtures are outside the source-controlled catalog.
UPDATE product_versions
SET spec = jsonb_set(spec, '{exactTermMonths}', spec->'termMonths'), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','FHA30','FHA15','VA30','JUMBO30',
  'FNMA30','FNMA20','FNMA15','FNMA10','FNMA5ARM','FNMA7ARM','FNMA10ARM',
  'FHLMC30','FHLMC20','FHLMC15','FHLMC10','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM',
  'FHA5ARM','VA15','VA5ARM','USDA30')
  AND spec->'exactTermMonths' IS NULL;

UPDATE product_versions
SET spec = jsonb_set(spec, '{armInitialFixedMonths}', '84'::jsonb), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','FHA30','FHA15','VA30','JUMBO30',
  'FNMA30','FNMA20','FNMA15','FNMA10','FNMA5ARM','FNMA7ARM','FNMA10ARM',
  'FHLMC30','FHLMC20','FHLMC15','FHLMC10','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM',
  'FHA5ARM','VA15','VA5ARM','USDA30')
  AND key = 'CONV75ARM' AND spec->'armInitialFixedMonths' IS NULL;

UPDATE product_versions
SET spec = jsonb_set(spec, '{executionPaths}', (CASE
      WHEN spec->>'agency' = 'fnma' THEN '["du", "manual"]'::jsonb
      WHEN spec->>'agency' = 'fhlmc' THEN '["lpa", "manual"]'::jsonb
      WHEN spec->>'agency' IN ('gnma-fha', 'gnma-va', 'gnma-usda') THEN '["manual", "streamline"]'::jsonb
      ELSE '["manual"]'::jsonb
    END)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','FHA30','FHA15','VA30','JUMBO30',
  'FNMA30','FNMA20','FNMA15','FNMA10','FNMA5ARM','FNMA7ARM','FNMA10ARM',
  'FHLMC30','FHLMC20','FHLMC15','FHLMC10','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM',
  'FHA5ARM','VA15','VA5ARM','USDA30')
  AND spec->'executionPaths' IS NULL;

UPDATE product_versions
SET spec = jsonb_set(spec, '{productFamily}', to_jsonb((CASE
      WHEN key LIKE 'JUMBO%' THEN 'jumbo'
      WHEN spec->>'agency' IN ('fnma', 'fhlmc') THEN 'conforming'
      WHEN spec->>'agency' = 'gnma-fha' THEN 'fha'
      WHEN spec->>'agency' = 'gnma-va' THEN 'va'
      WHEN spec->>'agency' = 'gnma-usda' THEN 'usda'
      ELSE 'non-agency'
    END)::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','FHA30','FHA15','VA30','JUMBO30',
  'FNMA30','FNMA20','FNMA15','FNMA10','FNMA5ARM','FNMA7ARM','FNMA10ARM',
  'FHLMC30','FHLMC20','FHLMC15','FHLMC10','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM',
  'FHA5ARM','VA15','VA5ARM','USDA30')
  AND (spec->>'productFamily' IS NULL OR spec->>'productFamily' = 'unclassified');

UPDATE product_versions
SET spec = jsonb_set(spec, '{investor}', to_jsonb((CASE spec->>'agency'
      WHEN 'fnma' THEN 'fannie-mae'
      WHEN 'fhlmc' THEN 'freddie-mac'
      WHEN 'gnma-fha' THEN 'gnma'
      WHEN 'gnma-va' THEN 'gnma'
      WHEN 'gnma-usda' THEN 'gnma'
    END)::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','FHA30','FHA15','VA30','JUMBO30',
  'FNMA30','FNMA20','FNMA15','FNMA10','FNMA5ARM','FNMA7ARM','FNMA10ARM',
  'FHLMC30','FHLMC20','FHLMC15','FHLMC10','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM',
  'FHA5ARM','VA15','VA5ARM','USDA30')
  AND spec->'investor' IS NULL
  AND spec->>'agency' IN ('fnma', 'fhlmc', 'gnma-fha', 'gnma-va', 'gnma-usda');

UPDATE product_versions
SET spec = jsonb_set(spec, '{armIndex}', to_jsonb('SOFR'::text)), updated_at = now()
WHERE status = 'draft' AND env = 'dev' AND key IN ('CONV30','CONV15','CONV75ARM','FHA30','FHA15','VA30','JUMBO30',
  'FNMA30','FNMA20','FNMA15','FNMA10','FNMA5ARM','FNMA7ARM','FNMA10ARM',
  'FHLMC30','FHLMC20','FHLMC15','FHLMC10','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM',
  'FHA5ARM','VA15','VA5ARM','USDA30')
  AND spec->>'amortization' = 'arm' AND spec->'armIndex' IS NULL;

-- The legacy demo high-balance overlay predates agency-scoped mandatory
-- features. Keep it as a non-agency regression fixture so it does not layer a
-- duplicate overlay onto FNMA/FHLMC variants in databases seeded before the
-- agency catalog existed.
UPDATE programs
SET spec = jsonb_set(spec, '{appliesTo,agencies}', '["non-agency"]'::jsonb, true)
WHERE key = 'highBalance'
  AND status = 'draft'
  AND ((spec->'appliesTo' ? 'agencies') IS NOT TRUE);

-- The legacy overlay predates agency source metadata. Mark it explicitly as
-- a regression fixture rather than leaving an untraceable program in the
-- source-controlled catalog.
UPDATE programs
SET spec = jsonb_set(
  jsonb_set(spec, '{metadata}', COALESCE(spec->'metadata', '{}'::jsonb), true),
  '{metadata,source}',
  '{"type":"regression-fixture","document":"MPEx legacy demo high-balance overlay","note":"not agency guidance; scoped to non-agency/test compatibility"}'::jsonb,
  true
)
WHERE key = 'highBalance'
  AND status = 'draft'
  AND (spec->'metadata'->'source') IS NULL;

-- USDA base eligibility: 100% LTV ceiling, 580 floor, wide government 30yr
-- bucket (16-30yr) and 10-15yr bucket. Product decisions stay thin-or-absent.
INSERT INTO decisions (key,kind,product_code,status,jdm) VALUES
('eligibility.base.usda','eligibility',NULL,'draft',$jdm${
"nodes":[
{"id":"in","type":"inputNode","name":"Request"},
{"id":"termBucket","type":"expressionNode","name":"Term bucket","content":{"passThrough":true,"expressions":[{"id":"tb1","key":"termInBucket","value":"((product.termMonths == 360) and (loan.termMonths > 180) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths > 120) and (loan.termMonths <= 180))"}]}},
{"id":"tbl","type":"decisionTableNode","name":"Eligibility rules","content":{"hitPolicy":"first","inputs":[{"id":"i1","name":"Loan type","field":"loan.type"},{"id":"i2","name":"LTV","field":"loan.ltv"},{"id":"i3","name":"FICO","field":"borrower.creditScore"},{"id":"i5","name":"Units","field":"loan.units"},{"id":"i6","name":"Amortization","field":"loan.amortization"},{"id":"i7","name":"Term in bucket","field":"termInBucket"}],"outputs":[{"id":"o1","name":"reason","field":"reasons[]"}],"rules":[
{"_id":"r1","i1":"!= 'usda'","o1":"{id: 'loanType.mismatch', message: 'loan type must be usda', source: 'base'}"},
{"_id":"r2","i2":"> 100","o1":"{id: 'ltv.max', message: 'ltv exceeds 100%', source: 'base'}"},
{"_id":"r3","i3":"< 580","o1":"{id: 'fico.min', message: 'creditScore below 580', source: 'base'}"},
{"_id":"r5","i5":"> 1","o1":"{id: 'units.max', message: 'USDA requires a 1-unit property', source: 'base'}"},
{"_id":"r6","i6":"'arm'","o1":"{id: 'amortization.mismatch', message: 'fixed rate only', source: 'base'}"},
{"_id":"termBucket","i7":"false","o1":"{id: 'term.bucket', message: 'term outside the product term bucket', source: 'base'}"}]}},
{"id":"fin","type":"expressionNode","name":"Verdict","content":{"expressions":[{"id":"e1","key":"eligible","value":"len(reasons ?? []) == 0"},{"id":"e2","key":"reasons","value":"reasons ?? []"}]}},
{"id":"out","type":"outputNode","name":"Response"}],
"edges":[{"id":"e1","sourceId":"in","targetId":"termBucket"},{"id":"e1b","sourceId":"termBucket","targetId":"tbl"},{"id":"e2","sourceId":"tbl","targetId":"fin"},{"id":"e3","sourceId":"fin","targetId":"out"}]
}$jdm$)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET jdm=EXCLUDED.jdm,updated_at=now();

-- ARM product thin decisions: fixed-period identity is product-specific.
CREATE OR REPLACE FUNCTION pg_temp.seed_arm_decision(p_code text, p_months int) RETURNS void AS $fn$
BEGIN
  INSERT INTO decisions (key,kind,product_code,status,jdm) VALUES (
    'eligibility.' || p_code,'eligibility',p_code,'draft',
    jsonb_build_object('nodes',jsonb_build_array(
      jsonb_build_object('id','in','type','inputNode','name','Request'),
      jsonb_build_object('id','tbl','type','decisionTableNode','name','Eligibility rules','content',jsonb_build_object('hitPolicy','first','inputs',jsonb_build_array(jsonb_build_object('id','i8','name','ARM months','field','loan.arm.initialFixedMonths')),'outputs',jsonb_build_array(jsonb_build_object('id','o1','name','reason','field','reasons[]')),'rules',jsonb_build_array(jsonb_build_object('_id','r1','i8','!= ' || p_months,'o1','{id: ''arm.fixedMonths'', message: ''' || p_months || 'mo fixed period required'', source: ''product''}')))),
      jsonb_build_object('id','fin','type','expressionNode','name','Verdict','content',jsonb_build_object('expressions',jsonb_build_array(jsonb_build_object('id','e1','key','eligible','value','len(reasons ?? []) == 0'),jsonb_build_object('id','e2','key','reasons','value','reasons ?? []')))),
      jsonb_build_object('id','out','type','outputNode','name','Response')),
    'edges',jsonb_build_array(jsonb_build_object('id','e1','sourceId','in','targetId','tbl'),jsonb_build_object('id','e2','sourceId','tbl','targetId','fin'),jsonb_build_object('id','e3','sourceId','fin','targetId','out')))
  ) ON CONFLICT (key) WHERE status='draft' DO UPDATE SET jdm=EXCLUDED.jdm,updated_at=now();
END
$fn$ LANGUAGE plpgsql;
SELECT pg_temp.seed_arm_decision(code, CAST(regexp_replace(code,'^[^0-9]*([0-9]+)ARM$','\1') AS int) * 12)
FROM products WHERE code IN ('FNMA5ARM','FNMA7ARM','FNMA10ARM','FHLMC5ARM','FHLMC7ARM','FHLMC10ARM','FHA5ARM','VA5ARM');

INSERT INTO programs (key,status,spec) VALUES
('homeReady','draft',$p${"code":"homeReady","name":"Fannie Mae HomeReady","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fnma"]},"attachment":{"mode":"both","autoWhen":"borrower.amiRatio <= 80 and loan.purpose == 'purchase'"},"eligibility":{"suppressReasons":["ltv.max"],"relax":[{"reasonId":"ltv.max","when":"loan.ltv > 97","message":"ltv exceeds 97% (HomeReady cap)"}],"additionalRules":[{"when":"borrower.amiRatio > 80","reasonId":"ami.max","message":"HomeReady requires AMI <= 80%"}]},"pricing":{"suppressGroups":["ficoLtv"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('refiNow','draft',$p${"code":"refiNow","name":"Fannie Mae RefiNow","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fnma"]},"attachment":{"mode":"both","autoWhen":"borrower.amiRatio <= 100 and loan.purpose == 'rateTermRefi'"},"eligibility":{"additionalRules":[{"when":"borrower.amiRatio > 100","reasonId":"ami.max","message":"RefiNow requires AMI <= 100%"}]},"pricing":{"suppressGroups":["ficoLtv"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('homeStyleRenovation','draft',$p${"code":"homeStyleRenovation","name":"Fannie Mae HomeStyle Renovation","kind":"program","appliesTo":{"loanTypes":["conventional"],"agencies":["fnma"]},"attachment":{"mode":"manual"},"metadata":{"processOnly":["renovation escrow, draw, and completion documentation are operational requirements outside eligibility/pricing"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('homeStyleEnergy','draft',$p${"code":"homeStyleEnergy","name":"Fannie Mae HomeStyle Energy","kind":"program","appliesTo":{"loanTypes":["conventional"],"agencies":["fnma"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('mhAdvantage','draft',$p${"code":"mhAdvantage","name":"Fannie Mae MH Advantage","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fnma"]},"attachment":{"mode":"both","autoWhen":"property.type == 'manufactured'"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('fnmaHighBalance','draft',$p${"code":"fnmaHighBalance","name":"Fannie Mae High Balance","kind":"program","appliesTo":{"loanTypes":["conventional"],"agencies":["fnma"]},"attachment":{"mode":"auto","autoWhen":"loan.amount > limits.conforming"},"eligibility":{"additionalRules":[{"when":"loan.amount > limits.conforming * 1.5","reasonId":"amount.max","message":"amount exceeds FNMA high-cost ceiling"}]},"pricing":{"matrices":["llpa.highBalance.adder"]},"variant":{"attachment":"mandatory","behavior":"alwaysApplied"}}$p$),
('homePossible','draft',$p${"code":"homePossible","name":"Freddie Mac HomePossible","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fhlmc"]},"attachment":{"mode":"both","autoWhen":"borrower.amiRatio <= 80 and loan.purpose == 'purchase'"},"eligibility":{"suppressReasons":["ltv.max"],"relax":[{"reasonId":"ltv.max","when":"loan.ltv > 97","message":"ltv exceeds 97% (HomePossible cap)"}],"additionalRules":[{"when":"borrower.amiRatio > 80","reasonId":"ami.max","message":"HomePossible requires AMI <= 80%"}]},"pricing":{"suppressGroups":["ficoLtv"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('homeOne','draft',$p${"code":"homeOne","name":"Freddie Mac HomeOne","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fhlmc"]},"attachment":{"mode":"both","autoWhen":"loan.purpose == 'purchase'"},"eligibility":{"suppressReasons":["ltv.max"],"relax":[{"reasonId":"ltv.max","when":"loan.ltv > 97","message":"ltv exceeds 97% (HomeOne cap)"}]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('refiPossible','draft',$p${"code":"refiPossible","name":"Freddie Mac RefiPossible","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fhlmc"]},"attachment":{"mode":"both","autoWhen":"borrower.amiRatio <= 100 and loan.purpose == 'rateTermRefi'"},"eligibility":{"additionalRules":[{"when":"borrower.amiRatio > 100","reasonId":"ami.max","message":"RefiPossible requires AMI <= 100%"}]},"pricing":{"suppressGroups":["ficoLtv"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('choiceRenovation','draft',$p${"code":"choiceRenovation","name":"Freddie Mac CHOICERenovation","kind":"program","appliesTo":{"loanTypes":["conventional"],"agencies":["fhlmc"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('choiceHome','draft',$p${"code":"choiceHome","name":"Freddie Mac CHOICEHome","kind":"program","appliesTo":{"loanTypes":["conventional"],"amortization":["fixed"],"agencies":["fhlmc"]},"attachment":{"mode":"both","autoWhen":"property.type == 'manufactured'"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('greenChoice','draft',$p${"code":"greenChoice","name":"Freddie Mac GreenCHOICE","kind":"program","appliesTo":{"loanTypes":["conventional"],"agencies":["fhlmc"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('superConforming','draft',$p${"code":"superConforming","name":"Freddie Mac Super Conforming","kind":"program","appliesTo":{"loanTypes":["conventional"],"agencies":["fhlmc"]},"attachment":{"mode":"auto","autoWhen":"loan.amount > limits.conforming"},"eligibility":{"additionalRules":[{"when":"loan.amount > limits.conforming * 1.5","reasonId":"amount.max","message":"amount exceeds FHLMC high-cost ceiling"}]},"pricing":{"matrices":["llpa.highBalance.adder"]},"variant":{"attachment":"mandatory","behavior":"alwaysApplied"}}$p$),
('fha203b','draft',$p${"code":"fha203b","name":"FHA 203(b) Standard","kind":"program","appliesTo":{"loanTypes":["fha"],"amortization":["fixed"],"agencies":["gnma-fha"]},"attachment":{"mode":"both","autoWhen":"loan.purpose == 'purchase'"},"variant":{"attachment":"optional","behavior":"alwaysApplied"}}$p$),
('fhaStreamline','draft',$p${"code":"fhaStreamline","name":"FHA Streamline Refinance","kind":"program","appliesTo":{"loanTypes":["fha"],"agencies":["gnma-fha"]},"attachment":{"mode":"both","autoWhen":"loan.purpose == 'rateTermRefi' or loan.purpose == 'streamlineRefi'"},"metadata":{"processOnly":["representative appraisal and income documentation waivers"]},"eligibility":{"suppressReasons":["fico.min"],"additionalRules":[{"when":"loan.purpose != 'rateTermRefi' and loan.purpose != 'streamlineRefi'","reasonId":"purpose.streamline","message":"FHA streamline requires a streamline/rate-term refinance"}]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('fha203k','draft',$p${"code":"fha203k","name":"FHA 203(k) Renovation","kind":"program","appliesTo":{"loanTypes":["fha"],"amortization":["fixed"],"agencies":["gnma-fha"]},"attachment":{"mode":"manual"},"metadata":{"processOnly":["limited/standard consultant and draw workflow are operational requirements outside eligibility/pricing"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('fha203h','draft',$p${"code":"fha203h","name":"FHA 203(h) Disaster Victim","kind":"program","appliesTo":{"loanTypes":["fha"],"amortization":["fixed"],"agencies":["gnma-fha"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('fha247248','draft',$p${"code":"fha247248","name":"FHA Sections 247/248","kind":"program","appliesTo":{"loanTypes":["fha"],"amortization":["fixed"],"agencies":["gnma-fha"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('vaStandard','draft',$p${"code":"vaStandard","name":"VA Standard Purchase/Cash-Out","kind":"program","appliesTo":{"loanTypes":["va"],"agencies":["gnma-va"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"alwaysApplied"}}$p$),
('vaIrrrl','draft',$p${"code":"vaIrrrl","name":"VA IRRRL","kind":"program","appliesTo":{"loanTypes":["va"],"agencies":["gnma-va"]},"attachment":{"mode":"both","autoWhen":"loan.purpose == 'rateTermRefi' or loan.purpose == 'streamlineRefi'"},"metadata":{"processOnly":["representative appraisal and income documentation waivers","flat 0.50% funding-fee tier shape"]},"eligibility":{"suppressReasons":["fico.min"]},"pricing":{"matrices":["llpa.vaIrrrl.fundingFee"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('vaEem','draft',$p${"code":"vaEem","name":"VA Energy Efficient Mortgage","kind":"program","appliesTo":{"loanTypes":["va"],"agencies":["gnma-va"]},"attachment":{"mode":"manual"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$),
('usda502','draft',$p${"code":"usda502","name":"USDA Section 502 Guaranteed","kind":"program","appliesTo":{"loanTypes":["usda"],"amortization":["fixed"],"agencies":["gnma-usda"]},"attachment":{"mode":"both","autoWhen":"borrower.amiRatio <= 115 and loan.purpose == 'purchase'"},"eligibility":{"additionalRules":[{"when":"borrower.amiRatio > 115","reasonId":"ami.max","message":"USDA requires AMI <= 115%"}]},"pricing":{"matrices":["llpa.usda.guaranteeFee"]},"variant":{"attachment":"optional","behavior":"alwaysApplied"}}$p$),
('usdaStreamline','draft',$p${"code":"usdaStreamline","name":"USDA Streamlined-Assist Refinance","kind":"program","appliesTo":{"loanTypes":["usda"],"amortization":["fixed"],"agencies":["gnma-usda"]},"attachment":{"mode":"both","autoWhen":"loan.purpose == 'rateTermRefi' or loan.purpose == 'streamlineRefi'"},"eligibility":{"suppressReasons":["fico.min"]},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,updated_at=now();

-- Simple representative overlay matrices. The helper writes spec + compiled
-- JDM in the exact matrix-runtime shape.
-- Representative ladder sheets make the catalog priceable on a fresh seed
-- (par 6.500, margin 1.000, MPE-397 default curve); the MND importer
-- replaces them with live index-anchored ladders when run.
INSERT INTO rate_sheets (key,status,spec)
SELECT key,'draft','{"rates":[5.0,5.125,5.25,5.375,5.5,5.625,5.75,5.875,6.0,6.125,6.25,6.375,6.5,6.625,6.75,6.875,7.0,7.125,7.25,7.375,7.5,7.625,7.75,7.875,8.0],"lockTerms":[15,30,45,60],"prices":{"5:15":93.075,"5:30":92.95,"5:45":92.825,"5:60":92.7,"5.125:15":93.625,"5.125:30":93.5,"5.125:45":93.375,"5.125:60":93.25,"5.25:15":94.175,"5.25:30":94.05,"5.25:45":93.925,"5.25:60":93.8,"5.375:15":94.725,"5.375:30":94.6,"5.375:45":94.475,"5.375:60":94.35,"5.5:15":95.275,"5.5:30":95.15,"5.5:45":95.025,"5.5:60":94.9,"5.625:15":95.825,"5.625:30":95.7,"5.625:45":95.575,"5.625:60":95.45,"5.75:15":96.325,"5.75:30":96.2,"5.75:45":96.075,"5.75:60":95.95,"5.875:15":96.825,"5.875:30":96.7,"5.875:45":96.575,"5.875:60":96.45,"6:15":97.325,"6:30":97.2,"6:45":97.075,"6:60":96.95,"6.125:15":97.825,"6.125:30":97.7,"6.125:45":97.575,"6.125:60":97.45,"6.25:15":98.275,"6.25:30":98.15,"6.25:45":98.025,"6.25:60":97.9,"6.375:15":98.725,"6.375:30":98.6,"6.375:45":98.475,"6.375:60":98.35,"6.5:15":99.125,"6.5:30":99.0,"6.5:45":98.875,"6.5:60":98.75,"6.625:15":99.45,"6.625:30":99.325,"6.625:45":99.2,"6.625:60":99.075,"6.75:15":99.725,"6.75:30":99.6,"6.75:45":99.475,"6.75:60":99.35,"6.875:15":99.975,"6.875:30":99.85,"6.875:45":99.725,"6.875:60":99.6,"7:15":100.2,"7:30":100.075,"7:45":99.95,"7:60":99.825,"7.125:15":100.4,"7.125:30":100.275,"7.125:45":100.15,"7.125:60":100.025,"7.25:15":100.575,"7.25:30":100.45,"7.25:45":100.325,"7.25:60":100.2,"7.375:15":100.725,"7.375:30":100.6,"7.375:45":100.475,"7.375:60":100.35,"7.5:15":100.85,"7.5:30":100.725,"7.5:45":100.6,"7.5:60":100.475,"7.625:15":100.95,"7.625:30":100.825,"7.625:45":100.7,"7.625:60":100.575,"7.75:15":101.05,"7.75:30":100.925,"7.75:45":100.8,"7.75:60":100.675,"7.875:15":101.15,"7.875:30":101.025,"7.875:45":100.9,"7.875:60":100.775,"8:15":101.25,"8:30":101.125,"8:45":101.0,"8:60":100.875}}'::jsonb
FROM product_versions
WHERE status = 'draft' AND env = 'dev'
  AND COALESCE(spec->>'catalogLane', 'live') = 'live'
  AND COALESCE(spec->>'agency', 'non-agency') <> 'non-agency'
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,updated_at=now();
