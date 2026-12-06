# Fannie Mae baseline source notes - MPE-376 Phase 2

Reference copies:

- `docs/fannie-mae-selling-guide-2026-11-04.pdf`, Selling Guide published November 4, 2026.
- Fannie Mae **Eligibility Matrix** dated April 1, 2026, with Desktop Underwriter Version 12.1 columns (`https://singlefamily.fanniemae.com/media/47926/display`). The Guide text repeatedly states that the Matrix is incorporated by reference; the Matrix supplies the LTV/CLTV/HCLTV, manual credit-score/reserve, and manual DTI tables that are not reproduced in the Guide PDF.
- Fannie Mae **Loan-Level Price Adjustment Matrix** dated September 30, 2026 (`https://singlefamily.fanniemae.com/media/9391/display`), incorporated by reference into the Guide. It supplies the exact high-balance percentage adjustments and program waiver/credit facts.
- Fannie Mae **RefiNow matrix** (`https://singlefamily.fanniemae.com/media/25951/display`), referenced by the Eligibility Matrix note and LL 2021-10. It supplies the executable RefiNow seasoning, DTI, credit, buydown, and refinance-benefit requirements used here; cash-out-dollar and non-occupant details remain input gaps.
- Fannie Mae **LL-2026-09**, Manual Underwriting Eligibility (`https://singlefamily.fanniemae.com/media/48401/display`), reviewed only as a future-dated change. Its revised manual-underwriting grid is effective for deliveries on or after February 22, 2027 and is intentionally not implemented in the current baseline.

## Exact sections used

| Area | Source used in `seed/004_fnma_baseline.sql` and `seed/010_fnma_pricing.sql` |
| --- | --- |
| Occupancy | B2-1.1-01: principal residences, one-unit second homes, investment properties; second-home and investment loans must be underwritten through DU with Approve/Eligible. |
| Ratio definitions | B2-1.2-01/-02/-03: LTV, CLTV, and HCLTV are independent ratio facts; the Matrix evaluates the highest applicable ratio. |
| Purchase / limited cash-out / cash-out purposes | B2-1.3-01, B2-1.3-02, B2-1.3-03. MPEx `rateTermRefi` is the canonical representation of Fannie Mae limited cash-out refinance for this baseline. |
| Fixed-rate constraints | B2-1.4-01: conventional fully amortizing fixed-rate first mortgages; temporary buydowns only where separately eligible. |
| ARM constraints | B2-1.4-02: fully amortizing ARMs, SOFR index, maximum 3% mortgage margin, initial fixed-period structure, and buydown interaction. |
| Temporary buydowns | B2-1.4-04: principal/second-home only, no cash-out or investment, maximum three-year period, annual increase limit, ARM restrictions. |
| Credit score behavior | B3-5.1-01: manual minimums are Matrix-based (620 fixed / 640 ARM floor subject to the matrix); DU casefiles do not have a separate minimum credit-score requirement because DU assesses creditworthiness. |
| DTI behavior | B3-6-02: manual maximum 36%, extendable to 45% only when Matrix credit/reserve requirements are met; DU maximum 50%. B2-1.3-03 adds six months reserves for DU cash-out loans over 45% DTI. |
| Standard DU ratio caps | Eligibility Matrix (2026-04-01) page 2. Implemented for primary/second-home/investment and purchase/limited-cash-out/cash-out permutations. |
| Standard manual matrix | Eligibility Matrix (2026-04-01) page 4. Implemented for principal residences, including alternative credit-score/reserve combinations at DTI <=36% and <=45%. Manual second-home/investment lending is independently blocked by B2-1.1-01. |
| Matrix exceptions and footnotes | Eligibility Matrix (2026-04-01) pages 7-9: high-balance DU-only, >95% restrictions, 2-4 unit high-balance caps, Community Seconds scope/105% CLTV limit and non-occupant-borrower ratio limits (documented input gaps), manufactured-housing DU-only, single-width manufactured-home scope using canonical `manufacturedHomeClass`, MH Advantage footnote caps, and RefiNow note. |
| High-balance | B5-1-01/-02 plus Matrix notes pages 7-8. DU-only; no ratios above 95%; strict `<85%` two-unit and `<75%` 3-4 unit high-balance footnote caps. LLPA Matrix pages 2-4 supply the fixed-rate/ARM percentage charges implemented as negative price adjustments in `llpa.fnma.highBalance.adder`. |
| Manufactured housing / MH Advantage | B2-3-02, B5-2-01/-02/-03, Matrix page 3 and note (4). Standard manufactured-housing restrictions are in the base; MH Advantage is a manual overlay because no canonical fact proves the sticker/label. |
| HomeStyle Renovation | B5-3.2-01/-02/-03/-04/-05/-06. Executable purpose/occupancy/unit rules are in the overlay; lender approval, appraisal, escrow, draws, completion, title, and insurance work is process-only metadata. |
| HomeStyle Energy | The 2026-11-04 Guide contains no standalone HomeStyle Energy chapter. B5-3.2-01 states that HomeStyle Renovation funds may cover energy improvements, so the overlay is preserved as process-only documentation rather than inventing retired standalone rules. LLPA Matrix page 6 supplies the fixed $500 credit implemented in `llpa.fnma.credit.homeStyleEnergy`. |
| HomeReady | B5-6-01/-02 and Matrix pages 3/5. Income <=80% AMI, principal-residence purchase/limited-cash-out scope, fixed/5-7-10-year ARM structure, and special >95% constraints. LLPA Matrix page 5 waives all LLPAs for HomeReady except applicable minimum-mortgage-insurance coverage option LLPAs. |
| RefiNow | Matrix note on page 8 plus the official RefiNow matrix pages 1-7 and LL 2021-10 reference. Implemented executable fixed/one-unit/primary/limited-cash-out scope, Fannie Mae ownership, 12-month canonical `monthsSeasoned`, <=65% DTI, no manual credit-score/reserve minimum, no temporary buydown, no high-balance loan, and canonical rate/payment refinance-benefit rules. The <=$250 cash-out fact, non-occupant/Community Seconds facts, borrower-identity, payment-history distribution, subordinate-lien, valuation, and delivery facts remain process-only/input gaps. |

