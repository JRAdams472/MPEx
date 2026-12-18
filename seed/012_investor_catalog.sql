-- MPE-424 Phase 12: representative non-agency investor catalog.
-- Harborview Financial is synthetic representative content. These rows are
-- explicit assumptions used to exercise investor-scoped composition; they are
-- not a real investor guideline, rate sheet, approval, or universal non-agency
-- eligibility claim. Executable artifacts still follow the ordinary draft ->
-- publish -> promote lifecycle.

INSERT INTO investors (code,name,kind,owner,content_class,active,notes,metadata) VALUES
('fannie-mae','Fannie Mae','agency','platform','production',true,'Agency execution owner for FNMA products.','{}'::jsonb),
('freddie-mac','Freddie Mac','agency','platform','production',true,'Agency execution owner for FHLMC products.','{}'::jsonb),
('gnma','Ginnie Mae government programs','agency','platform','production',true,'Government execution owner dimension for FHA/VA/USDA products.','{}'::jsonb),
('harborview-financial','Harborview Financial (representative)','investor','platform','representative',true,'Synthetic representative jumbo investor used to validate non-agency catalog composition.',jsonb_build_object('source','MPEx representative investor assumptions','productionRealistic',false,'migrationStatus','representative')),
('tenant-demo','Demo tenant synthetic overlays','tenant','tenant-demo','synthetic',true,'Synthetic customization examples from seed/009; not production investor content.','{}'::jsonb)
ON CONFLICT (code) DO UPDATE SET name=EXCLUDED.name,kind=EXCLUDED.kind,owner=EXCLUDED.owner,content_class=EXCLUDED.content_class,active=EXCLUDED.active,notes=EXCLUDED.notes,metadata=EXCLUDED.metadata,updated_at=now();

INSERT INTO rate_sheet_keys (key,display_name) VALUES
('HV-JUMBO-CORE','Harborview representative jumbo core sheet')
ON CONFLICT (key) DO UPDATE SET display_name=EXCLUDED.display_name,updated_at=now();

INSERT INTO products (code) VALUES
  ('HVJ30'),
  ('HVJ15'),
  ('HVJ7ARM'),
  ('HVJ30IO')
ON CONFLICT (code) DO NOTHING;

INSERT INTO product_versions (key, status, env, spec) VALUES
  ('HVJ30', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Harborview Jumbo 30-Year Fixed',
      'loanType', 'jumbo',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'Representative investor jumbo fixed-rate, 30y',
      'eligibilityBase', 'eligibility.base.nonagency.jumbo',
      'agency', 'non-agency',
      'exactTermMonths', 360,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["manual"]'::jsonb,
      'productFamily', 'jumbo',
      'investor', 'harborview-financial',
      'armIndex', NULL,
      'armMargin', NULL,
      'armCapFamily', NULL,
      'interestOnly', 'none',
      'catalogLane', 'live',
      'rateSheetKey', 'HV-JUMBO-CORE'
    ))),
  ('HVJ15', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Harborview Jumbo 15-Year Fixed',
      'loanType', 'jumbo',
      'amortization', 'fixed',
      'termMonths', 180,
      'description', 'Representative investor jumbo fixed-rate, 15y',
      'eligibilityBase', 'eligibility.base.nonagency.jumbo',
      'agency', 'non-agency',
      'exactTermMonths', 180,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["manual"]'::jsonb,
      'productFamily', 'jumbo',
      'investor', 'harborview-financial',
      'armIndex', NULL,
      'armMargin', NULL,
      'armCapFamily', NULL,
      'interestOnly', 'none',
      'catalogLane', 'live',
      'rateSheetKey', 'HV-JUMBO-CORE'
    ))),
  ('HVJ7ARM', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Harborview Jumbo 7/1 ARM',
      'loanType', 'jumbo',
      'amortization', 'arm',
      'termMonths', 360,
      'description', 'Representative investor jumbo ARM, 7y initial fixed period',
      'eligibilityBase', 'eligibility.base.nonagency.jumbo',
      'agency', 'non-agency',
      'exactTermMonths', 360,
      'armInitialFixedMonths', 84,
      'executionPaths', '["manual"]'::jsonb,
      'productFamily', 'jumbo',
      'investor', 'harborview-financial',
      'armIndex', 'SOFR',
      'armMargin', 2.75,
      'armCapFamily', '2/2/5',
      'interestOnly', 'none',
      'catalogLane', 'live',
      'rateSheetKey', 'HV-JUMBO-CORE'
    ))),
  ('HVJ30IO', 'draft', 'dev',
    jsonb_strip_nulls(jsonb_build_object(
      'name', 'Harborview Jumbo 30-Year Interest-Only',
      'loanType', 'jumbo',
      'amortization', 'fixed',
      'termMonths', 360,
      'description', 'Representative investor jumbo fixed-rate with an interest-only feature',
      'eligibilityBase', 'eligibility.base.nonagency.jumbo',
      'agency', 'non-agency',
      'exactTermMonths', 360,
      'armInitialFixedMonths', NULL,
      'executionPaths', '["manual"]'::jsonb,
      'productFamily', 'jumbo',
      'investor', 'harborview-financial',
      'armIndex', NULL,
      'armMargin', NULL,
      'armCapFamily', NULL,
      'interestOnly', 'required',
      'catalogLane', 'live',
      'rateSheetKey', 'HV-JUMBO-CORE'
    )))
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET
  spec = EXCLUDED.spec,
  updated_at = now();

