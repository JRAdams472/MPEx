# VA source notes — MPE-379 Phase 5 / MPE-422 Phase 10

Inventory refreshed 2026-12-07. VA retired the legacy consolidated Pamphlet 26-7 PDF path and now exposes the handbook by chapter through KnowVA, so no consolidated PDF is committed. KnowVA pages are JavaScript-gated in automated retrieval; the URLs below are the canonical chapter locations, supplemented here by the current eCFR API text and the official circular PDFs.

## Authoritative sources

- Chapter 3, The VA Loan and Guaranty: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314630/VA-Pamphlet-VAP26-7-Chapter-03-The-VA-Loan-and-Guaranty>
- Chapter 4, Credit Underwriting: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/topic/554400000027327/Chapter-04-Credit-Underwriting>
- Chapter 6, Refinancing Loans: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314671/VA-Pamphlet-VAP26-7-Chapter-06-Refinancing-Loans>
- Chapter 7, Loans Requiring Special Underwriting, Guaranty and Other Considerations: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314675/VA-Pamphlet-VAP26-7-Chapter-07-Loans-Requiring-Special-Underwriting-Guaranty-and-Other-Considerations>
- Chapter 8, Borrower Fees and Charges and the VA Funding Fee: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314677/VA-Pamphlet-VAP26-7-Chapter-08-Borrower-Fees-and-Charges-and-the-VA-Funding-Fee>
- Circular 26-23-06 Exhibit B, funding-fee rates for covered closings before November 14, 2031: <https://www.benefits.va.gov/HOMELOANS/documents/circulars/26-23-06-exhibitb.pdf>
- Circular 26-19-22 Change 1, IRRRL net tangible benefit/recoupment: <https://www.benefits.va.gov/HOMELOANS/documents/circulars/26_19_22_Change1.pdf>
- Circular 26-20-20, CMT-only ARM index: <https://www.benefits.va.gov/HOMELOANS/documents/circulars/26_20_20.pdf>
- 38 U.S.C. §3709, refinance seasoning/net tangible benefit/recoupment: <https://uscode.house.gov/us/usc/119-149/t38/s3709/>
- 38 U.S.C. §3707A, hybrid ARMs: <https://uscode.house.gov/us/usc/t38/s3707A/>
- 38 CFR §36.4306, cash-out refinancing: <https://www.ecfr.gov/current/title-38/chapter-I/part-36/subpart-B/section-36.4306>
- 38 CFR §36.4312, interest rates/ARM adjustment mechanics: <https://www.ecfr.gov/current/title-38/section-36.4312>
- 38 CFR §36.4340(e), residual-income guidelines and regional tables: <https://www.ecfr.gov/current/title-38/section-36.4340>
- 38 U.S.C. §3710(d), energy-efficient mortgage cost limit: <https://uscode.house.gov/us/usc/119-149/t38/s3710/>
- VA GovDelivery notice explaining migration away from the complete-handbook PDF link: <https://content.govdelivery.com/accounts/USVAVBA/bulletins/3678527>

## Requirement mapping

| Requirement | Source | MPEx treatment |
| --- | --- | --- |
| VA occupancy intent/primary residence | Pamphlet 26-7 Ch. 3 | executable `occupancy.primary` base reason, suppressed only for IRRRL where prior occupancy rules differ |
| COE/entitlement evidence | Pamphlet 26-7 Ch. 3 | executable `coe.required`, `entitlement.unavailable`, and `entitlement.exhausted`; missing amount/used facts are explicit `input.required.*` overlay reasons |
| No VA minimum credit score | Pamphlet 26-7 Ch. 4 | no `fico.min` row; lender credit-score overlays are tenant/investor content |
| Residual income analysis | Pamphlet 26-7 Ch. 4; 38 CFR 36.4340(e) | executable region/state, household-size, and loan-amount table; missing `loan.residualIncome`, `borrower.householdSize`, or `property.state` is conditional input, not a silent pass. Household inclusion/exclusion and military-base-benefit adjustments remain upstream underwriting facts. IRRRL suppresses the rows because credit underwriting is normally waived. |
| 41% DTI benchmark | Pamphlet 26-7 Ch. 4 | no automatic `dti.max` row; missing total DTI is conditional input for standard loans, while elevated DTI scrutiny/justification is process-only metadata |
| Purchase amount constrained by value/price plus permissible financed amounts | Pamphlet 26-7 Ch. 3/8 | conservative outer-bound rows on appraised value and purchase price using the 3.3% maximum funding-fee outer bound plus explicit energy-improvement cost; exact financed-fee accounting remains caller-supplied |
| Cash-out refinance | 38 CFR 36.4306 | executable `ltv.max` at 100%; operational disclosure/NTB requirements remain metadata |
| IRRRL seasoning, payment status, benefit, recoupment | Pamphlet 26-7 Ch. 6; 38 U.S.C. §3709; Circular 26-19-22 Change 1 | overlay checks existing VA loan, seven-month canonical seasoning proxy, current status, explicit upstream `netTangibleBenefit`, and caller-supplied `recoupmentMonths <= 36`; missing existing-loan, benefit, and recoupment facts are conditional inputs |
| VA ARM variants | Pamphlet 26-7 Ch. 7 | representative `VA1ARM`, `VA3ARM`, `VA5ARM`, `VA7ARM`, and `VA10ARM` products with product-specific fixed-period decisions |
| VA ARM index/margin/adjustment structure | Circular 26-20-20; Pamphlet 26-7 Ch. 7 | ARM base requires CMT index, positive margin, annual adjustment interval, and note caps no worse than the pamphlet maximums for the fixed-period class; missing note facts are conditional inputs and supplied nonconforming values hard-fail |
| ARM underwriting rate | Pamphlet 26-7 Ch. 7 | classified as an input/upstream payment calculation: one-year ARMs underwrite at initial rate + 1%, hybrid ARMs fixed at least three years may use the initial rate; MPEx does not derive the payment |
| Energy-efficient mortgage | Pamphlet 26-7 Ch. 7; 38 U.S.C. §3710(d) | overlay requires positive cost and caps cost at $6,000; eligible improvement/documentation/completion workflows are process-only |
| Funding-fee exemption and rates | Pamphlet 26-7 Ch. 8; Circular 26-23-06 Exhibit B | executable financed/upfront cost-component matrices using explicit exemption, explicit first-use flag, purpose, and purchase-price down-payment percentage; IRRRL is 0.5%; amounts use explicit `loan.baseAmount` |

