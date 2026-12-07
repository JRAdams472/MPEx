# USDA source notes - MPE-423 Phase 11 completion

Reviewed 2026-12-07. Facts below are tied to authoritative USDA Rural
Development publications, the published Section 502 refinance matrix, and the
eCFR text of 7 CFR Part 3555. This file is the source-traceability note for
`seed/008_usda_baseline.sql`; it is not a substitute for the handbook.

## Reference copy status

No local HB-1-3555 PDF is committed. Acquisition was attempted from the
authoritative channels:

- `https://www.rd.usda.gov/media/file/download/hb-1-3555-consolidated.pdf`
  (linked from <https://www.rd.usda.gov/resources/directives/handbooks>)
- `https://www.rd.usda.gov/files/hb-1-3555.pdf` (legacy consolidated copy)
- chapter PDFs such as `https://www.rd.usda.gov/files/3555-1chapter06.pdf`,
  `3555-1chapter10.pdf`, and `3555-1chapter11.pdf`

The endpoints return HTTP 403 to non-browser programmatic clients in this
environment, so no source PDF is fabricated or committed. A follow-up may add a
browser-downloaded copy as `docs/usda-hb-1-3555-<download-date>.pdf`. Rule
content below carries handbook/chapter citations and access status rather than
pretending local PDF provenance exists.

## Version baseline

- HB-1-3555 consolidated, (03-09-16) SPECIAL PN baseline, with chapter-level
  revisions:
  - Chapter 6, Loan Purposes: revised 05-05-25, PN 640.
  - Chapter 10, Credit Analysis: revised 05-06-24, PN 613.
  - Chapter 11, Ratio Analysis: revised 11-25-25, PN 651. This implements the
    PITI change effective 2025-11-04: maximum standard PITI ratio 29%; the
    temporary 34% allowance no longer applies to applications received in GUS
    on or after that date.
- USDA Section 502 refinance matrix (`rd-sfh-refinancematrix.pdf`), the
  streamlined-assist fact sheet (`RD-RHS-SFHStreamlinedAssistRefinanceLoans.pdf`),
  and the SFH Loan Origination FAQ revised May 4, 2026
  (`rd-sfh-faqloanorigination.pdf`).
- FY 2027 Conditional Commitment notice (September 16, 2026): upfront guarantee
  fee **1.00%** and annual fee **0.35%** for purchase and refinance
  transactions, effective FY 2027 (2026-10-01 through 2027-09-30). Regulatory
  ceilings are 3.5% upfront and 0.5% annual under 7 CFR 3555.107(g)/(h). These
  fees are fiscal-year content and must be re-verified each October.

## Requirement mapping

| Requirement | Source | MPEx treatment |
| --- | --- | --- |
| Property must be in an eligible rural area. A property no longer in an eligible area may still be refinanced when the existing debt is USDA direct/guaranteed. | HB-1-3555 property eligibility; Ch. 6 Section 6.2; streamlined-assist fact sheet | Executable for purchase through `rural.eligibility` on caller-supplied `property.ruralEligible`. Refinance eligibility is instead controlled by explicit existing-USDA-loan rules. Rural geocoding remains a data gap. |
| Owner-occupied principal residence; no investment property or temporary/short-term housing. | 7 CFR 3555.151(c); HB-1-3555 Ch. 8 Section 8.2 | Executable - `occupancy.primary`. |
| Household adjusted income may not exceed the applicable moderate-income limit. | 7 CFR 3555.151(a); 7 CFR 3555.10 "moderate income"; HB-1-3555 Ch. 8/9 | Executable on caller-computed `borrower.amiRatio` (>115 fails). The May 2026 origination FAQ confirms adjusted annual maximum income limits apply to all guaranteed loans, so a missing ratio is an explicit conditional input for purchase and every refinance type. County/MSA/household-size limit lookup remains a data gap; no income table is hardcoded. |
| Fixed-rate only; maximum 30-year term for the guaranteed loan/refinance. | HB-1-3555 Ch. 7; refinance matrix | Executable - fixed-only base rule plus catalog term buckets. No USDA ARM curve is seeded. |
| Maximum loan amount generally up to 100% of appraised value plus the financed upfront guarantee fee. | HB-1-3555 Ch. 6/7; refinance matrix | Executable - `ltv.max` uses 101% when the FY 2027 fee is financed and 100% when it is cash-paid. Streamlined and streamlined-assist overlays suppress the LTV row because no new appraisal/LTV calculation is required in the documented cases. Exact payoff/closing-cost/subsidy-recapture composition remains an input gap. |
| No cash-out refinance; only existing USDA direct/guaranteed debt may be refinanced. | HB-1-3555 Ch. 6 Section 6.2; 7 CFR 3555.101 | Executable - `purpose.cashout` and `existingloan.usda`. Missing existing-loan facts are explicit conditional inputs rather than silent passes. |
| Standard ratios 29% PITI / 41% total debt. | HB-1-3555 Ch. 11 Section 11.2 (PN 651); 7 CFR 3555.151(h)(1)(i) | Executable - `ratio.piti.*` and `ratio.td.*` rows. Missing manual-underwriting ratio facts are explicit conditional inputs. |
| Debt-ratio waivers: GUS Accept/Accept-Full-Documentation files need no waiver. GUS Refer/Refer-with-Caution/manual files may exceed 29/41 only up to 32% PITI / 44% total debt, with validated applicant credit score at least 680 and documented compensating factors/Agency concurrence. | HB-1-3555 Ch. 11 Section 11.3; PN 651 | Partially executable. `underwriting.ausRecommendation == 'accept'` bypasses ratio rows. In the waiver band, credit score and the explicit upstream fact `underwriting.usdaRatioWaiverApproved` are required; false fails and missing is conditional in product search. MPEx does not adjudicate compensating factors or Agency concurrence. |
| USDA publishes no minimum credit score. GUS determines acceptability; manual files require credit-score validation and tradeline analysis. Lender score overlays are investor/lender policy, not base USDA rules. | HB-1-3555 Ch. 10 (PN 613) | Process/input fact. There is intentionally no base `fico.min` row. Credit score is required only when needed for the ratio-waiver branch. |
| Three refinance executions are distinct: non-streamlined, streamlined, and streamlined-assist. | HB-1-3555 Ch. 6 Section 6.2 (PN 640); refinance matrix | Executable selection through `transaction.usdaRefinanceType`: `nonStreamlined`, `streamlined`, or `streamlinedAssist`. The catalog has three mutually exclusive overlays; product search enumerates them as variants. Missing selection is a conditional input. |
| Non-streamlined refinance requires a new appraisal and credit/ratio analysis. | HB-1-3555 Ch. 6 Section 6.2; refinance matrix | `usdaNonStreamlinedRefi` overlay. LTV is required; base ratio/credit facts still apply. |
| Streamlined refinance does not require a new appraisal for an existing guaranteed loan except documented direct-loan subsidy-recapture cases; credit/ratio analysis still applies. | HB-1-3555 Ch. 6 Section 6.2; refinance matrix | `usdaStreamlinedRefi` overlay suppresses `ltv.max`; other credit/ratio rules remain. Subsidy-recapture handling remains process-only/input-gap. |
| Streamlined-assist refinance: no credit report, appraisal, property inspection, or debt-ratio calculation; borrower must be current with no default in the prior 12 months; new rate may not exceed the existing rate; at least a $50 reduction in principal, interest, and annual fee; no GUS underwriting. | HB-1-3555 Ch. 6 Section 6.2; 7 CFR 3555.10 "streamlined-assist refinance"; streamlined-assist fact sheet | `usdaStreamline` overlay suppresses LTV/ratio rows, rejects GUS, requires explicit payment-history facts, consumes caller-supplied `transaction.refinanceBenefit.paymentReductionAmount` and `rateReductionPercent`, and enforces the $50/rate-benefit tests. MPEx does not calculate the payment reduction upstream. |
| Existing USDA refinance loan must have closed at least 180 days before the Agency request and have no delinquency greater than 30 days in the previous 180 days. | HB-1-3555 Ch. 6 Section 6.2; refinance matrix | Executable with explicit canonical facts. `existingLoan.monthsSeasoned >= 6` is documented as a conservative proxy because exact note/request dates are not canonical. `existingLoan.paymentHistory.latePayments180Days` and `.current` are explicit inputs. Severity/exact day-count adjudication remains upstream verification. |
| FY 2027 upfront guarantee fee 1.00%; annual fee 0.35%; annual fee is recurring monthly for the life of the loan. | FY 2027 Conditional Commitment notice; 7 CFR 3555.107(g)/(h) | Executable pricing economics. `llpa.usda.guaranteeFee` is the financed upfront component and `llpa.usda.guaranteeFee.upfront` is the cash-paid upfront component, selected by explicit `transaction.usdaGuaranteeFeeFinanced`. Both use `basis: baseLoanAmount`. `llpa.usda.annualFee` is a distinct recurring/monthly cost component at the 0.35% source rate. |
| Official annual-fee basis is average annual scheduled unpaid principal balance. | 7 CFR 3555.107(h); USDA annual-fee training | Explicitly documented limitation. MPEx exposes the recurring source rate and a normalized annual comparison dollar amount on caller-supplied `loan.baseAmount`; it does not claim to reproduce the servicer's amortization-schedule billing amount. |
| Citizenship/qualified-alien status; modest-dwelling requirement; current-homeowner restrictions; not financially responsible for another RD loan; personal interview; income documentation. | 7 CFR 3555.151(b)/(d)/(e); HB-1-3555 Ch. 8 | Process-only metadata on `usda502`; not evaluable from the PII-free canonical model. |

## Input and data gaps still open

- Exact GUS recommendation granularity is normalized into
  `underwriting.ausRecommendation`; `accept` covers Accept and
  Accept-with-full-documentation for ratio purposes.
- `borrower.amiRatio` must be computed upstream against the correct county/MSA
  moderate-income limit and household size. MPEx neither geocodes nor stores
  income-limit tables.
- `property.ruralEligible` must be supplied by an upstream rural-eligibility
  determination.
- Exact closing/application dates are not canonical; six months of seasoning is
  the documented proxy for the 180-day refinance test.
- Partial financing of the upfront guarantee fee is not canonical; the fee
  election is currently binary financed/cash-paid.
- Exact maximum-loan composition (principal/interest payoff, eligible closing
  costs, soft seconds, subsidy recapture) remains outside the pricing waterfall.
- The recurring annual fee's exact average-scheduled-UPB amortization basis is
  upstream servicing economics. MPEx exposes source rate, recurrence, payer,
  basis metadata, and a normalized annual comparison amount without hiding the
  approximation in Rust.

## Explicitly rejected shortcuts

- No invented minimum USDA credit-score floor.
- No income-limit or rural-geography table hardcoded in seed content.
- No inference of refinance type from the generic `underwriting.path =
  "streamline"` execution lane. The type is explicit because the three USDA
  refinance programs have different requirements.
- No claim that the recurring annual-fee dollar amount is the exact serviced
  amortization amount.