INSERT INTO rate_sheets (key,status,spec) VALUES
('HV-JUMBO-CORE','draft',$rs${"rates":[6.25,6.5,6.75,7.0],"lockTerms":[30,45],"prices":{"6.25:30":100.0,"6.25:45":99.85,"6.5:30":99.862,"6.5:45":99.712,"6.75:30":99.725,"6.75:45":99.575,"7:30":99.588,"7:45":99.438}}$rs$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,updated_at=now();

INSERT INTO decisions (key,kind,product_code,status,jdm) VALUES
('eligibility.base.nonagency.jumbo','eligibility',NULL,'draft',$hv${"nodes":[{"id":"in","type":"inputNode","name":"Request"},{"id":"flags","type":"expressionNode","name":"Shared non-agency jumbo structural inputs","content":{"passThrough":true,"expressions":[{"id":"x1","key":"loanTypeMismatch","value":"loan.type != 'jumbo'"},{"id":"x2","key":"amountMissing","value":"loan.amount == null"},{"id":"x3","key":"ltvMissing","value":"loan.ltv == null"},{"id":"x4","key":"unitsMissing","value":"loan.units == null"},{"id":"x6","key":"occupancyMissing","value":"property.occupancy == null"},{"id":"x8","key":"purposeMissing","value":"loan.purpose == null"},{"id":"x10","key":"amortizationMismatch","value":"loan.amortization != product.amortization"},{"id":"x11","key":"termBucketFail","value":"(((product.termMonths == 360) and (loan.termMonths > 240) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths > 120) and (loan.termMonths <= 180))) != true"}]}},{"id":"tbl","type":"decisionTableNode","name":"Shared non-agency jumbo structural eligibility","content":{"hitPolicy":"first","inputs":[{"id":"i1","name":"loanTypeMismatch","field":"loanTypeMismatch"},{"id":"i2","name":"amountMissing","field":"amountMissing"},{"id":"i3","name":"ltvMissing","field":"ltvMissing"},{"id":"i4","name":"unitsMissing","field":"unitsMissing"},{"id":"i6","name":"occupancyMissing","field":"occupancyMissing"},{"id":"i8","name":"purposeMissing","field":"purposeMissing"},{"id":"i10","name":"amortizationMismatch","field":"amortizationMismatch"},{"id":"i11","name":"termBucketFail","field":"termBucketFail"}],"outputs":[{"id":"o1","name":"reason","field":"reasons[]"}],"rules":[{"_id":"r1","i1":"true","o1":"{id: 'nonagency.loantype.mismatch', message: 'shared non-agency jumbo base requires loan type jumbo', source: 'base'}"},{"_id":"r2","i2":"true","o1":"{id: 'input.required.loan.amount', message: 'shared non-agency jumbo base requires loan.amount', source: 'base'}"},{"_id":"r3","i3":"true","o1":"{id: 'input.required.loan.ltv', message: 'shared non-agency jumbo base requires loan.ltv', source: 'base'}"},{"_id":"r4","i4":"true","o1":"{id: 'input.required.loan.units', message: 'shared non-agency jumbo base requires loan.units', source: 'base'}"},{"_id":"r6","i6":"true","o1":"{id: 'input.required.property.occupancy', message: 'shared non-agency jumbo base requires property.occupancy', source: 'base'}"},{"_id":"r8","i8":"true","o1":"{id: 'input.required.loan.purpose', message: 'shared non-agency jumbo base requires loan.purpose', source: 'base'}"},{"_id":"r10","i10":"true","o1":"{id: 'amortization.mismatch', message: 'loan amortization must match the selected non-agency product', source: 'base'}"},{"_id":"r11","i11":"true","o1":"{id: 'term.bucket', message: 'term outside the shared non-agency product term bucket', source: 'base'}"}]}},{"id":"fin","type":"expressionNode","name":"Verdict","content":{"expressions":[{"id":"e1","key":"eligible","value":"len(reasons ?? []) == 0"},{"id":"e2","key":"reasons","value":"reasons ?? []"}]}},{"id":"out","type":"outputNode","name":"Response"}],"edges":[{"id":"e1","sourceId":"in","targetId":"flags"},{"id":"e1b","sourceId":"flags","targetId":"tbl"},{"id":"e2","sourceId":"tbl","targetId":"fin"},{"id":"e3","sourceId":"fin","targetId":"out"}]}$hv$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET jdm=EXCLUDED.jdm,product_code=EXCLUDED.product_code,updated_at=now();

INSERT INTO programs (key,status,spec) VALUES
('hvCoreAssumptions','draft',$p${"code":"hvCoreAssumptions","name":"Harborview Core Jumbo Assumptions","kind":"investor","appliesTo":{"loanTypes":["jumbo"],"agencies":["non-agency"],"investors":["harborview-financial"]},"attachment":{"mode":"auto","autoWhen":"true"},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"ruleStatus":"representative-assumptions","processOnly":["Representative assumptions only; a real investor migration requires source documents and owner review before production use."],"lastReviewed":"2026-12-07"},"eligibility":{"additionalRules":[{"when":"loan.units != null and loan.units != 1","reasonId":"investor.units.max","message":"Harborview representative jumbo assumes a 1-unit property"},{"when":"property.occupancy != null and not (property.occupancy in ['primary','secondHome','investment'])","reasonId":"investor.occupancy.unsupported","message":"Harborview representative jumbo supports primary, second-home, and investment occupancy only"},{"when":"loan.ltv != null and loan.ltv > 80","reasonId":"investor.ltv.max","message":"Harborview representative jumbo assumes LTV no greater than 80%"},{"when":"borrower.creditScore == null","reasonId":"input.required.borrower.creditscore","message":"Harborview representative catalog requires creditScore"},{"when":"borrower.creditScore != null and borrower.creditScore < 700","reasonId":"investor.fico.min","message":"Harborview representative jumbo assumes credit score of at least 700"},{"when":"(loan.totalDti ?? loan.dti) == null","reasonId":"input.required.loan.dti","message":"Harborview representative catalog requires a debt ratio"},{"when":"(loan.totalDti ?? loan.dti ?? 0) > 43","reasonId":"investor.dti.max","message":"Harborview representative jumbo assumes total DTI no greater than 43%"},{"when":"loan.amount != null and loan.amount > 2000000","reasonId":"investor.amount.max","message":"Harborview representative jumbo assumes loan amounts no greater than $2,000,000"}]},"pricing":{"suppressGroups":["ficoLtv"]},"variant":{"attachment":"mandatory","behavior":"alwaysApplied"},"prevalidation":{"version":1,"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"rules":[{"id":"catalog.harborview.units.one","mirrorsReasonId":"investor.units.max","path":"loan.units","op":"in","values":[1],"message":"Harborview representative jumbo assumes a 1-unit property"},{"id":"catalog.harborview.amount.max","mirrorsReasonId":"investor.amount.max","path":"loan.amount","op":"max","value":2000000,"message":"Harborview representative jumbo assumes loan amounts no greater than $2,000,000"}]}}$p$),
('hvSecondHome','draft',$p${"code":"hvSecondHome","name":"Harborview Second Home Execution Overlay","kind":"investor","appliesTo":{"loanTypes":["jumbo"],"agencies":["non-agency"],"investors":["harborview-financial"]},"attachment":{"mode":"auto","autoWhen":"property.occupancy == 'secondHome'"},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"ruleStatus":"representative-assumptions","processOnly":["Representative assumptions only; a real investor migration requires source documents and owner review before production use."],"lastReviewed":"2026-12-07"},"eligibility":{"additionalRules":[{"when":"(loan.ltv ?? 0) > 80","reasonId":"investor.secondhome.ltv.max","message":"Harborview representative second-home jumbo assumes LTV no greater than 80%"}]},"pricing":{"matrices":["llpa.hv.secondHome"]},"variant":{"attachment":"mandatory","behavior":"alwaysApplied"}}$p$),
('hvInvestmentProperty','draft',$p${"code":"hvInvestmentProperty","name":"Harborview Investment Property Execution Overlay","kind":"investor","appliesTo":{"loanTypes":["jumbo"],"agencies":["non-agency"],"investors":["harborview-financial"]},"attachment":{"mode":"auto","autoWhen":"property.occupancy == 'investment'"},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"ruleStatus":"representative-assumptions","processOnly":["Representative assumptions only; a real investor migration requires source documents and owner review before production use."],"lastReviewed":"2026-12-07"},"eligibility":{"additionalRules":[{"when":"(loan.ltv ?? 0) > 75","reasonId":"investor.investment.ltv.max","message":"Harborview representative investment-property jumbo assumes LTV no greater than 75%"}]},"pricing":{"matrices":["llpa.hv.investment"]},"variant":{"attachment":"mandatory","behavior":"alwaysApplied"}}$p$),
('hvInterestOnlyFeature','draft',$p${"code":"hvInterestOnlyFeature","name":"Harborview Interest-Only Execution Overlay","kind":"investor","appliesTo":{"loanTypes":["jumbo"],"agencies":["non-agency"],"investors":["harborview-financial"],"amortization":["fixed"]},"attachment":{"mode":"auto","autoWhen":"product.interestOnly == 'required'"},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"ruleStatus":"representative-assumptions","processOnly":["Representative assumptions only; a real investor migration requires source documents and owner review before production use."],"lastReviewed":"2026-12-07"},"eligibility":{"additionalRules":[{"when":"product.interestOnly == 'required' and borrower.creditScore != null and borrower.creditScore < 720","reasonId":"investor.io.fico.min","message":"Harborview representative interest-only jumbo assumes credit score of at least 720"},{"when":"product.interestOnly == 'required' and (loan.ltv ?? 0) > 80","reasonId":"investor.io.ltv.max","message":"Harborview representative interest-only jumbo assumes LTV no greater than 80%"}]},"pricing":{"matrices":["llpa.hv.interestOnly"]},"variant":{"attachment":"mandatory","behavior":"alwaysApplied"}}$p$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,updated_at=now();

INSERT INTO matrices (key,kind,product_code,status,spec,jdm) VALUES
('llpa.hv.ficoLtv','llpa',NULL,'draft',$s${"rows":[{"id":"fico720","expr":"borrower.creditScore >= 720"},{"id":"fico700","expr":"borrower.creditScore >= 700 and borrower.creditScore < 720"}],"cols":[{"id":"ltv70","expr":"loan.ltv <= 70"},{"id":"ltv80","expr":"loan.ltv > 70 and loan.ltv <= 80"},{"id":"ltv90","expr":"loan.ltv > 80"}],"cells":{"fico720:ltv70":0.0,"fico720:ltv80":-0.25,"fico720:ltv90":-0.75,"fico700:ltv70":-0.25,"fico700:ltv80":-0.625,"fico700:ltv90":-1.25},"op":"sum","priority":80,"exclusionGroup":"investorFicoLtv","activation":{"investors":["harborview-financial"],"loanTypes":["jumbo"]},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"note":"Negative values are representative price adjustments in points; they are not a real investor grid."}}$s$,$j${"nodes":[{"id":"in","type":"inputNode","name":"Request"},{"id":"mtx","type":"decisionTableNode","name":"Matrix","content":{"hitPolicy":"first","inputs":[{"id":"i1","name":"cell","field":""}],"outputs":[{"id":"o1","name":"adjustment","field":"adjustments[]"}],"rules":[{"_id":"fico720:ltv70","i1":"(borrower.creditScore >= 720) and (loan.ltv <= 70)","o1":"0.0"},{"_id":"fico720:ltv80","i1":"(borrower.creditScore >= 720) and (loan.ltv > 70 and loan.ltv <= 80)","o1":"-0.25"},{"_id":"fico720:ltv90","i1":"(borrower.creditScore >= 720) and (loan.ltv > 80)","o1":"-0.75"},{"_id":"fico700:ltv70","i1":"(borrower.creditScore >= 700 and borrower.creditScore < 720) and (loan.ltv <= 70)","o1":"-0.25"},{"_id":"fico700:ltv80","i1":"(borrower.creditScore >= 700 and borrower.creditScore < 720) and (loan.ltv > 70 and loan.ltv <= 80)","o1":"-0.625"},{"_id":"fico700:ltv90","i1":"(borrower.creditScore >= 700 and borrower.creditScore < 720) and (loan.ltv > 80)","o1":"-1.25"}]}},{"id":"agg","type":"expressionNode","name":"Aggregate","content":{"expressions":[{"id":"e1","key":"adjustments","value":"adjustments ?? []"},{"id":"e2","key":"value","value":"sum(adjustments ?? [])"},{"id":"e3","key":"op","value":"'sum'"}]}},{"id":"out","type":"outputNode","name":"Response"}],"edges":[{"id":"e1","sourceId":"in","targetId":"mtx"},{"id":"e2","sourceId":"mtx","targetId":"agg"},{"id":"e3","sourceId":"agg","targetId":"out"}]}$j$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,jdm=EXCLUDED.jdm,updated_at=now();

INSERT INTO matrices (key,kind,product_code,status,spec,jdm) VALUES
('llpa.hv.secondHome','llpa',NULL,'draft',$s${"rows":[{"id":"match","expr":"true"}],"cols":[{"id":"all","expr":"true"}],"cells":{"match:all":-0.25},"op":"sum","priority":85,"exclusionGroup":"occupancy","activation":{"investors":["harborview-financial"],"loanTypes":["jumbo"]},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"note":"Representative second-home price adjustment."}}$s$,$j${"nodes":[{"id":"in","type":"inputNode","name":"Request"},{"id":"mtx","type":"decisionTableNode","name":"Matrix","content":{"hitPolicy":"first","inputs":[{"id":"i1","name":"cell","field":""}],"outputs":[{"id":"o1","name":"adjustment","field":"adjustments[]"}],"rules":[{"_id":"match:all","i1":"(true) and (true)","o1":"-0.25"}]}},{"id":"agg","type":"expressionNode","name":"Aggregate","content":{"expressions":[{"id":"e1","key":"adjustments","value":"adjustments ?? []"},{"id":"e2","key":"value","value":"sum(adjustments ?? [])"},{"id":"e3","key":"op","value":"'sum'"}]}},{"id":"out","type":"outputNode","name":"Response"}],"edges":[{"id":"e1","sourceId":"in","targetId":"mtx"},{"id":"e2","sourceId":"mtx","targetId":"agg"},{"id":"e3","sourceId":"agg","targetId":"out"}]}$j$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,jdm=EXCLUDED.jdm,updated_at=now();

INSERT INTO matrices (key,kind,product_code,status,spec,jdm) VALUES
('llpa.hv.investment','llpa',NULL,'draft',$s${"rows":[{"id":"match","expr":"true"}],"cols":[{"id":"all","expr":"true"}],"cells":{"match:all":-0.75},"op":"sum","priority":85,"exclusionGroup":"occupancy","activation":{"investors":["harborview-financial"],"loanTypes":["jumbo"]},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"note":"Representative investment-property price adjustment."}}$s$,$j${"nodes":[{"id":"in","type":"inputNode","name":"Request"},{"id":"mtx","type":"decisionTableNode","name":"Matrix","content":{"hitPolicy":"first","inputs":[{"id":"i1","name":"cell","field":""}],"outputs":[{"id":"o1","name":"adjustment","field":"adjustments[]"}],"rules":[{"_id":"match:all","i1":"(true) and (true)","o1":"-0.75"}]}},{"id":"agg","type":"expressionNode","name":"Aggregate","content":{"expressions":[{"id":"e1","key":"adjustments","value":"adjustments ?? []"},{"id":"e2","key":"value","value":"sum(adjustments ?? [])"},{"id":"e3","key":"op","value":"'sum'"}]}},{"id":"out","type":"outputNode","name":"Response"}],"edges":[{"id":"e1","sourceId":"in","targetId":"mtx"},{"id":"e2","sourceId":"mtx","targetId":"agg"},{"id":"e3","sourceId":"agg","targetId":"out"}]}$j$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,jdm=EXCLUDED.jdm,updated_at=now();

INSERT INTO matrices (key,kind,product_code,status,spec,jdm) VALUES
('llpa.hv.interestOnly','llpa',NULL,'draft',$s${"rows":[{"id":"match","expr":"product.interestOnly == 'required'"}],"cols":[{"id":"all","expr":"true"}],"cells":{"match:all":-0.375},"op":"sum","priority":85,"exclusionGroup":"interestOnly","activation":{"investors":["harborview-financial"],"loanTypes":["jumbo"]},"metadata":{"source":{"type":"representative-investor-assumption","investor":"harborview-financial","document":"MPEx representative Harborview Financial jumbo catalog assumptions","note":"Synthetic representative content for framework validation; not a real investor rate sheet, commitment, or guideline."},"ownership":{"owner":"platform","contentClass":"representative","investor":"harborview-financial"},"note":"Representative interest-only feature price adjustment."}}$s$,$j${"nodes":[{"id":"in","type":"inputNode","name":"Request"},{"id":"mtx","type":"decisionTableNode","name":"Matrix","content":{"hitPolicy":"first","inputs":[{"id":"i1","name":"cell","field":""}],"outputs":[{"id":"o1","name":"adjustment","field":"adjustments[]"}],"rules":[{"_id":"match:all","i1":"(product.interestOnly == 'required') and (true)","o1":"-0.375"}]}},{"id":"agg","type":"expressionNode","name":"Aggregate","content":{"expressions":[{"id":"e1","key":"adjustments","value":"adjustments ?? []"},{"id":"e2","key":"value","value":"sum(adjustments ?? [])"},{"id":"e3","key":"op","value":"'sum'"}]}},{"id":"out","type":"outputNode","name":"Response"}],"edges":[{"id":"e1","sourceId":"in","targetId":"mtx"},{"id":"e2","sourceId":"mtx","targetId":"agg"},{"id":"e3","sourceId":"agg","targetId":"out"}]}$j$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,jdm=EXCLUDED.jdm,updated_at=now();
