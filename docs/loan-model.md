# Loan model

The loan model is the single input contract for both eligibility and pricing
evaluation. It is **PII-free** — it carries loan/scenario attributes only, never
names, SSNs, addresses, account numbers, or dates of birth. Evaluation is
idempotent: the response depends only on this payload plus the resolved rule
revision (`asOf`).

Submitted as `loan` in `POST /api/evaluate/*` request bodies. All fields are
optional and backwards compatible; unknown extension fields are preserved and
visible to rules. The API validates the shape of typed fields (number, boolean,
object, or enum-like string) and does not encode agency-specific outcomes in
Rust. Product search has a separate transparent input-preparation layer for a
small set of generic arithmetic facts; see `docs/product-input-preparation.md`.
When product search performs inline pricing, that pricing uses the same canonical
model after catalog-dimension injection, scoped overrides, derivations, and variant
resolution — the caller does not reshape this contract into a second per-product
loan payload.

## Canonical shape

```jsonc
{
  "loan": {
    "purpose": "purchase",            // purchase | rateTermRefi | streamlineRefi | cashOutRefi
    "type": "conventional",           // conventional | fha | va | usda | jumbo
    "amount": 450000,
    "baseAmount": 440000,              // explicit base amount before financed agency fees
    "noteRate": 6.375,
    "qualifyingRate": 7.0,
    "principalInterestPayment": 1875.50,
    "proposedHousingPayment": 2350.25,
    "additionalMonthlyHousingCost": 474.75,
    "termMonths": 360,
    "amortization": "fixed",          // fixed | arm
    "arm": {                          // only when amortization = arm
      "initialFixedMonths": 84,
      "index": "SOFR",
      "margin": 2.75,
      "adjustmentIntervalMonths": 12,
      "initialAdjustmentCapPercent": 2.0,
      "periodicAdjustmentCapPercent": 2.0,
      "lifetimeCapPercent": 6.0
    },
    "interestOnly": false,
    "ltv": 80.0,
    "cltv": 80.0,
    "hcltv": 80.0,
    "tltv": 80.0,
    "dti": 36.0,                      // legacy total-DTI alias; prefer totalDti in new rules
    "totalDti": 36.0,
    "housingExpenseRatio": 24.0,
    "residualIncome": 2450,
    "units": 1
  },
  "property": {
    "type": "sfr",                    // sfr | condo | townhouse | multiUnit2_4 | manufactured | pud
    "occupancy": "primary",           // primary | secondHome | investment
    "state": "TX",
    "county": "Travis",               // input for county-level loan-limit rules
    "appraisedValue": 562500,
    "purchasePrice": 562500,
    "ruralEligible": false,
    "projectApprovalStatus": "notRequired", // approved | conditionallyApproved | notApproved | notRequired
    "projectApprovalSource": "lender",
    "manufacturedHomeClass": "multiWide",
    "aduCount": 0,
    "leasehold": false,
    "declaredDisasterArea": false,
    "disasterType": "femaMajor"
  },
  "borrower": {
    "creditScore": 740,               // representative credit score
    "creditModel": "FICO",            // FICO | VantageScore | F10T | future string
    "minimumDecisionCreditScore": 720,
    "creditScoreSource": "triMerge",  // triMerge | singleBureau | jointMerged | future string
    "householdIncome": 118000,
    "monthlyIncome": 8200,             // monthly qualifying income after source inclusion rules
    "monthlyDebt": 725,                // recurring monthly debt excluding proposed housing
    "householdSize": 4,                 // household-member count for VA residual-income rules
    "amiRatio": 75.0,                 // area median income ratio, percent
    "firstTimeBuyer": false,
    "selfEmployed": false,
    "reservesMonths": 6,
    "escrowWaiver": false,
    "homeownershipEducationComplete": false,
    "housingCounselingComplete": false,
    "va": {
      "entitlementAmount": 766550,
      "entitlementUsed": 0,
      "coeStatus": "confirmed",       // confirmed | notConfirmed | notRequired | future string
      "fundingFeeExempt": false,
      "fundingFeeFirstUse": true
    }
  },
  "scenario": {
    "lockTermDays": 30,
    "programs": ["homeReady"]         // explicit shopper program/feature requests; investor overlays resolve automatically
  },
  "underwriting": {
    "path": "du",                     // manual | du | lpa | streamline | gus | future string
    "ausRecommendation": "approveEligible", // normalized AUS result; future strings pass through
    "identityOfInterest": false,
    "tenantLandlordRelationship": false,
    "usdaRatioWaiverApproved": true
  },
  "transaction": {
    "temporaryBuydown": {
      "type": "2-1",                  // 1-0 | 2-1 | 3-2-1 | future string
      "termMonths": 24,
      "fundingSource": "seller"
    },
    "renovationCost": 28000,
    "renovationType": "standard",
    "energyImprovementCost": 6500,
    "downPaymentPercent": 20.0,         // down payment / purchase price, percent; distinct from LTV
    "vaFundingFeeFinanced": true,
    "usdaRefinanceType": "streamlinedAssist", // nonStreamlined | streamlined | streamlinedAssist
    "usdaGuaranteeFeeFinanced": true,
    "financedFees": {
      "total": 6750,
      "upfrontMip": 3500,
      "vaFundingFee": 2150,
      "usdaGuaranteeFee": 1100
    },
    "refinanceBenefit": {
      "rateReductionPercent": 0.75,
      "paymentReductionAmount": 224.75,
      "paymentReductionPercent": 10.7,
      "netTangibleBenefit": true,
      "recoupmentMonths": 24
    }
  },
  "existingLoan": {
    "agency": "fnma",                 // fnma | fhlmc | fha | va | usda | nonAgency | future string
    "type": "conventional",
    "monthsSeasoned": 18,
    "paymentHistory": {
      "latePayments180Days": 0,
      "latePayments12Months": 0,
      "latePayments24Months": 1,
      "monthsSinceLastLatePayment": 14,
      "current": true
    },
    "currentPayment": 2100.25,
    "proposedPayment": 1875.50
  },
  "referenceData": {
    "source": "county-limit-service",
    "version": "2026-01",
    "asOf": "2026-01-31",
    "countyLoanLimit": 832750,
    "highCostCeiling": 1249125,
    "householdIncomeLimit": 118000,
    "vaResidualIncomeRequirement": 1010,
    "usdaRuralEligible": true
  }
}
```

