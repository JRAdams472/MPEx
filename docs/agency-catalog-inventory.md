# Multi-agency catalog inventory and release baseline

MPE-415 phase 3 inventory. This document is the audit spine for the source-controlled catalog: every catalog row must have a lane, a source disposition, and an explicit treatment for facts that cannot yet execute.

## Catalog lanes

`products.catalog_lane` is catalog metadata, not an environment lane.

- `live` — realistic representative catalog eligible for default wide-open product search.
- `test` — regression/demo fixtures. These are excluded from default wide-open search, are included when `constraints.catalogLane = "test"`, and remain available when explicitly named in `constraints.products` or in legacy strict evaluation.

The test lane is additive because fixtures often depend on the same live rules/rate-sheet infrastructure. It is not a third publishing environment.

## Product inventory

| Product set | Lane | Disposition | Source baseline |
| --- | --- | --- | --- |
| `FNMA30`, `FNMA20`, `FNMA15`, `FNMA10`, `FNMA5ARM`, `FNMA7ARM`, `FNMA10ARM` | live | Fannie Mae conforming fixed/ARM representative retail catalog; exact terms and DU/manual execution paths are catalog dimensions. | `docs/agency-fnma-source-notes.md`; Selling Guide 2026-11-04, Eligibility Matrix 2026-04-01, LLPA Matrix 2026-09-30. |
| `FHLMC30`, `FHLMC20`, `FHLMC15`, `FHLMC10`, `FHLMC5ARM`, `FHLMC7ARM`, `FHLMC10ARM` | live | Freddie Mac conforming fixed/ARM representative retail catalog; exact terms and LPA/manual execution paths are catalog dimensions. | `docs/agency-fhlmc-source-notes.md`; Single-Family Seller/Servicer Guide Bulletin 2026-15. |
| `FHA30`, `FHA15`, `FHA5ARM` | live | FHA/government representative catalog with manual/streamline execution paths. | `docs/agency-fha-source-notes.md`; Handbook 4000.1 transmittal 2026-08-12. |
| `VA30`, `VA15`, `VA5ARM` | live | VA/government representative catalog with manual/streamline execution paths. | `docs/agency-va-source-notes.md`; VA Pamphlet 26-7, listed circulars, 38 USC/CFR citations. |
| `USDA30` | live | USDA Section 502 guaranteed representative fixed-rate catalog row. | `docs/agency-usda-source-notes.md`; HB-1-3555, 7 CFR 3555, FY2027 fee notice. |
| `JUMBO30` | test | Legacy unowned jumbo regression fixture. It is intentionally not agency-sourced content and no longer participates in realistic wide-open search. | Legacy representative example in `seed/001_demo.sql`; phase 12 replaces realistic non-agency search inventory with governed Harborview representative content. |
| `HVJ30`, `HVJ15`, `HVJ7ARM`, `HVJ30IO` | live | Representative Harborview Financial jumbo/non-agency catalog. Explicitly synthetic representative content, not a real investor guideline or universal non-agency eligibility claim. | `docs/investor-catalog-framework.md`; `seed/012_investor_catalog.sql`. |
| `CONV30`, `CONV15`, `CONV75ARM` | test | Legacy/demo conventional fixtures retained for regression and E2E coverage. They are no longer realistic catalog search results because the agency-specific FNMA/FHLMC catalog owns live conventional inventory. | Test fixture baseline in `seed/001_demo.sql`; not agency guidance. |
| Test-inserted rows such as `P*TEST`, `BF*`, `OVRT30`, `LANETEST` | test | Integration-test fixtures only. Tests must insert this lane explicitly when they create products. | Test source files, not catalog content. |

## Decision inventory

