# Freddie Mac baseline source notes — MPE-377 Phase 3

Reference: `docs/freddie-mac-seller-servicer-guide-2026-11-04.pdf`, Bulletin 2026-15, published 2026-11-04.

Baseline sources: Section 4201.3 (amortization/terms, PDF pp. 528-529); Sections 4201.12-4201.13 (second home/investment restrictions, PDF pp. 536-542); Section 4203.1 (ratio matrix and 2026 amounts, PDF pp. 561-564); Section 4301.5(c) (cash-out seasoning, PDF pp. 618-619); Sections 4401.1-4401.2 (SOFR ARM/margin/qualifying-rate requirements, PDF pp. 653-658); Section 5102.2 (LPA/manual treatment, PDF pp. 983-985); Section 5401.2(d) (manual 45% DTI and cash-out capacity presumption, PDF pp. 1358-1359); Exhibit 25 (manual Indicator Score minima). Canonical `loan.hcltv` maps to Freddie HTLTV and `borrower.creditScore` is only a proxy for Indicator Score.

Program sources: Home Possible Chapter 4501 (PDF pp. 742-759); HomeOne Section 4605.1 (PDF pp. 818-823); Refi Possible Sections 4302.1-4302.5 (PDF pp. 636-644); CHOICERenovation Sections 4607.1/4607.4-4607.6 (PDF pp. 862-880); CHOICEHome Section 5703.12 (PDF pp. 1684-1690); GreenCHOICE Sections 4606.1-4606.4 (PDF pp. 824-841); super conforming Sections 4603.1-4603.5 (PDF pp. 812-816).

Known gaps kept as metadata: county/unit-specific high-cost limits; multi-borrower Indicator Score selection; Affordable Second identity and 105% TLTV exceptions; non-occupying borrower facts; financed-property counts; title-duration facts distinct from existing-loan seasoning; 60+ day delinquency severity; HPML/current-index facts; certified CHOICEHome status; renovation completion facts; appraisal/ACE, documentation, escrow, education, project review and delivery workflows.

## MPE-419 Phase 7 completion review — 2026-12-06

Authoritative channel checked: Freddie Mac Single-Family Seller/Servicer Guide and Bulletin 2026-15, published 2026-11-04 (`https://guide.freddiemac.com/`). The local comprehensive PDF is current through that bulletin. Bulletin selling updates were reviewed for eligibility impact: equity-buyout refinances are treated as no-cash-out refinances with process/documentation facts not currently canonical; VantageScore 4.0 is an input model fact and Exhibit 25 states that the same minimum Indicator Score applies regardless of credit-score model; ULDD, rental-income documentation, asset-verification, and system-license updates are process-only or no-impact for the current PII-free eligibility contract.

Artifact completion/corrections in this phase:

| Inventory row | Classification | MPEx treatment |
| --- | --- | --- |
| Fixed and SOFR ARM conforming products | executable-eligibility | `FHLMC30/20/15/10` and `FHLMC5ARM/7ARM/10ARM` retain exact term/ARM dimensions and LPA/manual execution paths. |
| Base purchase/no-cash-out ratio, occupancy, unit, term, DTI, and LPA/manual rules | executable-eligibility | `eligibility.base.fhlmc.fixed` and `.arm`; HTLTV maps to `loan.hcltv`, TLTV to `loan.tltv`. |
| Manual cash-out Indicator Score floor | executable-eligibility | corrected to Exhibit 25 cash-out bands: 620/680 at or below 70% and 720 above 70%, with second-home/investment manual remains ineligible. |
| Home Possible | mixed | corrected Freddie-specific ratio caps: fixed 1-unit 97%, fixed 2+-unit 95%, ARM 1-2-unit 95%, ARM 3-4-unit 75%; manufactured-home/CHOICEHome 97% interaction and Affordable Second 105% TLTV remain input/variant gaps. |
| HomeOne | mixed | fixed-rate LPA-Accept first-time-buyer overlay retained; certified CHOICEHome status is an input gap. |
| Refi Possible | mixed | Freddie-owned/seasoned/benefit/payment-history overlay retained; title duration and exact delinquency severity remain input gaps. |
| CHOICERenovation / GreenCHOICE | mixed | executable cost/purpose gates retained; completion, escrow, appraisal, and as-completed-value work is process-only/input-gap content. |
| CHOICEHome | mixed | purchase/no-cash-out purpose restriction added; LPA Accept, one-unit primary, and manufactured-home requirements retained. Certified label/notice, construction elements, final inspection, appraisal, and program-plus-ARM interaction remain input/process gaps. |
| Super conforming | mixed | mandatory layer retained; county/unit ceilings are reference-data gaps and manufactured homes remain ineligible. |
| Temporary subsidy buydown | partially executable | new `fhlmcTemporaryBuydown` mandatory variant implements cash-out/investment/term/type-term and 5/6 ARM 3-4-unit prohibitions from Section 4204.3. Bought-down-rate schedule, lender-credit-derived funding, qualification rate, custodial-account, documentation, servicing, and delivery facts are input/process gaps. |
| Equity buyout refinance | input-gap/process-only | Bulletin 2026-15 classifies it as no-cash-out, but canonical inputs do not identify equity-buyout proceeds, joint-ownership duration, inheritance exception, or written agreement. No fake executable outcome was added. |

