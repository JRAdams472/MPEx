# Product-search API contract (v1)

`POST /api/evaluate/product-search` evaluates one common transaction across the
active catalog without requiring the caller to preselect agency, loan type,
amortization, exact term, ARM fixed period, or underwriting execution path.
It is a search/eligibility contract only; selected-product pricing remains on
`/api/evaluate/pricing` until the pricing phases of the multi-agency plan.

The endpoint is snapshot-scoped and idempotent in the same way as legacy
evaluation: candidate outcomes depend only on the request body and the resolved
artifact revision. Database access happens before evaluation; rule evaluation
runs on pure worker threads.

## Request

```jsonc
{
  "version": 1,
  "mode": "conditional",          // strict (default) | conditional
  "commonFacts": {
    "loan": {
      "purpose": "rateTermRefi",
      "amount": 450000,
      "ltv": 80,
      "totalDti": 36,
      "units": 1
    },
    "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
    "borrower": {"creditScore": 740, "amiRatio": 105},
    "existingLoan": {"agency": "fnma", "type": "conventional", "monthsSeasoned": 24}
  },
  "constraints": {
    "agencies": ["fnma", "fhlmc", "gnma-fha"],
    "loanTypes": ["conventional", "fha"],
    "amortizations": ["fixed", "arm"],
    "termMonths": [360],             // exact candidate terms
    "minTermMonths": 180,
    "maxTermMonths": 360,
    "armInitialFixedMonths": [60, 84],
    "executionPaths": ["du", "lpa"],
    "products": ["FNMA30", "FHLMC30"]
  },
  "underwriting": {
    "byPath": {
      "du": {"ausRecommendation": "approveEligible"},
      "lpa": {"ausRecommendation": "accept"}
    }
  },
  "asOf": "draft",                 // omitted = latest published/draft-fill; RFC3339 = historic
  "env": "dev",                    // omitted = dev
  "trace": false,
  "includeIneligible": true
}
```

### Facts, constraints, dimensions, and assumptions

- `commonFacts` uses the canonical PII-free loan-scenario shape. It should carry
  borrower, property, amount, purpose, occupancy, transaction, existing-loan,
  and ratio facts that are common across candidates.
- `constraints` are caller-side search filters. Empty/omitted arrays impose no
  filter. `termMonths` means the exact product term, distinct from the legacy
  term-bucket anchor.
- Product dimensions come from catalog metadata: loan type, agency/investor,
  amortization, exact term, term-bucket anchor, ARM initial fixed period, and
  supported execution paths. They are injected separately into each candidate's
  evaluation context.
- `underwriting.byPath` supplies normalized path-specific outcomes or explicit
  assumptions. The object for the candidate path is merged into
  `underwriting`, after which the catalog execution path supplies
  `underwriting.path`. `path` may not appear inside a `byPath` object.

For compatibility, scalar product selectors inside `commonFacts` are lifted out
rather than treated as catalog-wide facts:

- `loan.type` → loan-type constraint
- `loan.amortization` → amortization constraint
- `loan.termMonths` → exact-term constraint
- `loan.arm.initialFixedMonths` → ARM fixed-period constraint
- `underwriting.path` → execution-path constraint

The normalized constraints are echoed in `appliedConstraints.selectedLoan`.
New integrations should prefer explicit `constraints` and leave those scalar
fields out of `commonFacts`.

## Response

```jsonc
{
  "version": 1,
  "revision": "draft",
  "mode": "conditional",
  "appliedConstraints": {"selectedLoan": {"loanType": "conventional"}},
  "summary": {
    "productsScanned": 28,
    "productsExcluded": 20,
    "candidatesEvaluated": 8,
    "eligible": 3,
    "conditional": 2,
    "ineligible": 3,
    "returned": 8
  },
  "results": [
    {
      "key": "FNMA30:du",
      "product": {"code": "FNMA30", "name": "Fannie Mae 30-Year Fixed"},
      "dimensions": {
        "agency": "fnma",
        "loanType": "conventional",
        "amortization": "fixed",
        "termMonths": 360,
        "termBucketMonths": 360,
        "executionPath": "du"
      },
      "status": "conditional",
      "reasons": [],
      "requiredInputs": [
        {"path": "loan.ltv", "reasonId": "input.required.loan.ltv", "message": "…", "source": "base"}
      ],
      "assumptions": [
        {"path": "underwriting.ausRecommendation", "value": "approveEligible", "source": "underwriting.byPath.du"}
      ],
      "programs": [],
      "executionContext": {
        "loan": {"type": "conventional", "amortization": "fixed", "termMonths": 360},
        "underwriting": {"path": "du", "ausRecommendation": "approveEligible"},
        "product": {"code": "FNMA30", "termMonths": 360, "exactTermMonths": 360}
      }
    }
  ],
  "groups": {
    "byProduct": {"FNMA30": ["FNMA30:du"]},
    "byAgency": {"fnma": ["FNMA30:du"]},
    "byLoanType": {"conventional": ["FNMA30:du"]},
    "byAmortization": {"fixed": ["FNMA30:du"]},
    "byTerm": {"360": ["FNMA30:du"]},
    "byExecutionPath": {"du": ["FNMA30:du"]}
  }
}
```

`executionContext` is a compact candidate-context projection: product-derived
loan dimensions use the canonical nested loan shape (`arm.initialFixedMonths`
for ARMs), `underwriting` is the actual merged per-path underwriting object,
and `product` carries catalog metadata. Redundant common facts are not echoed
per row.

Candidate keys are deterministic. A candidate with catalog execution metadata
is `<productCode>:<executionPath>`; a product with no execution metadata keeps
`<productCode>`. Results are ordered by product code and catalog execution-path
order.

### Status semantics

- `eligible`: no unresolved required inputs or hard failure reasons.
- `conditional`: conditional mode only; unresolved required inputs remain, but
  no hard failure reason was produced.
- `ineligible`: at least one hard failure reason remains, or strict mode has
  any unresolved required input.

`reasons` contains hard failures. `requiredInputs` contains missing/unknown
facts with the reason provenance that identified them. Rule content can make
this explicit by adding `missingInput` (or `inputPath`) to a structured reason;
current agency content is also recognized through stable `input.required.*`
ids and conservative canonical-input mappings. This is deliberately basic
plumbing in phase 1, not a complete unknown-fact dependency solver.

`includeIneligible: false` suppresses hard-ineligible rows. Eligible and
conditional rows remain because both are viable shopping outcomes.

## Catalog metadata

Migration `0022_product_search_dimensions` adds product metadata used by the
search context builder:

- `exact_term_months` — exact candidate term; `term_months` remains the legacy
  term-bucket anchor exposed to existing rules as `product.termMonths`.
- `arm_initial_fixed_months` — ARM initial fixed period injected into
  `loan.arm.initialFixedMonths` for ARM candidates.
- `execution_paths` — JSON array of supported normalized lanes such as `du`,
  `lpa`, `manual`, or `streamline`.

The seeded catalog marks FNMA as DU/manual, FHLMC as LPA/manual, government
products as manual/streamline, and non-agency rows as manual. This is catalog
metadata, not Rust agency branching.