| Decision key/group | Owner catalog | Disposition and gap treatment |
| --- | --- | --- |
| `eligibility.base.fnma.fixed`, `eligibility.base.fnma.arm` | FNMA live catalog | Execution-aware representative baseline sourced to the FNMA Selling Guide and Eligibility Matrix citations in `docs/agency-fnma-source-notes.md`. County high-cost limits, complete DU finding granularity, appraisal/property review, and some manual-underwriting facts remain external inputs or process-only gaps. |
| `eligibility.base.fhlmc.fixed`, `eligibility.base.fhlmc.arm` | FHLMC live catalog | Execution-aware representative baseline sourced to the Freddie Mac Guide/Bulletin citations in `docs/agency-fhlmc-source-notes.md`. Indicator Score detail, complete LPA feedback, county limits, and manual-underwriting documentation remain gaps. |
| `eligibility.base.fha.fixed`, `eligibility.base.fha.arm` | FHA live catalog | Handbook 4000.1 baseline documented in `docs/agency-fha-source-notes.md`. County/MSA mortgage limits, exception facts, and TOTAL/manual document review remain external inputs or process-only gaps; upfront and recurring annual MIP economics execute as transparent cost components. |
| `eligibility.base.va.fixed`, `eligibility.base.va.arm` | VA live catalog | VA Pamphlet/circular baseline documented in `docs/agency-va-source-notes.md`. Residual-income table reference data, appraisal documents, and some exemption/disability evidence remain external inputs or process-only gaps; explicit funding-fee scenarios execute as cost components. |
| `eligibility.base.usda` | USDA live catalog | HB-1-3555/7 CFR 3555 baseline documented in `docs/agency-usda-source-notes.md`. County income limits, rural geocoding, GUS granularity, ratio-waiver concurrence, and the exact amortization-schedule basis of the recurring annual fee remain gaps. |
| `eligibility.base.fha`, `eligibility.base.va` | compatibility | Older shared government base keys retained for migrated catalogs and legacy fixtures. Live products use the fixed/ARM-specific bases above. |
| `eligibility.base.conventionalFixed`, `eligibility.base.conventionalArm` | test compatibility | Legacy conventional shared bases used by the test-lane CONV fixtures. They are regression content, not the live FNMA/FHLMC agency baseline. |
| `eligibility.base.jumbo` | representative non-agency | Investor-example baseline only. It is deliberately separate from agency guidance. |
| thin ARM product keys (`eligibility.FNMA5ARM`, `eligibility.FHLMC7ARM`, `eligibility.FHA5ARM`, `eligibility.VA5ARM`, and siblings) | live catalog mechanics | Product-specific fixed-period identity layers generated from catalog metadata. They do not carry independent agency guideline truth beyond the cited base decisions. |
| `eligibility.CONV75ARM` | test compatibility | Legacy 7/6 ARM product-layer fixture retained for regression coverage. |
| retired legacy product keys (`eligibility.CONV30`, `eligibility.CONV15`, `eligibility.FHA30`, `eligibility.FHA15`, `eligibility.JUMBO30`, `eligibility.VA30`) | migration compatibility | Fresh catalogs do not seed these keys. Migrated catalogs that already contain them receive a structured no-op draft product layer because immutable published history cannot be deleted; publishing the no-op row is the intentional convergence step. |

## Program inventory