## Funding-fee table represented in seed content

Circular 26-23-06 Exhibit B rates:

- Purchase/construction, first use: 2.15% when down payment is under 5%, 1.5% at 5% or more but under 10%, 1.25% at 10% or more.
- Purchase/construction, subsequent use: 3.3% when down payment is under 5%, then 1.5% / 1.25% in the same down-payment bands.
- Cash-out refinance: 2.15% first use, 3.3% subsequent use.
- IRRRL: 0.5%.
- Exempt borrowers: 0%.

The matrix uses `transaction.downPaymentPercent`, not LTV, because the circular bands are defined as a percentage of purchase price. Reduced down-payment bands do not apply to refinance loans. First-use and down-payment inputs are branch-dependent: they are required only after exemption is known to be false. Construction equity treatment is not represented because construction/permanent purpose is not yet canonical.

## Explicitly classified inventory rows not fabricated

- Construction/permanent loans, joint loans, farm residences, supplemental loans, Native American Direct Loans, assumptions, and manufactured homes not permanently affixed require separate product/feature modeling and are not silently folded into `vaStandard`.
- Existing-loan amortization/note-rate facts needed to calculate the exact fixed-to-fixed, fixed-to-ARM, and ARM-to-fixed IRRRL benefit branches.
- First-payment due date, exact 210-day calculation, and consecutive-payment count; `existingLoan.monthsSeasoned >= 7` is only a conservative proxy.
- Itemized fees, closing costs, lender credits, discount points, and monthly payment savings needed to calculate rather than consume `recoupmentMonths`.
- Exact financed-fee effects on gross note amount, payment, LTV/DTI, and amortization remain caller/upstream inputs through `loan.amount`, `loan.baseAmount`, ratio inputs, and payment inputs. MPEx itemizes the fee/base amount and product search can perform transparent generic arithmetic, but VA fee calculation and underwriting payment policy are not hardcoded in the eval path.
- Household-count inclusion/exclusion and the 38 CFR 36.4340(e)(4) military-base-benefit reduction are underwriting determinations upstream of `borrower.householdSize` and `loan.residualIncome`.
- ARM index lookback/rounding, conversion options, disclosure delivery, and payment recalculation are note/operational facts outside the current catalog.
- Notice of Value/appraisal, CAIVRS, entitlement restoration, credit documentation, and closing evidence.

## ARM cap provenance note

Pamphlet 26-7 Ch. 7 describes traditional ARMs at 1% annual/5% lifetime, hybrids fixed under five years at 1% initial/5% lifetime, and hybrids fixed five years or more at 2% initial/6% lifetime. MPEx implements subsequent-adjustment ceilings of 1% for fixed periods under five years and 2% for fixed periods of five years or more, following the handbook/proposed-rule 1/1/5 and 2/2/6 treatment. The currently codified 38 CFR 36.4312 text still reads differently for subsequent hybrid adjustments, and no final-rule alignment was found during this review. MPEx treats the Pamphlet values as maximum note caps, allows tighter caps, and does not fabricate lookback or rounding mechanics. This conflict is intentionally documented rather than resolved in Rust.

## Behavioral notes

- The pre-existing demo `eligibility.base.va` 620 FICO floor was not agency guidance and is intentionally absent from the replacement baseline.
- `eligibility.base.va` remains as a fixed-rate compatibility alias for direct references, while products use explicit `eligibility.base.va.fixed` / `.arm` keys.
- `borrower.va.fundingFeeFirstUse` replaced the prior `entitlementUsed > 0` subsequent-use proxy; entitlement facts remain entitlement evidence, not fee-table facts.
- Funding-fee artifacts are split by `transaction.vaFundingFeeFinanced` so output timing is explicit (`financed` versus `upfront`). Their `baseLoanAmount` basis prevents a financed fee from circularly increasing its own calculation basis.
