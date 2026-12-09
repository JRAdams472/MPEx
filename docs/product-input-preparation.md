# Product-scoped input preparation (Phase 13)

Product search applies a narrow, deterministic input-preparation step after the
candidate's product/program context is assembled and before the ZEN rules engine
runs. This step is not an underwriting engine. Its derivation component performs
only transparent arithmetic or compatibility normalization, records every
inserted value in `derivedFacts`, and never overwrites a caller-supplied fact.
Explicit product/program fact overrides are caller instructions, not derivation,
and are separately reported in `factOverrides`.

The service is implemented by `src/pricing/derived.rs`. It is pure and
idempotent: no clock, randomness, network, or database access. The rules engine
still receives the prepared facts as data and remains artifact-driven.

## Precedence

For each candidate row:

1. `commonFacts` is copied.
2. Catalog product dimensions are injected.
3. `factOverrides.byProduct.<productCode>` is merged for that product.
4. v2/v1 program identity is resolved, then every matching
   `factOverrides.byProgram.<programCode>` is merged.
5. Generic derivations fill only missing facts.
6. ZEN eligibility evaluates the final immutable context.

A later step can replace values written by an earlier step, but derivation never
replaces any caller or override value. Every applied override appears in the
row's `factOverrides` metadata with its scope, key, and source path. Product and
program overrides cannot change search dimensions (`loan.type`,
`loan.amortization`, `loan.termMonths`, `loan.arm.initialFixedMonths`, or
`underwriting.path`) because those dimensions select the candidate rather than
describe hypothetical economics.

## Derived facts

| Output | Rule | Boundary |
| --- | --- | --- |
| `transaction.financedFees.total` | Sum of explicit `upfrontMip`, `vaFundingFee`, and `usdaGuaranteeFee` component inputs when total is absent. | MPEx does not calculate those components from agency fee tables in Rust. |
| `loan.amount` | `loan.baseAmount + transaction.financedFees.total` when amount is absent. | If the caller supplies `amount`, that accounting boundary is authoritative and is not reinterpreted. |
| `loan.principalInterestPayment` | Amortizing payment from amount, rate, and the candidate product's exact term. | Only non-interest-only rows. Fixed products may fall back to `noteRate`; ARM rows require explicit `qualifyingRate`. |
| `loan.proposedHousingPayment` | Principal/interest plus explicit `additionalMonthlyHousingCost`. | Taxes, insurance, HOA, and recurring MI are not silently treated as zero. |
| `loan.housingExpenseRatio` | Proposed housing payment / monthly income × 100. | Income inclusion/exclusion remains upstream underwriting input. |
| `loan.totalDti` | Copies legacy `loan.dti` when present; otherwise `(proposed housing + monthly debt) / monthly income × 100`. | The alias copy is compatibility normalization, not a new underwriting result. |
| `transaction.refinanceBenefit.paymentReductionAmount` | Existing current payment − existing proposed payment. | The caller must use consistent payment definitions; MPEx does not infer escrow/MI composition. |
| `transaction.refinanceBenefit.paymentReductionPercent` | Payment reduction amount / existing current payment × 100. | Net-tangible-benefit and recoupment determinations remain explicit inputs or rules outcomes. |

Every inserted value is also mirrored under `executionContext.derived` and
reported in `derivedFacts` as:

```jsonc
{
  "path": "loan.totalDti",
  "value": 47.634,
  "source": "derived.totalDti",
  "formula": "(loan.proposedHousingPayment + borrower.monthlyDebt) / borrower.monthlyIncome * 100"
}
```

This provenance makes product-dependent economics visible. A 30-year and
15-year fixed candidate can therefore carry different payments and ratios even
though they share the same `commonFacts`.

## Deliberately upstream or rules-owned inputs

These inputs are contract fields, but MPEx does not hide agency/investor policy
in Rust:

- ARM qualifying-rate policy. Supply `loan.qualifyingRate`; fixed-rate fallback
  to `noteRate` is the only generic shortcut.
- Residual income. Supply `loan.residualIncome` after applying household size,
  taxes, debts, shelter expense, and agency inclusion rules.
- Area-median/household-limit ratios. Supply `borrower.amiRatio` or the
  program-specific upstream ratio after resolving geography and household rules.
- Net-tangible-benefit determinations and VA recoupment judgments. Supply the
  component facts; rules content applies agency thresholds.
- County/high-cost loan limits, rural eligibility, project approval, and income
  limits. Resolve these outside the engine and pass them as facts or
  `referenceData`.
- AUS outcomes. Supply the normalized path-specific result; never let the
  search layer fabricate a real approval.

## `referenceData` integration contract

`referenceData` is a caller-supplied snapshot descriptor and result bundle. It
is passed through evaluation context with provenance but is not fetched by the
engine:

```jsonc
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
```

Rule-facing convenience facts such as `property.ruralEligible` remain explicit
inputs. The reference-data bundle documents resolver provenance and versioned
values. Missing reference data is a required input or ineligibility outcome in
rules content, not a hidden lookup failure.

## Normalized underwriting outcomes

The preferred path-specific shape is explicit about provenance:

```jsonc
"underwriting": {
  "byPath": {
    "du": {
      "result": {
        "system": "du",
        "recommendation": "approveEligible",
        "source": "supplied"
      }
    }
  }
}
```

Do not mix the structured envelope with legacy flat `ausRecommendation` in the
same path overlay; the ambiguous combination is rejected.

`source: "supplied"` means the caller is presenting actual AUS evidence. It is
flattened to rule-facing `underwriting.ausRecommendation` and is **not** listed
as an assumption. `source: "assumed"` or omission marks an explicit shopping
hypothesis and is listed in `assumptions`. The legacy flat form
`{"ausRecommendation": "approveEligible"}` remains accepted, but is always
reported as assumed so old integrations cannot masquerade as supplied AUS
output.

## Use in eligibility-then-pricing orchestration

Inline product-search pricing consumes the same finalized context described
here. Derived payments, ratios, financed amounts, reference-data provenance,
and scoped fact overrides are therefore inputs to both the eligibility verdict
and the pricing matrices for that exact variant. Pricing does not derive a
second, possibly divergent set of facts and does not require the caller to
reshape the loan per product.