| Program | Agency/lane | Disposition and source |
| --- | --- | --- |
| `homeReady` | FNMA | Executable/variant-producing overlay sourced to Selling Guide B5-6 and the Eligibility/LLPA matrices. Income, occupancy, purpose, >95% behavior, and LLPA waiver scope documented in `docs/agency-fnma-source-notes.md`. |
| `refiNow` | FNMA | Executable/variant-producing overlay sourced to the official RefiNow matrix and LL 2021-10. Cash-out-dollar, non-occupant, valuation, borrower-identity, and delivery facts remain gaps. |
| `homeStyleRenovation` | FNMA | Manual variant overlay; executable scope where canonical facts exist. Renovation escrow/draw/completion workflow is process-only. |
| `homeStyleEnergy` | FNMA | Process-heavy manual variant; standalone retired/ambiguous eligibility content is not invented. The authoritative fixed $500 LLPA credit is represented as a program-scoped cost component. |
| `mhAdvantage` | FNMA | Manufactured-housing variant. Sticker/label certification is an input gap; executable manufactured-home class and matrix constraints remain in base/overlay. |
| `fnmaHighBalance` | FNMA | Mandatory high-balance layer. Uses published fixed/ARM LLPA magnitudes through `llpa.fnma.highBalance.adder`; county/unit ceilings are external reference-data gaps. |
| `fnmaFirstTimeHomebuyerLlpaWaiver` | FNMA | Mandatory automatic waiver feature for the executable <=100% AMI first-time-buyer purchase branch of LLPA Matrix page 5. The <=120% high-cost-area branch and minimum-MI coverage-option input are documented gaps. |
| `temporaryBuydown` | FNMA/shared mechanics | Agency-constrained buydown feature. Subsidy accounting and economics remain a later pricing-phase item. |
| `homePossible`, `homeOne`, `refiPossible` | FHLMC | Variant-producing affordability/refinance overlays sourced to Guide chapters 4501/4605/4302. Indicator Score selection, Affordable Second, and non-occupant facts are documented gaps. |
| `choiceRenovation`, `choiceHome`, `greenChoice`, `fhlmcTemporaryBuydown` | FHLMC | Manual/conditional/mandatory variant overlays sourced to chapters 4607/5703.12/4606 and Section 4204.3. Completion, certification, appraisal, escrow, project-review, bought-down-rate schedule, and buydown documentation/custodial work remains process-only or input-gap content. |
| `superConforming` | FHLMC | Mandatory high-cost layer sourced to Guide sections 4603.1-4603.5. County/unit limits remain reference-data gaps. |
| `fha203b`, `fhaStreamline`, `fha203k`, `fha203h`, `fha247248` | FHA | Handbook-based overlays documented in `docs/agency-fha-source-notes.md`. Process-only documentation/appraisal/draw/disaster/tribal facts are not smuggled into unrelated canonical fields. |
| `vaStandard`, `vaIrrrl`, `vaEem` | VA | VA-sourced overlays. Funding-fee precision, exemption/disability facts, residual-income table inputs, and appraisal/document waivers are documented gaps or process-only metadata. |
| `usda502`, `usdaNonStreamlinedRefi`, `usdaStreamlinedRefi`, `usdaStreamline` | USDA | USDA-sourced umbrella and refinance-variant overlays. County income limits, rural geocoding, GUS granularity, ratio-waiver concurrence, documentation waivers, exact refinance loan composition, and exact annual-fee amortization scheduling remain documented gaps. |
| `highBalance` | non-agency/test compatibility | Legacy overlay scoped to non-agency rows so it cannot duplicate FNMA/FHLMC mandatory high-balance behavior. Retained for regression compatibility. |
| `tenantAlpha*` | tenant customization | Deliberate tenant-override examples. They are valid override/customization content, not agency baseline truth. |

## Matrix and pricing-data inventory

