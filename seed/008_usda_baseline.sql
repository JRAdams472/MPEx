-- MPE-380 Phase 6: USDA Section 502 Guaranteed baseline rules content.
-- Source: HB-1-3555 SFH Guaranteed Loan Program Technical Handbook
-- (03-09-16 SPECIAL PN baseline; Ch. 6 rev. 05-05-25 PN 640, Ch. 10 rev.
-- 05-06-24 PN 613, Ch. 11 rev. 11-25-25 PN 651) plus 7 CFR Part 3555 and the
-- FY 2027 conditional commitment fee notice (2026-09-16). Full citations and
-- gap classification: docs/agency-usda-source-notes.md (accessed 2026-12-01).
-- Runs after 003_agency_catalog.sql; idempotent draft upserts keep reseeding
-- safe. Published rows are never updated.

-- ==========================================================================
-- eligibility.base.usda - replaces the Phase-0 representative draft.
-- Faithful changes vs. the prior demo content:
--   * No fico.min row: USDA publishes NO minimum credit score (HB-1-3555
--     Ch. 10). Credit analysis is manual/GUS outcome carried by
--     underwriting.* inputs; lender score overlays are tenant content.
--   * LTV ceiling 101%: maximum loan is 100% of appraised value plus the
--     financed upfront guarantee fee (HB-1-3555 Ch. 6/7).
--   * Owner-occupied primary residence (7 CFR 3555.151(c)).
--   * Rural-area eligibility input with refinance-of-existing-USDA exception
--     (streamlined-assist fact sheet).
--   * Cash-out refinance prohibited (HB-1-3555 Ch. 6 Section 6.2).
--   * Moderate-income limit on borrower.amiRatio > 115 (7 CFR 3555.151(a));
--     county/MSA income tables are a data-gap, never hardcoded.
--   * Ratio rules per Ch. 11 Section 11.2/11.3 as revised by PN 651:
--     29% PITI / 41% TD standards effective 2025-11-04; GUS Accept exempt;
--     waiver band up to 32/44 requires credit score >= 680 plus compensating
--     factors (compensating-factor documentation is an input-gap/process-only
--     item, so the band passes with score >= 680).
-- ==========================================================================
INSERT INTO decisions (key,kind,product_code,status,jdm) VALUES
('eligibility.base.usda','eligibility',NULL,'draft',$jdm${
"nodes":[
{"id":"in","type":"inputNode","name":"Request"},
{"id":"derived","type":"expressionNode","name":"Derived facts","content":{"passThrough":true,"expressions":[
{"id":"d1","key":"termInBucket","value":"((product.termMonths == 360) and (loan.termMonths > 180) and (loan.termMonths <= 360)) or ((product.termMonths == 180) and (loan.termMonths >= 120) and (loan.termMonths <= 180))"},
{"id":"d2","key":"ruralOk","value":"(property.ruralEligible == true) or ((loan.purpose != 'purchase') and (existingLoan.agency == 'usda'))"},
{"id":"d3","key":"cashOut","value":"loan.purpose == 'cashOutRefi'"},
{"id":"d4","key":"ltvBreach","value":"(loan.ltv ?? 0) > 101"},
{"id":"d5","key":"amiBreach","value":"(borrower.amiRatio ?? 0) > 115"},
{"id":"d6","key":"pitiHardBreach","value":"((underwriting.ausRecommendation ?? '') != 'accept') and ((loan.housingExpenseRatio ?? 0) > 32)"},
{"id":"d7","key":"pitiWaiverBreach","value":"((underwriting.ausRecommendation ?? '') != 'accept') and ((loan.housingExpenseRatio ?? 0) > 29) and ((loan.housingExpenseRatio ?? 0) <= 32) and ((borrower.creditScore ?? 0) < 680)"},
{"id":"d8","key":"tdHardBreach","value":"((underwriting.ausRecommendation ?? '') != 'accept') and ((loan.totalDti ?? loan.dti ?? 0) > 44)"},
{"id":"d9","key":"tdWaiverBreach","value":"((underwriting.ausRecommendation ?? '') != 'accept') and ((loan.totalDti ?? loan.dti ?? 0) > 41) and ((loan.totalDti ?? loan.dti ?? 0) <= 44) and ((borrower.creditScore ?? 0) < 680)"}
]}},
{"id":"tbl","type":"decisionTableNode","name":"Eligibility rules","content":{"hitPolicy":"first","inputs":[
{"id":"i1","name":"Loan type","field":"loan.type"},
{"id":"i2","name":"Units","field":"loan.units"},
{"id":"i3","name":"Amortization","field":"loan.amortization"},
{"id":"i4","name":"Occupancy","field":"property.occupancy"},
{"id":"i5","name":"Term in bucket","field":"termInBucket"},
{"id":"i6","name":"Rural eligibility satisfied","field":"ruralOk"},
{"id":"i7","name":"Cash-out refinance","field":"cashOut"},
{"id":"i8","name":"LTV breach","field":"ltvBreach"},
{"id":"i9","name":"Moderate income breach","field":"amiBreach"},
{"id":"i10","name":"PITI over waiver ceiling","field":"pitiHardBreach"},
{"id":"i11","name":"PITI over standard ineligible waiver","field":"pitiWaiverBreach"},
{"id":"i12","name":"TD over waiver ceiling","field":"tdHardBreach"},
{"id":"i13","name":"TD over standard ineligible waiver","field":"tdWaiverBreach"}
],"outputs":[{"id":"o1","name":"reason","field":"reasons[]"}],"rules":[
{"_id":"r1","i1":"!= 'usda'","o1":"{id: 'loantype.mismatch', message: 'loan type must be usda', source: 'base'}"},
{"_id":"r2","i2":"> 1","o1":"{id: 'units.max', message: 'USDA requires a 1-unit property', source: 'base'}"},
{"_id":"r3","i3":"'arm'","o1":"{id: 'amortization.mismatch', message: 'fixed rate only', source: 'base'}"},
{"_id":"r4","i4":"!= 'primary'","o1":"{id: 'occupancy.primary', message: 'USDA requires an owner-occupied primary residence', source: 'base'}"},
{"_id":"r5","i5":"false","o1":"{id: 'term.bucket', message: 'term outside the product term bucket', source: 'base'}"},
{"_id":"r6","i6":"false","o1":"{id: 'rural.eligibility', message: 'property must be located in an eligible rural area (refinance of an existing USDA loan excepted)', source: 'base'}"},
{"_id":"r7","i7":"true","o1":"{id: 'purpose.cashout', message: 'USDA does not permit cash-out refinance', source: 'base'}"},
{"_id":"r8","i8":"true","o1":"{id: 'ltv.max', message: 'ltv exceeds 101% (appraised value plus financed upfront guarantee fee)', source: 'base'}"},
{"_id":"r9","i9":"true","o1":"{id: 'income.moderate', message: 'household income exceeds the moderate income limit (115% of area median)', source: 'base'}"},
{"_id":"r10","i10":"true","o1":"{id: 'ratio.piti.max', message: 'PITI ratio exceeds the 32% debt ratio waiver ceiling', source: 'base'}"},
{"_id":"r11","i11":"true","o1":"{id: 'ratio.piti.waiver', message: 'PITI ratio exceeds 29% without waiver eligibility (credit score 680 or greater required)', source: 'base'}"},
{"_id":"r12","i12":"true","o1":"{id: 'ratio.td.max', message: 'total debt ratio exceeds the 44% debt ratio waiver ceiling', source: 'base'}"},
{"_id":"r13","i13":"true","o1":"{id: 'ratio.td.waiver', message: 'total debt ratio exceeds 41% without waiver eligibility (credit score 680 or greater required)', source: 'base'}"}]}},
{"id":"fin","type":"expressionNode","name":"Verdict","content":{"expressions":[{"id":"e1","key":"eligible","value":"len(reasons ?? []) == 0"},{"id":"e2","key":"reasons","value":"reasons ?? []"}]}},
{"id":"out","type":"outputNode","name":"Response"}],
"edges":[{"id":"e1","sourceId":"in","targetId":"derived"},{"id":"e1b","sourceId":"derived","targetId":"tbl"},{"id":"e2","sourceId":"tbl","targetId":"fin"},{"id":"e3","sourceId":"fin","targetId":"out"}]
}$jdm$)
ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET jdm=EXCLUDED.jdm,updated_at=now();