## MPE-420 Phase 8 pricing completion — 2026-12-06

Authoritative pricing channel checked: Exhibit 19, Credit Fees, effective for Mortgages with Settlement Dates on or after 2026-10-01, current through Bulletin 2026-15 (11/04/2026), downloaded from the official Guide channel (`https://guide.freddiemac.com/euf/assets/pdfs/Exhibit_19.pdf`) and committed as `docs/freddie-mac-exhibit-19-credit-fees-2026-10-01.pdf`. Exhibit 19A, Credit Fee Cap Eligibility Criteria (Rev. 11/04/26), is committed as `docs/freddie-mac-exhibit-19a-credit-fee-caps-current.pdf`. Bulletin 2026-A extends the Home Possible VLIP $2,500 credit through Settlement Dates on or before 2027-02-28. Bulletin 2023-1 confirms all Credit Fees are assessed on LTV (secondary financing and super conforming were re-based from TLTV in 2023).

Pricing facts implemented in `seed/011_fhlmc_pricing.sql`:

| Inventory row | Classification | MPEx treatment |
| --- | --- | --- |
| Purchase/no-cash-out/cash-out Base Grids (Indicator Score x LTV) | executable-pricing | `llpa.fhlmc.creditLtv.purchase/noCashOut/cashOut`; positive published fees are negative price-point adjustments; no-score deliveries price the <640 row. The purchase/no-cash-out exception is by product type (10/15-year FRM exempt), not FNMA's term-length test; cash-out has no term exception and ends at 80% LTV. |
| Special Attributes grids (ARM, condo, investment, manufactured, units>1, second home, secondary financing) | executable-pricing | `llpa.fhlmc.features.standard/cashOut`, cumulative per Exhibit 19 item 3; manufactured homes split into `llpa.fhlmc.feature.manufacturedHome` so the CHOICEHome footnote-7 exemption can suppress it. Detached-condo exemption, HELOC-zero-balance and Affordable Second exemptions are input gaps. |
| Super Conforming FRM/ARM fee rows | executable-pricing | `llpa.fhlmc.superConforming`, overlay-scoped through the mandatory `superConforming` program, replacing the legacy generic `llpa.highBalance.adder` reference. |
| Credit Fee Caps (Section 1) | executable-pricing (partial) | Cap of 0.000% is behaviorally identical to suppression in the representable domain (all in-price fees are non-negative; both fixed-dollar credits sit outside the cap by footnote 1). Implemented as `suppressGroups` with program provenance: `homePossible` (all attached HP loans are <=80% AMI primary purchase/no-cash-out), new mandatory `fhlmcFirstTimeHomebuyerCreditFeeCap` (<=100% AMI purchase primary; 120% high-cost branch is an input gap), new mandatory `fhlmcDutyToServeCreditFeeCap` (manufactured-home branch only; CHOICE-product/CLT/resale/rural/SFI branches are input gaps). Refi Possible has NO cap — the prior demo suppression was removed. |
| Credits for Credit Fees (Section 2) | executable-pricing (partial) | GreenCHOICE $500 fixed-dollar credit (`llpa.fhlmc.credit.greenChoice`, overlay-scoped, outside caps); Home Possible VLIP $2,500 fixed-dollar credit (`llpa.fhlmc.credit.homePossibleVlip`, <=50% AMI first-time-buyer purchase; settlement-date window documented, not executed). Refi Possible $500 appraisal cost offset depends on the Section 4302.5 valuation outcome — input gap, not implemented. |
| Custom Mortgage Insurance Options grid | input-gap | MI coverage-option election is not a canonical input; the grid is documented but not executable. It is outside every cap by footnote 1. |
| CHOICEHome attachment | eligibility/pricing fidelity correction | `choiceHome` no longer auto-attaches to every manufactured home; certification status is a documented input gap, so the program is manual/variant-only, mirroring FNMA MH Advantage. Ordinary manufactured homes now correctly pay the 0.500% fee unless the CHOICEHome execution is explicitly selected. |
| Chapter 6303 assessment/billing/netting, Loan Selling Advisor delivery, SFC K10 | process-only | documented metadata only |

The legacy demo `llpa.fico-ltv` matrix rows are re-scoped to exclude `fhlmc` so real credit-fee grids never double-count; it survives for non-agency fixtures only. Freddie and FNMA matrices are agency-scoped in both directions and golden-tested for non-crossing.
