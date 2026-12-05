# USDA source notes - MPE-380 Phase 6 baseline

Accessed 2026-12-01. All facts below were confirmed against authoritative
USDA Rural Development publications and the eCFR text of 7 CFR Part 3555.

## Reference copy status

No local HB-1-3555 PDF existed before this phase. Acquisition of the
consolidated PDF was attempted on 2026-12-01 from the authoritative
channels:

- `https://www.rd.usda.gov/media/file/download/hb-1-3555-consolidated.pdf`
  (linked from <https://www.rd.usda.gov/resources/directives/handbooks>,
  "HB-1-3555 SFH Consolidated version", issuing agency RHS, issued
  May 5, 2025)
- `https://www.rd.usda.gov/files/hb-1-3555.pdf` (legacy consolidated copy)

Both endpoints return **HTTP 403** to non-browser programmatic clients in
this environment, so no PDF is committed in this phase. The individual
chapter PDFs are published at `https://www.rd.usda.gov/files/3555-1chapterNN.pdf`
(e.g. `3555-1chapter06.pdf`, `3555-1chapter10.pdf`, `3555-1chapter11.pdf`)
and the chapter-level download pages live under
`https://www.rd.usda.gov/media/file/download/3555-1chapterNN.pdf`.
A follow-up should commit the consolidated PDF from a browser-capable
machine with the filename `docs/usda-hb-1-3555-<download-date>.pdf`.

## Version baseline

- HB-1-3555 consolidated, (03-09-16) SPECIAL PN baseline, with chapter-level
  revisions. Relevant revisions:
  - Chapter 6 (Loan Purposes): revised 05-05-25, PN 640.
  - Chapter 10 (Credit Analysis): revised 05-06-24, PN 613.
  - Chapter 11 (Ratio Analysis): revised 11-25-25, PN 651 - implements the
    PITI ratio change effective **2025-11-04** (maximum PITI ratio 29%;
    the temporary 34% PITI allowance ended for applications received in
    GUS on or after 2025-11-04 per the September 16, 2025 SFHGLP notice).
- Guarantee/annual fee schedule: FY 2027 Conditional Commitment notice
  (September 16, 2026): upfront guarantee fee **1.00%**, annual fee
  **0.35%**, both purchase and refinance, effective for FY 2027
  (2026-10-01 through 2027-09-30). FY 2026 notice (September 8, 2025)
  set the same numbers. Regulatory ceilings: upfront 3.5% and annual 0.5%
  per 7 CFR 3555.107(g)/(h). Fees are re-published each fiscal year.

## Requirement mapping (chapter/section citations)

