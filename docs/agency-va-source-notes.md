# VA baseline source notes — MPE-379 Phase 5

Accessed 2026-12-01. VA retired the legacy consolidated Pamphlet 26-7 PDF path and now exposes the handbook by chapter through KnowVA, so no consolidated PDF is committed in this phase.

## Authoritative sources

- Chapter 3, The VA Loan and Guaranty: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314630/VA-Pamphlet-VAP26-7-Chapter-03-The-VA-Loan-and-Guaranty>
- Chapter 4, Credit Underwriting: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000330850>
- Chapter 6, Refinancing Loans: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314671/VA-Pamphlet-VAP26-7-Chapter-06-Refinancing-Loans>
- Chapter 7, Loans Requiring Special Underwriting, Guaranty and Other Considerations: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314675/VA-Pamphlet-VAP26-7-Chapter-07-Loans-Requiring-Special-Underwriting-Guaranty-and-Other-Considerations>
- Chapter 8, Borrower Fees and Charges and the VA Funding Fee: <https://www.knowva.ebenefits.va.gov/system/templates/selfservice/va_ssnew/help/customer/locale/en-US/portal/554400000001018/content/554400000314677/VA-Pamphlet-VAP26-7-Chapter-08-Borrower-Fees-and-Charges-and-the-VA-Funding-Fee>
- Circular 26-23-06 Exhibit B, current funding-fee rates: <https://www.benefits.va.gov/HOMELOANS/documents/circulars/26-23-06-exhibitb.pdf>
- Circular 26-19-22 Change 1, IRRRL net tangible benefit/recoupment: <https://www.benefits.va.gov/HOMELOANS/documents/circulars/26_19_22_Change1.pdf>
- Circular 26-20-20, CMT-only ARM index: <https://www.benefits.va.gov/HOMELOANS/documents/circulars/26_20_20.pdf>
- 38 U.S.C. §3709, refinance seasoning/net tangible benefit/recoupment: <https://uscode.house.gov/us/usc/119-149/t38/s3709/>
- 38 CFR §36.4306, cash-out refinancing: <https://www.ecfr.gov/current/title-38/chapter-I/part-36/subpart-B/section-36.4306>
- 38 U.S.C. §3710(d), energy-efficient mortgage cost limit: <https://uscode.house.gov/us/usc/119-149/t38/s3710/>
- VA GovDelivery notice explaining migration away from the complete-handbook PDF link: <https://content.govdelivery.com/accounts/USVAVBA/bulletins/3678527>

## Requirement mapping

| Requirement | Source | MPEx treatment |
| --- | --- | --- |
| VA occupancy intent/primary residence | Pamphlet 26-7 Ch. 3 | executable `occupancy.primary` base reason, suppressed only for IRRRL where prior occupancy rules differ |
| COE/entitlement evidence | Pamphlet 26-7 Ch. 3 | executable `coe.required`, `entitlement.unavailable`, `entitlement.exhausted` rows using `borrower.va.*` facts |
| No VA minimum credit score | Pamphlet 26-7 Ch. 4 | no `fico.min` row; lender credit-score overlays are tenant/investor content |
| Residual income analysis | Pamphlet 26-7 Ch. 4 | executable only for explicit nonpositive `loan.residualIncome`; authoritative region/family-size tables are input/data gaps |
| 41% DTI benchmark | Pamphlet 26-7 Ch. 4 | no automatic `dti.max` row; elevated DTI requires underwriting scrutiny/justification and is process-only metadata |
| Purchase amount constrained by value/price plus permissible financed amounts | Pamphlet 26-7 Ch. 3/8 | conservative outer-bound rows on appraised value and purchase price using a 3.3% maximum funding-fee proxy plus explicit energy-improvement cost |
| Cash-out refinance | 38 CFR 36.4306 | executable `ltv.max` at 100%; operational disclosure/NTB requirements remain metadata |
| IRRRL seasoning, payment status, benefit | Pamphlet 26-7 Ch. 6; 38 U.S.C. §3709; Circular 26-19-22 Change 1 | overlay checks existing VA loan, seven-month canonical seasoning proxy, current status, and absence of supported rate/payment benefit when explicit benefit inputs are all nonpositive |
| VA ARM index/margin | Circular 26-20-20; Pamphlet 26-7 Ch. 7 | ARM base requires canonical CMT index and positive margin; adjustment caps/lookback/rounding remain input gaps |
| Energy-efficient mortgage | Pamphlet 26-7 Ch. 7; 38 U.S.C. §3710(d) | overlay requires positive cost and caps cost at $6,000; eligible improvement/documentation/completion workflows are process-only |
| Funding-fee exemption and rates | Pamphlet 26-7 Ch. 8; Circular 26-23-06 Exhibit B | executable matrices for exempt, purchase first/subsequent use by LTV band, cash-out first/subsequent use, and 0.5% IRRRL fee |

## Input/data gaps intentionally not fabricated

- Region and household/family size needed to apply the VA residual-income table.
- Existing-loan amortization for fixed-to-fixed versus ARM-to-fixed IRRRL benefit branches.
- First-payment due date, exact 210-day calculation, and consecutive-payment count; `existingLoan.monthsSeasoned >= 7` is only a conservative proxy.
- Fees, closing costs, lender credits, and discount-point source needed for 36-month IRRRL recoupment.
- Down-payment percent distinct from LTV and base-loan-versus-financed-fee split.
- ARM adjustment caps, lifetime cap, index lookback/rounding, conversion-option facts.
- Notice of Value/appraisal, CAIVRS, entitlement restoration, credit documentation, and closing evidence.

## Behavioral notes

- The pre-existing demo `eligibility.base.va` 620 FICO floor was not agency guidance and is intentionally absent from the replacement baseline.
- `eligibility.base.va` remains as a fixed-rate compatibility alias for direct references, while products use explicit `eligibility.base.va.fixed` / `.arm` keys.
- Funding-fee `entitlementUsed > 0` is a subsequent-use proxy. It is documented because the canonical model has no explicit first-use flag.