Rules reference paths like `loan.ltv`, `property.occupancy`,
`borrower.creditScore`, `borrower.minimumDecisionCreditScore`,
`underwriting.path`, `transaction.temporaryBuydown.type`, and
`existingLoan.monthsSeasoned` directly in ZEN expressions.

## Contract notes

- **Credit variants** — `borrower.creditScore` remains the representative-score
  field used by existing rules. `borrower.minimumDecisionCreditScore` is the
  agency decision-score variant (MDCS-style input). `creditModel` and
  `creditScoreSource` describe the score input; they are facts, not eligibility
  outcomes.
- **Ratio variants** — `ltv`, `cltv`, `hcltv`, and `tltv` are independent
  caller-supplied ratio facts. `dti` is the legacy total-DTI alias; product
  search normalizes it to `totalDti` when needed and can derive transparent
  housing/total ratios from explicit monthly payment, debt, and income inputs.
  `residualIncome` remains a separate upstream-calculated input.
- **Pricing amount basis** — `loan.amount` remains the default currency basis
  used when converting percent-of-loan cost components to dollars. Cost
  components with explicit `basis: "baseLoanAmount"` metadata instead use the
  caller-supplied `loan.baseAmount` so financed-fee economics can be calculated
  before the financed premium/fee is added. MPEx does not infer whether a
  scenario amount is base, financed, or total loan amount.
- **Underwriting** — `underwriting.path` normalizes manual, DU, LPA,
  streamline, and GUS paths. `ausRecommendation` uses normalized labels such as
  `approveEligible`, `approveIneligible`, `accept`, `caution`, `refer`,
  `referWithCaution`, `ineligible`, or `outOfScope`; future/source-specific
  strings pass through so the contract remains additive.
- **Transactions and refinance** — temporary-buydown, renovation, energy, and
  payment/rate-reduction inputs are facts only. Streamline/net-tangible-benefit
  decisions belong in rules content.
- **Existing loan** — seasoning, payment-history, agency/type, and current vs
  proposed payment support IRRRL/streamline-style rules without storing note
  dates, loan numbers, or other identifiers.
- **Property/project** — rural eligibility, project approval, manufactured-home
  class, ADU count, leasehold, and disaster classifications are caller/source
  supplied facts. Geocoding, county-limit lookup, borrower residual-income
  calculation, AUS interpretation, and policy-specific derivation remain
  explicit upstream automation, not hidden eval-time behavior. The
  `referenceData` object carries resolver provenance/version plus resolved
  limit values. Agency rule content may compare the
  supplied residual income with published tables, but it does not calculate the
  borrower's residual income from income, debts, or shelter expense.
- **Enum-like strings** — documented values are the canonical vocabulary. Where
  the Rust type has an `Other` string variant, unknown future strings validate
  and pass through unchanged; finite enums such as `loan.purpose`, `loan.type`,
  `property.type`, and `property.occupancy` still reject unknown values.
- **Golden fixture** — `tests/fixtures/canonical_agency_loan.json` is a maximal
  schema-coverage fixture, not a realistic borrower scenario. It proves parse,
  type-validation, and ZEN visibility for the canonical facts.

### FHA/TOTAL and streamline extension facts