| Requirement | Source | MPEx treatment |
| --- | --- | --- |
| Property must be in an eligible rural area; properties no longer in an eligible rural area remain eligible for a refinance transaction | HB-1-3555 property eligibility; SFH streamlined-assist fact sheet (`RD-RHS-SFHStreamlinedAssistRefinanceLoans.pdf`) | executable - `rural.eligibility` row on `property.ruralEligible` input, waived for refinance of an existing USDA loan. Rural-area geocoding is a **data-gap**; the input fact is caller-supplied. |
| Owner-occupied principal residence; no investment property or temporary/short-term housing | 7 CFR 3555.151(c); HB-1-3555 Ch. 8 Section 8.2 | executable - `occupancy.primary` row on `property.occupancy`. |
| Household adjusted income may not exceed the applicable moderate-income limit (115% median family income family of limits) | 7 CFR 3555.151(a); 7 CFR 3555.10 "moderate income"; HB-1-3555 Ch. 8/9 | executable - `income.moderate` row on `borrower.amiRatio` (> 115). The limit itself is county/MSA- and household-size-specific: **data-gap**. `borrower.householdIncome` alone is insufficient; the caller must compute the ratio against the correct county limit. MPEx does not hardcode income tables. |
| Fixed-rate only; 30-year term (refinance term may not exceed 30 years) | HB-1-3555 Ch. 7 (Loan Terms); streamlined-assist fact sheet | executable - `amortization.mismatch` row (`arm` rejected); the catalog carries fixed 30-year USDA products only; the shared product term-bucket machinery still applies. |
| Maximum loan amount: up to 100% of appraised value plus the financed upfront guarantee fee | HB-1-3555 Ch. 6/7; SFH refinance matrix (`rd-sfh-refinancematrix.pdf`) | executable - `ltv.max` row at a 101% ceiling encoding appraised value plus the financed 1.00% upfront fee. Suppressed for streamlined-assist (no appraisal/LTV calculation). |
| No cash-out refinance; only refinance of existing USDA-financed or guaranteed debt | HB-1-3555 Ch. 6 Section 6.2 (7 CFR 3555.101): "SFHGLP cannot refinance mortgage debt that is not financed or guaranteed by USDA"; no cash-out option exists among the three refinance types | executable - `purpose.cashout` row. |
| PITI ratio 29% / total debt ratio 41% standards | HB-1-3555 Ch. 11 Section 11.2 (revised 11-25-25 PN 651, PITI effective 2025-11-04); 7 CFR 3555.151(h)(1)(i) | executable - `ratio.piti.*` / `ratio.td.*` rows. |
| Debt ratio waivers: GUS Accept/Accept-Full-Documentation files need no waiver; GUS Refer/Refer-with-Caution/manual files may exceed 29/41 only up to max 32% PITI / 44% TD, validated credit score of all applicants >= 680, plus documented compensating factors with Agency concurrence | HB-1-3555 Ch. 11 Section 11.3; USDA Time-Saving Tips (Oct 2022); PN 651 | executable in part - ratio rows exempt `underwriting.ausRecommendation == 'accept'`; between the standard and waiver ceilings a credit score < 680 fails. Compensating-factor documentation and Agency concurrence are **process-only**; presence of an approved waiver is an **input-gap** (no canonical fact), so the 29-32 / 41-44 band passes with score >= 680 on the assumption the lender documents a waiver. |
| No USDA-published minimum credit score; GUS determines acceptability; manual files require credit-score validation and tradeline history; lenders may impose score overlays | HB-1-3555 Ch. 10 (revised 05-06-24 PN 613); SFHGLP credit training | **process-only** - credit-history analysis is manual/GUS outcomes carried by `underwriting.*` inputs. The baseline intentionally has **no `fico.min` row** (the pre-phase-6 580 floor was a lender-style overlay, not agency guidance). Tenant/investor score overlays belong in separate overlay programs. |
| Streamlined-assist refinance: existing USDA direct/guaranteed loan; borrower current for preceding 12 months; no credit report, no appraisal, no DTI/LTV calculation; net tangible benefit of at least a $50 PITI reduction independent of the annual-fee change; new rate may not exceed the existing rate; term may not exceed 30 years | HB-1-3555 Ch. 6 Section 6.2 (PN 640); 7 CFR 3555.10 "streamlined-assist refinance"; streamlined-assist fact sheet; refinance matrix | executable - `usdaStreamline` overlay: suppresses ratio and LTV rows, adds `refi.existingusda`, `refi.seasoning`, `refi.paymenthistory`, `refi.nettangiblebenefit`, `refi.ratereduction` rules from `existingLoan.*` / `transaction.refinanceBenefit.*` inputs. |
| Non-streamlined and streamlined (non-assist) refinance: credit per Ch. 10, ratios per Ch. 11, no new appraisal for streamlined except direct loans with subsidy recapture | HB-1-3555 Ch. 6 Section 6.2; refinance matrix | covered by the base rules (credit/ratios still apply); appraisal and subsidy-recapture mechanics are **process-only**. |
| Upfront guarantee fee 1.00% / annual fee 0.35% (FY 2027), life-of-loan annual fee, both may be passed to the borrower | FY 2027 conditional commitment notice (2026-09-16); 7 CFR 3555.107(g)/(h); RD upfront/annual fee training | partially-executable - `llpa.usda.guaranteeFee` represents the 1.00% upfront fee as a financed borrower-paid guarantee-fee cost component. The annual fee is a recurring monthly fee for the life of the loan computed on average scheduled unpaid principal balance; because that basis is not canonical `loan.amount`, it is **not** approximated in the price waterfall and remains an input/data gap. The fee content is time-sensitive - re-verify each fiscal year (October). |
| Citizenship/qualified-alien status; modest-dwelling requirement; current-homeowner restrictions; not financially responsible for another RD loan; personal interview; income documentation | 7 CFR 3555.151(b)/(d)/(e); HB-1-3555 Ch. 8 Section 8.2 | **process-only** metadata on the `usda502` program - not evaluable from PII-free canonical inputs. |

## Input/data gaps recorded

- `input-gap` - approved debt-ratio-waiver fact (compensating factors plus
  Agency concurrence). Currently approximated: the 29-32% PITI / 41-44% TD
  band passes when credit score >= 680.
- `input-gap` - GUS underwriting recommendation granularity: the canonical
  `underwriting.ausRecommendation` normalized labels are used; `accept`
  covers GUS Accept and Accept-with-full-documentation for ratio purposes.
- `input-gap` - streamlined-assist selection is keyed to
  `underwriting.path == 'streamline'`; plain streamlined (non-assist)
  refinances share the same purposes, so callers select the overlay by
  path or manual attachment.
- `data-gap` - county/MSA moderate-income limits and household-size
  adjustments. `borrower.amiRatio` must be computed by the caller; no
  income tables are hardcoded.
- `data-gap` - rural-area geocoding. `property.ruralEligible` is a
  caller-supplied fact.
- `process-only` - appraisal, subsidy recapture, credit-score validation,
  tradeline history, citizenship, occupancy affidavits, guarantee-fee
  payment mechanics.
