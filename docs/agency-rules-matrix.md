# Agency rules matrix

This is the inventory and traceability map for the seeded agency baseline added
by MPE-374. The rows distinguish **executable** content (evaluated by Zen),
**partially executable** content (some rules executable, remaining requirements
explicitly documented), and **process-only** content (operational or legal
requirements that must not be silently treated as eligibility logic).

Agency rules are versioned rule artifacts and seed data. Rust does not encode
agency-specific eligibility outcomes. Published artifacts remain immutable;
seed files update draft rows only through idempotent upserts.

## Source traceability convention

Every agency overlay program carries `metadata.source` with some combination of:

- `agency` and `document`
- publication/transmittal date
- section or page references
- canonical source URL
- referenced matrix/fact-sheet URL where the handbook incorporates one
- `lastReviewed`

Programs also classify gaps with `ruleStatus`, `processOnly`, `inputGaps`,
`dataGaps`, and `pricingNotes`. Shared base decisions do not currently have a
portable metadata envelope in their JDM contract, so their authoritative source
traceability lives in the seed-file citation blocks and in the agency source
notes linked below. Do not remove those comments when regenerating seeds.

## Artifact inventory

| Agency | Seed | Executable base decisions | Overlay programs | Pricing artifacts | Primary traceability |
|---|---|---|---|---|---|
| Fannie Mae | `seed/004_fnma_baseline.sql`; `seed/010_fnma_pricing.sql` | `eligibility.base.fnma.fixed`, `eligibility.base.fnma.arm`; FNMA products repointed to these bases | `homeReady`, `refiNow`, `homeStyleRenovation`, `homeStyleEnergy`, `mhAdvantage`, `fnmaHighBalance`, `fnmaFirstTimeHomebuyerLlpaWaiver`, `temporaryBuydown` | `llpa.fnma.creditLtv.*`, `llpa.fnma.features.*`, `llpa.fnma.feature.manufacturedHome`, `llpa.fnma.highBalance.adder`, `llpa.fnma.credit.*`; `llpa.homeReady.cap` intentionally neutralized | Selling Guide 2026-11-04; Eligibility Matrix 2026-04-01; LLPA Matrix 2026-09-30; details in `docs/agency-fnma-source-notes.md` |
| Freddie Mac | `seed/005_fhlmc_baseline.sql`; `seed/011_fhlmc_pricing.sql` | `eligibility.base.fhlmc.fixed`, `eligibility.base.fhlmc.arm`; FHLMC products repointed to these bases | `homePossible`, `homeOne`, `refiPossible`, `choiceRenovation`, `choiceHome`, `greenChoice`, `superConforming`, `fhlmcTemporaryBuydown`, `fhlmcFirstTimeHomebuyerCreditFeeCap`, `fhlmcDutyToServeCreditFeeCap` | `llpa.fhlmc.creditLtv.*`, `llpa.fhlmc.features.*`, `llpa.fhlmc.feature.manufacturedHome`, `llpa.fhlmc.superConforming`, `llpa.fhlmc.credit.*`; `llpa.homePossible.cap` intentionally neutralized | Seller/Servicer Guide 2026-11-04; Exhibit 19/19A current through Bulletin 2026-15; details in `docs/agency-fhlmc-source-notes.md` |
| FHA | `seed/006_fha_baseline.sql` | `eligibility.base.fha.fixed`, `eligibility.base.fha.arm`; FHA products repointed to these bases | `fha203b`, `fhaStreamline`, `fha203k`, `fha203h`, `fha247248` | `llpa.fha.ufmip` as a financed borrower-paid mortgage-insurance cost component | Single Family Housing Policy Handbook 4000.1, transmittal 2026-08-12; citations embedded in program metadata and seed comments |
| VA | `seed/007_va_baseline.sql` | `eligibility.base.va.fixed`, `eligibility.base.va.arm`; VA products repointed to these bases | `vaStandard`, `vaIrrrl`, `vaEem` | `llpa.va.fundingFee`, `llpa.vaIrrrl.fundingFee` | VA Lender's Handbook and program circular/fact-sheet references; details in `docs/agency-va-source-notes.md` |
| USDA | `seed/008_usda_baseline.sql` | `eligibility.base.usda`; no USDA ARM curve is seeded | `usda502`, `usdaNonStreamlinedRefi`, `usdaStreamlinedRefi`, `usdaStreamline` | `llpa.usda.guaranteeFee`, `llpa.usda.guaranteeFee.upfront`, `llpa.usda.annualFee` | HB-1-3555 with revision notices, 7 CFR Part 3555, refinance matrix, FY 2027 fee notice; details in `docs/agency-usda-source-notes.md` |
| Tenant example | `seed/009_tenant_customization.sql` | none; overlays compose over agency bases | `tenantAlphaStrictCredit`, `tenantAlphaStatePropertyExclusion`, `tenantAlphaPricingOverlay`, `tenantAlphaHomeReadyTightening` | `llpa.tenantAlpha.priceOverlay` | Synthetic PII-free tenant demonstration; `docs/tenant-customization.md` |

## Program execution matrix