-- Program overlays refined for the HB-1-3555 baseline. usda502 carries the
-- purchase-side attachment and the guarantee-fee pricing matrices; income,
-- occupancy, rural, and ratio rules now live in the shared base decision.
-- processOnly entries are non-evaluable obligations cited to the handbook.
INSERT INTO programs (key,status,spec) VALUES
('usda502','draft',$p${"code":"usda502","name":"USDA Section 502 Guaranteed","kind":"program","appliesTo":{"loanTypes":["usda"],"amortization":["fixed"],"agencies":["gnma-usda"]},"attachment":{"mode":"both","autoWhen":"loan.purpose == 'purchase'"},"pricing":{"matrices":["llpa.usda.guaranteeFee"]},"metadata":{"source":{"agency":"usda","document":"HB-1-3555 SFH Guaranteed Loan Program Technical Handbook","published":"2016-03-09","revised":"2025-11-25","section":"Ch. 5-11; 7 CFR 3555.151","url":"https://www.rd.usda.gov/resources/directives/handbooks","accessed":"2026-12-01"},"ruleStatus":"executable","processOnly":["citizenship/qualified-alien status (7 CFR 3555.151(b))","modest, decent, safe, sanitary dwelling requirement (7 CFR 3555.151(d))","current-homeowner retention restrictions (7 CFR 3555.151(e))","applicant may not be financially responsible for another RD guaranteed/direct loan at closing","personal interview and household income documentation (HB-1-3555 Ch. 8-9)","credit score validation and credit history analysis for manually underwritten files (HB-1-3555 Ch. 10); USDA publishes no minimum credit score","debt ratio waiver compensating factors require Agency concurrence (HB-1-3555 Ch. 11 Section 11.3)"],"inputGaps":["approved debt-ratio-waiver fact - the 29-32% PITI / 41-44% TD band passes with creditScore >= 680 pending an input contract extension","GUS accept-with-full-documentation granularity is folded into underwriting.ausRecommendation == 'accept'"],"dataGaps":["county/MSA moderate-income limits - borrower.amiRatio must be caller-computed against the correct county limit; no income tables hardcoded","rural-area geocoding - property.ruralEligible is caller-supplied"],"lastReviewed":"2026-12-01"},"variant":{"attachment":"optional","behavior":"alwaysApplied"}}$p$),
('usdaStreamline','draft',$p${"code":"usdaStreamline","name":"USDA Streamlined-Assist Refinance","kind":"program","appliesTo":{"loanTypes":["usda"],"amortization":["fixed"],"agencies":["gnma-usda"]},"attachment":{"mode":"both","autoWhen":"(loan.purpose == 'rateTermRefi' or loan.purpose == 'streamlineRefi') and underwriting.path == 'streamline'"},"eligibility":{"suppressReasons":["ltv.max","ratio.piti.max","ratio.piti.waiver","ratio.td.max","ratio.td.waiver"],"additionalRules":[{"when":"(existingLoan.agency ?? '') != 'usda'","reasonId":"refi.existingusda","message":"streamlined-assist requires an existing USDA direct or guaranteed loan"},{"when":"(existingLoan.monthsSeasoned ?? 0) < 12","reasonId":"refi.seasoning","message":"existing loan must have been current for the 12 months preceding the refinance application"},{"when":"((existingLoan.paymentHistory.latePayments12Months ?? 0) > 0) or ((existingLoan.paymentHistory.current ?? true) == false)","reasonId":"refi.paymenthistory","message":"mortgage must have been paid as agreed for the 12 months preceding the refinance application"},{"when":"(transaction.refinanceBenefit.paymentReductionAmount ?? 0) < 50","reasonId":"refi.nettangiblebenefit","message":"streamlined-assist requires at least a $50 PITI reduction independent of the annual fee change"},{"when":"(transaction.refinanceBenefit.rateReductionPercent ?? 0) < 0","reasonId":"refi.ratereduction","message":"the new interest rate may not exceed the rate on the loan being refinanced"}]},"pricing":{"matrices":["llpa.usda.guaranteeFee"]},"metadata":{"source":{"agency":"usda","document":"HB-1-3555 SFH Guaranteed Loan Program Technical Handbook","published":"2016-03-09","revised":"2025-05-05","section":"Ch. 6 Section 6.2 (PN 640); 7 CFR 3555.10 streamlined-assist refinance","url":"https://www.rd.usda.gov/files/3555-1chapter06.pdf","accessed":"2026-12-01"},"ruleStatus":"executable","processOnly":["no credit report, no appraisal, and no debt ratio calculation are documentation waivers, not eligibility relaxations beyond the suppressed rows","direct-loan subsidy recapture may not be financed in a streamlined-assist refinance","lender must verify the existing mortgage was paid as agreed for the preceding 12 months","the $50 net tangible benefit must be independent of any change in the annual fee","income may not exceed the adjusted annual income limit for the county or MSA"],"inputGaps":["streamlined-assist selection is keyed to underwriting.path == 'streamline'; plain streamlined (non-assist) refinances share the same loan purposes, so callers select by path or manual attachment"],"lastReviewed":"2026-12-01"},"variant":{"attachment":"optional","behavior":"producesVariants"}}$p$)
ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,updated_at=now();