## Implementation notes and intentional limitations

- The base decisions are `eligibility.base.fnma.fixed` and `eligibility.base.fnma.arm`; FNMA products are repointed by amortization. Thin ARM product decisions from seed 003 still enforce exact 5/7/10-year product identity.
- Decision rows are fail predicates collecting structured `{id,message,source}` objects into `reasons[]`; final verdict remains `eligible = len(reasons ?? []) == 0`.
- The fixed 360-month term bucket is implemented as 181-360 months rather than 241-360 because the agency catalog intentionally has a 20-year fixed product riding the 30-year curve. The 180-month bucket is 120-180 so the seeded 10-year product can ride the 15-year curve as cataloged.
- `limits.conforming * 1.5` is only a national-ceiling approximation. County-level high-cost limits are external reference data and remain a data gap.
- `manufacturedHomeClass` is canonical, so the single-width manufactured-home footnote is executable. Community Seconds status, the presence/qualifying use of a non-occupant borrower, cash-out dollars beyond the canonical purpose classification, all-occupying-borrower first-time-buyer status, title/ownership seasoning, cash-out delayed-financing facts, as-completed renovation value, structural renovation type, MH Advantage sticker/label, ARM adjustment caps/lookback/index-floor details, note rate, and bought-down rate are not canonical facts. They are documented in program metadata instead of being smuggled into unrelated fields or implemented against undocumented extension keys.
- Missing core canonical facts emit explicit `input.required.*` ineligibility reasons. Optional ratio facts CLTV/HCLTV are not required because they apply only when subordinate/HELOC financing exists.
- Cash-out ownership/seasoning rules in B2-1.3-03 are not fully executable because the canonical model lacks title-months, free-and-clear delayed-financing facts, and payoff composition. No hidden constants were invented.
- Fannie Mae ratio calculations have truncate/round-up delivery rules in B2-1.2-01. MPEx treats caller-supplied LTV/CLTV/HCLTV as already canonical scenario facts and does not recalculate them in rules.
- Matrix notes for high-balance unit caps worded with strict `<` thresholds are implemented strictly. Non-occupant and Community Seconds footnotes remain input gaps because the canonical model lacks those facts.
- HomeReady's all-LLPA waiver suppresses the source-curated `fnmaLlpa` and `fnmaManufacturedHome` exclusion groups with `program:homeReady` provenance. RefiNow does not waive standard LLPAs. The invented demo `llpa.homeReady.cap` and `llpa.homePossible.cap` artifacts are neutralized empty compatibility artifacts, so orphaned matrices cannot become always-on substitutes for the agency waiver.
- The high-balance matrix uses exact published percentage magnitudes, sign-inverted because MPEx matrix values are signed price adjustments added to base price while the LLPA Matrix publishes positive charges. It is sparse above the maximum eligible cash-out band because the LLPA Matrix publishes cash-out feature LLPAs only through 80% LTV.
- LL-2026-09 simplifies manual underwriting effective February 22, 2027. The seeded manual matrix intentionally follows the April 1, 2026 Eligibility Matrix in force at the review date rather than that future-dated revision.


## MPE-418 LLPA pricing completion

Phase 6 encodes the September 30, 2026 LLPA Matrix directly in `seed/010_fnma_pricing.sql`. Matrix artifact specs carry `metadata.source` provenance with the document date, URL, and page references.

Implemented price-adjustment artifacts:

- `llpa.fnma.creditLtv.purchase`, `llpa.fnma.creditLtv.rateTerm`, and `llpa.fnma.creditLtv.cashOut` — representative-credit-score/LTV grids. Purchase and limited-cash-out grids apply only to terms greater than 15 years; the cash-out grid applies to all terms. Loans without a credit score map to the lowest score row.
- `llpa.fnma.features.standard` and `llpa.fnma.features.cashOut` — ARM, condo, investment/second-home occupancy, two-to-four-unit, and subordinate-financing feature rows. Cash-out intentionally has no ARM row because the official cash-out additional-feature table does not publish one.
- `llpa.fnma.feature.manufacturedHome` — flat 0.500% manufactured-home charge. It is in the separate `fnmaManufacturedHome` exclusion group so MH Advantage suppression does not suppress unrelated feature rows.
- `llpa.fnma.highBalance.adder` — exact high-balance fixed/ARM charges, overlay-scoped through mandatory `fnmaHighBalance` and keyed by product amortization rather than a caller-preselected amortization dimension.

Published positive LLPA percentages are stored as negative signed price points because MPEx adds matrix values to note price. Rows and columns are cumulative exactly as the source requires. MPEx uses canonical gross `loan.ltv` columns and treats caller-supplied ratios as already delivery-rounded scenario facts; no hidden rounding layer was invented. The cash-out first column implements the source's explicit `<=30.00%` boundary.

Implemented waiver/credit economics:

- `homeReady` suppresses `fnmaLlpa` and `fnmaManufacturedHome` with `program:homeReady` provenance. This is waiver suppression of real standard components, not a negative cap or fabricated credit.
- `fnmaFirstTimeHomebuyerLlpaWaiver` executes the <=100% AMI first-time-buyer purchase waiver branch. The <=120% high-cost-area branch remains an input gap because high-cost-area status is not canonical.
- `llpa.fnma.credit.homeReadyHousingCounseling` ($500), `llpa.fnma.credit.homeReadyVeryLowIncome` ($2,500), and `llpa.fnma.credit.homeStyleEnergy` ($500) are fixed-dollar investor credit cost components. They never affect note price and carry `program:<code>` provenance through the overlay-scoped matrix activation path.
- The RefiNow appraisal/value-acceptance credit and HomePath appraisal/value-acceptance credit remain input gaps because canonical facts cannot prove the required appraisal/delivery state.
- The very-low-income HomeReady credit is time-bounded by delivery/MBS issue date in the source. MPEx implements the borrower/AMI/purpose facts but does not invent delivery-date inputs; that temporal/delivery condition is documented in matrix metadata.

Intentional non-implementations and interaction boundaries:

- Minimum mortgage-insurance coverage-option LLPAs are explicitly excepted from the waivers, but the coverage-option election and base/net-LTV distinction are not canonical pricing inputs yet. No minimum-MI charge is fabricated; therefore no waiver suppression group can accidentally suppress it.
- Duty to Serve waivers remain input gaps because high-needs rural-region, Native American/tribal-land, small-financial-institution, shared-equity, and ENERGY STAR/shared-equity preservation facts are not canonical.
- High-LTV refinance caps are not active product economics because the matrix states acquisition of high-LTV refinance loans is currently suspended. No active cap artifact was invented.
- Student-loan cash-out refinance SFC 841, detached condo SFC 588, Community Seconds SFC 118, co-op exclusion details, and appraisal/value-acceptance delivery states are not canonical facts. Their footnote exceptions are documented rather than smuggled into unrelated fields.
- Base rate-sheet selection remains product-based: FNMA variants use the same product curve unless an authoritative source defines a distinct curve. The LLPA matrix is matrix-driven pricing economics, not evidence for separate HomeReady/MH Advantage/HomeStyle base curves. The seeded 20-year and 10-year fixed products continue to ride their cataloged 30-year/15-year buckets as product/rate-sheet metadata.

Golden coverage in `tests/agency_catalog.rs` now proves multiple credit/LTV bands, the <=15-year purchase/limited-cash-out exception, cash-out's all-terms rule, purpose-specific grids, condo/occupancy/unit/subordinate features, ARM product-dimension behavior, high-balance fixed/ARM interactions, manufactured housing and MH Advantage suppression, HomeReady and first-time-buyer waiver provenance, and fixed-dollar credit components that do not affect note price.

## MPE-417 golden coverage close-out

Phase 5 re-checked Fannie Mae's authoritative selling-policy communications and confirmed the November 4, 2026 Selling Guide / SEL-2026-10 baseline remains current as of December 5, 2026. It did not need to invent replacement FNMA eligibility logic: the source-curated FNMA base decisions and program overlays were already present in `seed/004_fnma_baseline.sql` with Selling Guide / Eligibility Matrix provenance. The remaining gap was acceptance-style golden proof. `tests/product_search.rs::v2_fnma_program_feature_golden_matrix` now exercises wide-open FNMA fixed/ARM purchase discovery, cash-out eligibility, temporary-buydown boundary failure, and MH Advantage / HomeStyle Renovation / HomeStyle Energy variant expansion. Existing v2 tests separately prove HomeReady optional-variant isolation, mandatory high-balance layering, execution-path expansion, and agency-boundary behavior.