| Program | Attachment | Executable emphasis | Explicit non-executable residue |
|---|---|---|---|
| `homeReady` | auto/both: <=80% AMI, purchase or limited cash-out | occupancy, purpose, >95% LTV restrictions, DU requirement, high-balance prohibition, buydown constraints, all-standard-LLPA waiver suppression, fixed-dollar counseling/very-low-income credits | education composition, seller-held subordinate financing, detailed Community Seconds facts |
| `refiNow` | auto/both: <=100% AMI rate/term refinance | agency/seasoning/payment-benefit inputs, one-unit primary, DTI and fixed-rate constraints | borrower identity, Texas 50(a)(6), prior-use, dollar cash-out cap, detailed payment history, appraisal/delivery state |
| `homeStyleRenovation` / `homeStyleEnergy` | manual | purpose/occupancy/unit/cost input checks where representable; HomeStyle Energy fixed-dollar credit activation | approval, draw, completion, escrow, as-completed value, and energy-improvement report details |
| `mhAdvantage` | manual | manufactured-home type, occupancy, DU path, ARM initial fixed period, relaxed manufactured LTV rule | sticker/feature verification and appraisal details |
| `fnmaHighBalance` | automatic above conforming limit | DU path, ratio ceilings, unit-specific footnote caps, national-ceiling approximation, high-balance LLPA matrix | county-specific high-cost limit reference data |
| `fnmaFirstTimeHomebuyerLlpaWaiver` | mandatory automatic waiver feature | <=100% AMI first-time-buyer purchase LLPA suppression with provenance | <=120% high-cost-area branch and minimum-MI coverage-option election facts |
| `temporaryBuydown` | manual | buydown type/funding/source constraints and program interaction rules | full invoice/escrow administration |
| `homePossible`, `homeOne`, `refiPossible` | auto/both or program-specific | income/purpose/occupancy, existing-loan agency/seasoning/benefit, LTV/TLTV/HTLTV and path distinctions | completion/education, exact benefit documentation, fixed-dollar credits |
| `choiceRenovation`, `choiceHome`, `greenChoice` | manual/auto feature-specific | representable property/type/cost/purpose constraints | renovation workflow, energy documentation, completion and certification process |
| `fhlmcTemporaryBuydown` | mandatory automatic when buydown terms are present | investment/cash-out prohibitions, term/type duration, and 5/6 ARM 3-4-unit prohibition | bought-down-rate schedule, lender-credit derivation, qualification-rate and custodial/documentation/delivery workflow |
| `superConforming` | automatic above conforming limit | LPA/manual distinctions and unit/ratio caps | county-specific high-cost limit reference data |
| `fha203b` | auto/both across purchase/refinance purposes | MDCS/max-financing, occupancy, unit, refinance distinctions, ARM constraints | adjusted value, inducements, appraisal, underwriting, residency, identity-of-interest exception detail, county-limit reference data |
| `fhaStreamline` | auto/manual streamline behavior | existing FHA loan/seasoning facts and suppression of ordinary credit decisioning where permitted | payment-history tiering and net tangible benefit documentation |
| `fha203k`, `fha203h`, `fha247248` | manual | only the representable property/leasehold/purpose constraints | consultant/draw workflow, disaster verification, tribal/DHHL approval and variant-specific MIP facts |
| `vaStandard` | auto/both | COE/entitlement facts, occupancy, purchase/cash-out constraints, ARM structure, funding-fee exemption separation | residual-income calculation, full entitlement restoration, appraisal/NOV, county-limit interaction |
| `vaIrrrl` | manual/streamline | existing VA loan, seasoning, payment-history and benefit inputs | complete payment-history derivation and closing/certification requirements |
| `vaEem` | manual | representable energy-cost constraints | energy audit/documentation and completion process |
| `usda502` | auto/both umbrella | rural flag, moderate-income input, primary occupancy, cash-out prohibition, GUS/manual ratio-waiver branches, term/amortization, upfront and recurring annual fee economics | geocoding/rural-map lookup, county income-limit table, GUS finding granularity, compensating-factor/Agency-concurrence adjudication, exact annual-fee amortization basis |
| `usdaNonStreamlinedRefi`, `usdaStreamlinedRefi`, `usdaStreamline` | variant-producing, selected by explicit `transaction.usdaRefinanceType` | existing USDA loan, seasoning/payment-history inputs, appraisal/LTV distinctions, streamlined-assist $50 payment/rate-benefit tests and ratio suppression | exact closing dates, delinquency severity derivation, subsidy recapture/soft-second payoff composition, borrower-continuity evidence |
| tenant Alpha overlays | manual/opt-in | tenant credit, state/property exclusions, pricing overlay, HomeReady tightening | tenant selection is deliberately not a platform primitive; callers opt in through `scenario.programs` |

## Cross-cutting signed-pricing convention

MPEx computes final price as base price plus signed **price-point** adjustments.
Agency price adjustments that reduce price therefore still appear as negative
legacy matrix values even when the agency publishes them as positive charges.
Non-price economics use MPE-416 cost components instead: FHA UFMIP, VA funding
fees, and the USDA upfront guarantee fee are positive financed borrower-paid
magnitudes classified as mortgage-insurance/funding-fee/guarantee-fee costs and
excluded from `adjustmentTotal`/`price`. Recurring or fixed-dollar amounts are
representable when their unit and basis are faithful; amounts whose basis the
canonical model cannot represent remain documented input/data gaps.


## Fast-follow tickets

Filed during Phase 8 close-out:

| Ticket | Gap |
|---|---|
| MPE-383 | FHA identity-of-interest and tenant/landlord exception facts |
| MPE-384 | versioned county/MSA loan and income limit reference data |
| MPE-385 | recurring and fixed-dollar pricing components — delivered by the MPE-416 economics kernel |
| MPE-386 | legacy camel-case reason-id normalization |
| MPE-387 | USDA rural eligibility/geocoding input automation |
| MPE-388 | VA residual-income calculation automation |
| MPE-389 | AUS findings interpretation adapters |
| MPE-390 | derived-input automation boundary |