-- Guarantee-fee pricing content. Matrix specs carry no metadata field, so
-- provenance lives here:
--   Source: FY 2027 conditional commitment notice (September 16, 2026) -
--   upfront guarantee fee 1.00 percent and annual fee 0.35 percent apply to
--   both purchase and refinance transactions, FY 2027 (2026-10-01 through
--   2027-09-30). Authority: 7 CFR 3555.107(g)/(h); statutory ceilings 3.5%
--   upfront / 0.5% annual. Fees are re-published each fiscal year (October)
--   and MUST be re-verified - this content is time-sensitive.
--   The annual fee is a recurring monthly fee for the LIFE OF THE LOAN
--   computed on the average annual scheduled unpaid principal balance, not a
--   one-time price adjustment. MPEx's price waterfall cannot dimensionally
--   represent recurring monthly fees, so the 0.35% annual fee is documented
--   here as a pricing-model gap rather than inserted as a misleading one-time
--   price adjustment. MPE-416 represents the upfront fee as a financed borrower-paid
--   guarantee-fee cost magnitude; recurring annual-fee support now exists, but the
--   average-scheduled-UPB basis still is not the canonical loan.amount basis, so the
--   annual fee remains documented rather than approximated.
CREATE OR REPLACE FUNCTION pg_temp.seed_simple_matrix(p_key text,p_expr text,p_value numeric,p_priority int,p_component jsonb DEFAULT NULL,p_activation jsonb DEFAULT NULL) RETURNS void AS $fn$
DECLARE spec jsonb; jdm jsonb;
BEGIN
  spec := jsonb_build_object('rows',jsonb_build_array(jsonb_build_object('id','match','expr',p_expr)),'cols',jsonb_build_array(jsonb_build_object('id','all','expr','true')),'cells',jsonb_build_object('match:all',p_value),'op','sum','priority',p_priority);
  IF p_component IS NOT NULL THEN
    spec := spec || jsonb_build_object('component',p_component);
  END IF;
  IF p_activation IS NOT NULL THEN
    spec := spec || jsonb_build_object('activation',p_activation);
  END IF;
  jdm := jsonb_build_object('nodes',jsonb_build_array(
    jsonb_build_object('id','in','type','inputNode','name','Request'),
    jsonb_build_object('id','mtx','type','decisionTableNode','name','Matrix','content',jsonb_build_object('hitPolicy','first','inputs',jsonb_build_array(jsonb_build_object('id','i1','name','cell','field','')),'outputs',jsonb_build_array(jsonb_build_object('id','o1','name','adjustment','field','adjustments[]')),'rules',jsonb_build_array(jsonb_build_object('_id','match:all','i1','(' || p_expr || ') and (true)','o1',p_value::text)))),
    jsonb_build_object('id','agg','type','expressionNode','name','Aggregate','content',jsonb_build_object('expressions',jsonb_build_array(jsonb_build_object('id','e1','key','adjustments','value','adjustments ?? []'),jsonb_build_object('id','e2','key','value','value','sum(adjustments ?? [])'),jsonb_build_object('id','e3','key','op','value','''sum''')))),
    jsonb_build_object('id','out','type','outputNode','name','Response')),
    'edges',jsonb_build_array(jsonb_build_object('id','e1','sourceId','in','targetId','mtx'),jsonb_build_object('id','e2','sourceId','mtx','targetId','agg'),jsonb_build_object('id','e3','sourceId','agg','targetId','out')));
  INSERT INTO matrices (key,kind,product_code,status,spec,jdm) VALUES (p_key,'llpa',NULL,'draft',spec,jdm)
  ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec,jdm=EXCLUDED.jdm,updated_at=now();
END
$fn$ LANGUAGE plpgsql;
SELECT pg_temp.seed_simple_matrix('llpa.usda.guaranteeFee','true',1.0,70,'{"type":"guaranteeFee","unit":"percentOfLoanAmount","timing":"financed","payer":"borrower"}'::jsonb,'{"loanTypes":["usda"]}'::jsonb);
