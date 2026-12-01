# Loan model

The loan model is the single input contract for both eligibility and pricing
evaluation. It is **PII-free** — it carries loan/scenario attributes only, never
names, SSNs, addresses, account numbers, or dates of birth. Evaluation is
idempotent: the response depends only on this payload plus the resolved rule
revision (`asOf`).

Submitted as `loan` in `POST /api/evaluate/*` request bodies. All fields are
optional; unknown extension fields are preserved and visible to rules.

```jsonc
{
  "loan": {
    "purpose": "purchase",            // purchase | rateTermRefi | streamlineRefi | cashOutRefi
    "type": "conventional",           // conventional | fha | va | usda | jumbo
    "amount": 450000,
    "termMonths": 360,
    "amortization": "fixed",          // fixed | arm
    "arm": {                          // only when amortization = arm
      "initialFixedMonths": 84,
      "index": "SOFR",
      "margin": 2.75
    },
    "interestOnly": false,
    "ltv": 80.0,
    "cltv": 80.0,
    "dti": 36.0,
    "units": 1
  },
  "property": {
    "type": "sfr",                    // sfr | condo | townhouse | multiUnit2_4 | manufactured | pud
    "occupancy": "primary",           // primary | secondHome | investment
    "state": "TX",
    "county": "Travis",             // schema placeholder for future county-level loan limits
    "appraisedValue": 562500,
    "purchasePrice": 562500
  },
  "borrower": {
    "creditScore": 740,
    "creditModel": "FICO",          // FICO | VantageScore | F10T | other string
    "amiRatio": 75.0,               // area median income ratio, percent — drives program overlays
    "firstTimeBuyer": false,
    "selfEmployed": false,
    "reservesMonths": 6,
    "escrowWaiver": false
  },
  "scenario": {
    "lockTermDays": 30,
    "programs": ["homeReady"]       // explicit program/feature overlay requests (manual attachment)
  }
}
```

Rules reference paths like `loan.ltv`, `property.occupancy`, `borrower.creditScore`
directly in ZEN expressions — e.g. `loan.ltv > 80`, `borrower.creditScore >= 700`,
`loan.purpose == 'cashOutRefi'`.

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