`underwriting.path` accepts source strings such as `total`, `totalScorecard`, or
`fhaTotal` in addition to the normalized manual/DU/LPA/streamline vocabulary.
`identityOfInterestException` and caller-attested `compensatingFactors` are
facts; document adjudication remains outside evaluation. FHA inputs
`fhaUpfrontMipFinanced`, `documentedHomeImprovementUse`,
`debtConsolidationCashOut`, `property.energyEfficientHome`,
`borrower.hasNonOccupyingCoBorrower`, and
`borrower.nonOccupyingCoBorrowerFamilyMember` make agency overlays explicit.
`transaction.refinanceBenefit` may also carry `netTangibleBenefit`,
`termReductionMonths`, `paymentIncreaseAmount`, and `recoupmentMonths` as
upstream underwriting facts; MPEx does not infer combined-rate benefit without
rate/MIP context or calculate recoupment without itemized fee/payment inputs.
VA inputs `transaction.downPaymentPercent`, `transaction.vaFundingFeeFinanced`,
`borrower.householdSize`, `borrower.va.fundingFeeFirstUse`, and
`loan.baseAmount` make funding-fee, residual-income, and financed-fee treatment
explicit. ARM note-cap and adjustment-interval fields are product/note facts;
MPEx does not derive future payments.

USDA inputs `transaction.usdaRefinanceType`,
`transaction.usdaGuaranteeFeeFinanced`,
`underwriting.usdaRatioWaiverApproved`, and
`existingLoan.paymentHistory.latePayments180Days` make the three Section 502
refinance executions, upfront-fee payment election, debt-ratio waiver approval,
and 180-day payment-history tests explicit. `borrower.householdSize` and
`borrower.amiRatio` are caller-computed moderate-income inputs; MPEx does not
geocode rural eligibility or look up county/household income limits. The
streamlined-assist $50 benefit is consumed through
`transaction.refinanceBenefit.paymentReductionAmount`; MPEx does not calculate
principal-interest-annual-fee payment reduction upstream.

## Evaluation-injected product context and term bucketing

The caller submits loan/scenario attributes only. During per-product evaluation
the pipeline additionally injects the product being evaluated:

```jsonc
{
  "product": {
    "code": "CONV30",
    "loanType": "conventional",
    "amortization": "fixed",
    "termMonths": 360,      // bucket anchor, not an exact-term constraint
    "agency": "fnma"        // products.agency: fnma | fhlmc | gnma-fha | gnma-va | gnma-usda | non-agency
  }
}
```

`products.termMonths` is a **term-bucket anchor** (MPE-346). Shared base
decisions own bucket membership so the edges can vary by agency/group instead
of living in global constants. In the demo catalog:

- conventional/jumbo fixed 360 anchor: 241–360 months (21–30yr)
- conventional/jumbo fixed 180 anchor: 121–180 months (10–15yr)
- FHA/VA 360 anchor: 181–360 months (16–30yr)
- FHA/VA 180 anchor: 121–180 months (10–15yr)

The seeded agency catalog (MPE-364) splits conventional execution into FNMA
and FHLMC products and adds government curves for FHA/VA/USDA. `agency` is
product metadata and eval context; program overlays use it in `appliesTo` so
HomeReady and HomePossible can attach to the same conventional loan but only
to their respective agency curves. The legacy CONV/JUMBO seed rows remain
`non-agency` regression fixtures.

Out-of-bucket scenarios emit the structured reason id `term.bucket` with
`source: "base"`. In-bucket scenarios share the anchor product's base rate
curve; exact-term price differences (for example a 25-year term priced off the
30-year curve) are LLPA matrices keyed on `loan.termMonths`, not separate
hand-authored curves.

The MND rate-index import is unaffected: `mnd_label` still associates the
anchor product with the index label for its base curve (`30 Yr. Fixed`,
`15 Yr. Fixed`, and so on), and derived products still use
`base_product_code + rate_adjustment`. Bucketing does not add index labels or
change import math; term LLPAs apply downstream in the pricing waterfall.

## Eligibility decision contract

Every product's eligibility decision is a JDM graph stored under key
`eligibility.<PRODUCT_CODE>` and must output:

```jsonc
{
  "eligible": true|false,
  "reasons": [
    { "id": "ltv.max", "message": "ltv exceeds 97%", "source": "product" }
  ]
}
```

**Structured reason contract (MPE-341):** each reason is an object with a
stable rule `id` (shared across products so program overlays can suppress
rules by id — e.g. `ltv.max`, `fico.min`, `term.bucket`), a human-readable
`message`, and a `source` of `base | product | program:<code>` (`system` for
pipeline-generated errors). Decision-table output cells emit them as object
literals:

```
{id: 'ltv.max', message: 'ltv exceeds 97%', source: 'product'}
```

The eval pipeline normalizes pass-through: compliant objects keep their shape;
bare strings from half-migrated decisions are coerced to
`{id: "unstructured", message, source: "product"}` so the response contract
always holds.

The demo pattern: a decision table where each **rule is a fail condition**;
the `reasons[]` output column uses per-column collect so all matched fail
reasons gather into an array even under `first` hit policy; a final expression
node computes `eligible = len(reasons ?? []) == 0`.

## Revision keys

The engine resolves decisions as `<key>` (latest published, falling back to
draft when nothing is published), `<key>@draft`, or `<key>@<rfc3339>` (latest
publication at or before that time — historic pricing).