| Matrix/key group | Disposition and source |
| --- | --- |
| `limits.conforming` | Shared baseline conforming limit reference value. County-level high-cost limits are external reference data and remain a gap. |
| `llpa.fico-ltv` | Legacy representative FICO/LTV adjustment grid retained for pricing mechanics and non-FNMA regression tests; it is explicitly scoped away from FNMA products and is not represented as a current agency-published complete grid. |
| `llpa.fnma.creditLtv.*` | Complete FNMA purchase, limited-cash-out, and cash-out representative-credit-score/LTV grids from LLPA Matrix 2026-09-30 pages 2-4. Positive source charges are sign-inverted MPEx price adjustments; purchase/limited-cash-out apply only above 15-year terms while cash-out applies to all terms. |
| `llpa.fnma.features.*` | FNMA ARM, condo, investment/second-home, unit-count, and subordinate-financing LLPAs from LLPA Matrix pages 2-4. Rows are cumulative and share the `fnmaLlpa` waiver group. Detached condo, co-op, Community Seconds, and student-loan cash-out footnote exceptions remain canonical-input gaps. |
| `llpa.fnma.feature.manufacturedHome` | Flat 0.500% manufactured-home LLPA. It uses the separate `fnmaManufacturedHome` group so MH Advantage suppresses only the official footnote exception. |
| `llpa.fnma.highBalance.adder` | FNMA LLPA Matrix high-balance fixed/ARM percentage magnitudes, sign-inverted for MPEx price adjustments and overlay-scoped through mandatory `fnmaHighBalance`. Sparse cash-out columns above 80% are intentional. |
| `llpa.fnma.credit.*` | Source-faithful fixed-dollar investor credit cost components: HomeReady housing counseling ($500), HomeReady very-low-income first-time purchase ($2,500), and HomeStyle Energy ($500). They do not affect note price. RefiNow/HomePath appraisal-delivery credits remain input gaps. |
| `llpa.highBalance.adder` | Legacy non-agency/test high-balance matrix retained for fixture compatibility, overlay-scoped through the non-agency demo `highBalance` program; agency high-cost pricing uses the real `llpa.fnma.highBalance.adder`/`llpa.fhlmc.superConforming` matrices. |
| `llpa.fhlmc.creditLtv.purchase/noCashOut/cashOut`, `llpa.fhlmc.features.standard/cashOut`, `llpa.fhlmc.feature.manufacturedHome`, `llpa.fhlmc.superConforming` | Freddie Mac Exhibit 19 Credit Fees in Price (settlement dates on/after 2026-10-01, Bulletin 2026-15), encoded as negative price-point adjustments with per-agency row scoping. Details in `docs/agency-fhlmc-source-notes.md`. |
| `llpa.fhlmc.credit.greenChoice`, `llpa.fhlmc.credit.homePossibleVlip` | Fixed-dollar Credits for Credit Fees in the MPE-416 economics kernel: GreenCHOICE $500 and Home Possible VLIP $2,500 investor credits, overlay-scoped and outside every Credit Fee Cap. |
| `llpa.homeReady.cap`, `llpa.homePossible.cap` | Neutralized compatibility rows. The prior invented negative caps were not agency-faithful; empty compatibility artifacts preserve convergence without touching immutable history. The FNMA notes explain why orphaned/invented cap content must not become an always-on substitute for the agency LLPA waiver. |
| `llpa.term.conv30` | Exact-term pricing-mechanics fixture for legacy CONV30 regression coverage; test-lane content, not agency guidance. |
| `llpa.fha.ufmip`, `llpa.fha.annualMip*`, Section 247/248 premium artifacts | FHA upfront and recurring annual mortgage-insurance cost components. They preserve timing/basis/payment-effect semantics instead of being forced into note price. |
| `llpa.va.fundingFee`, `llpa.vaIrrrl.fundingFee` | VA funding-fee cost components driven by explicit entitlement, first/subsequent-use, down-payment, finance-election, and exemption facts. Boundary behavior is documented in `docs/agency-va-source-notes.md`. |
| `llpa.usda.guaranteeFee`, `llpa.usda.guaranteeFee.upfront`, `llpa.usda.annualFee` | FY2027 USDA guarantee-fee artifacts. The upfront fee is split by explicit financed/cash election on `baseLoanAmount`; the annual fee is a recurring monthly/life-of-loan cost component at the source rate. Exact average-scheduled-UPB amortization billing remains documented rather than falsely precise. |
| `llpa.tenantAlpha.priceOverlay` | Tenant-customization fixture proving override precedence; not agency source content. |
| Representative seeded rate sheets | Deterministic bootstrap ladders for local/dev evaluation. They are not agency pricing truth and must be replaced by governed index/import or tenant publication workflows in real use. |

## Seed/publish release hygiene audit

Findings before phase 3:

- `seed/001_demo.sql` used first-write-wins guards for decisions, programs, and matrices, so changed seed source could silently preserve stale rows in long-lived dev databases.
- Retired legacy product decisions could survive in migrated databases even though fresh seeds no longer create them; their bare-string reasons polluted composed verdicts.
- Older published rows could shadow refreshed draft seed rows in dev latest evaluation because draft-fill only applies to keys with no published row.
- Legacy/demo conventional products and integration-test products shared the realistic catalog namespace, so wide-open search could scan fixtures as though they were sellable products.
- CI/E2E publish behavior depended on the exact seeded key set, making fixture renames risky even when the fixture was never realistic catalog content.

Phase 3 dispositions:

- Seed artifact inserts are idempotent draft upserts; repeat seeding converges draft source intentionally without updating immutable published rows. Retired legacy product decisions receive conditional structured no-op shims only when they already exist in a migrated catalog.
- `SEED_REQUIRE_PUBLISHED_CONVERGENCE=1` enables release validation in `mpex::seed::run`. Validation fails when a dev draft artifact differs from the latest published row for the same key. Draft-only artifacts remain expected before first publish.
- `validate_published_convergence` compares decisions, matrices, rate sheets, and programs. Products are not versioned artifacts; expressions and tenant overrides are operator/customization content rather than agency seed truth.
- Product search defaults to the live lane. `catalogLane: "test"` is the explicit additive fixture lane, while explicit product selection remains available for strict regression tests.
