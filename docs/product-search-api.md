# Product-search API contract (v1/v2)

`POST /api/evaluate/product-search` evaluates one common transaction across the
active catalog without requiring the caller to preselect agency, loan type,
amortization, exact term, ARM fixed period, or underwriting execution path.
It can stop at search/eligibility, or it can perform the final
eligibility-then-pricing orchestration inline: when the optional `pricing`
object is present, every eligible row (and conditional rows unless disabled)
is priced with the exact product/program/path context that eligibility
evaluated. The legacy `/api/evaluate/pricing` endpoint remains available for
selected-product pricing after an LOS has made its own product choice.

The endpoint is snapshot-scoped and idempotent in the same way as legacy
evaluation: candidate outcomes depend only on the request body and the resolved
artifact revision. Database access happens before evaluation; rule evaluation
runs on pure worker threads.

## Contract versions

- **Version 1** is the Phase 1 compatibility contract. It returns one outcome
  per product/execution path. Shopper program overlays attach through the legacy
  manual/auto mechanism and mutate that outcome in place.
- **Version 2** is the variant-first contract. Optional variant-producing
  programs become explicit program-set rows, mandatory features layer onto
  every affected row, and conflicting optional programs never combine.
- In both versions, investor execution overlays are separate. They resolve
  automatically from product investor metadata after shopper-program composition;
  they never become manual requests or variant identities.

New shopping integrations should use version 2. Version 1 remains available so
Phase 1 consumers do not experience a semantic break.

## Request

```jsonc
{
  "version": 2,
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
    "products": ["FNMA30", "FHLMC30"],
    "catalogLane": "live"
  },
  "underwriting": {
    "byPath": {
      "du": {
        "result": {"system": "du", "recommendation": "approveEligible", "source": "supplied"}
      },
      "lpa": {"ausRecommendation": "accept"} // legacy explicit assumption form
    }
  },
  "factOverrides": {
    "byProduct": {"FNMA15": {"loan": {"additionalMonthlyHousingCost": 450}}},
    "byProgram": {"homeReady": {"borrower": {"amiRatio": 75}}}
  },
  "pricing": {
    "rate": 6.5,                   // optional pin; omit for every offered rate
    "lockTermDays": 30,            // optional; scenario/sheet fallback applies
    "includeConditional": true
  },
  "asOf": "draft",                 // omitted = latest published/draft-fill; RFC3339 = historic
  "env": "dev",                    // omitted = dev
  "trace": false,
  "includeIneligible": true,
  "responseProfile": "audit",       // audit (default) | shopping
  "executionReduction": "none"      // none (default) | bestExecution, shopping only
}
```

### Facts, constraints, dimensions, and assumptions

- `commonFacts` uses the canonical PII-free loan-scenario shape. It should carry
  borrower, property, amount, purpose, occupancy, transaction, existing-loan,
  and ratio facts that are common across candidates.
- `constraints` are caller-side search filters. Empty/omitted arrays impose no
  filter. `termMonths` means the exact product term, distinct from the legacy
  term-bucket anchor. `catalogLane` defaults to `live`; `test` is an additive
  opt-in that also scans regression fixtures. Explicitly naming a product in
  `constraints.products` remains a deliberate selection even when that product
  is in the test lane.
- Product dimensions come from catalog metadata: loan type, agency/investor,
  amortization, product family, exact term, term-bucket anchor, ARM initial
  fixed period, ARM index/margin/cap-family fields, interest-only behavior,
  and supported execution paths. They are injected separately into each
  candidate's evaluation context.
- `underwriting.byPath` supplies normalized path-specific outcomes or explicit
  assumptions. The preferred result envelope is
  `{result: {system?, recommendation, source}}`; `source: "supplied"` is real
  caller evidence and is not reported as an assumption, while omitted/`assumed`
  and legacy flat `ausRecommendation` values are explicitly reported as assumed.
  The object for the candidate path is merged into `underwriting`, after which
  the catalog execution path supplies `underwriting.path`. `path` may not
  appear inside a `byPath` object.
- `factOverrides.byProduct` and `factOverrides.byProgram` merge scenario facts
  only into the matching product/shopper-program candidate. They cannot alter
  catalog search dimensions (loan type, amortization, exact term, ARM fixed
  period, or execution path). `byProgram` keys refer to shopper program/feature
  composition, not automatic investor execution overlays; use common facts or a
  product-scoped override when comparing investor execution inputs. Applied
  overrides are echoed in row-level `factOverrides`.
- Product-scoped input preparation then fills missing generic economic facts
  without overwriting caller or override values. Derived values are visible in
  `executionContext.derived` and row-level `derivedFacts` with source/formula
  provenance. See `docs/product-input-preparation.md` for formulas and explicit
  upstream/reference-data boundaries.
- `pricing` is optional orchestration, not a reshaped second request. Pinning
  `rate` is recommended for wide-open shopping because omitting it evaluates
  every offered rate for every priceable variant and materially increases
  response size. Conditional rows are priced by default so a shopper can compare
  economics while collecting missing evidence; set `includeConditional: false`
  to price only fully eligible rows.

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

## Response profiles, best execution, and exact-row drill-down

`responseProfile` is additive and response-only; it never changes eligibility,
variant expansion, overlay composition, or pricing inputs.

- **`audit`** is the default and preserves the complete row evidence contract:
  full reasons, assumption/derived-fact values, fact overrides, shopper and
  investor overlay attachments, pricing waterfall detail, optional traces, and
  server-computed `groups`.
- **`shopping`** is the high-volume integration profile. Rows retain exact row
  identity, dimensions, product/variant identity, normalized status, hard-reason
  summaries, required-input summaries, execution-context identity, pricing
  economics and typed cost components, compact evidence provenance, and a
  drill-down selector. Bulky assumption/derived-fact value arrays, raw matched
  pricing cells, matrix transformation/performance detail, list-level traces,
  and server-computed `groups` are omitted. Small overlay identity entries
  (`code`, `name`, `source`, `layer`) remain available, while compact evidence
  summarizes `base`, `product`, `program:<code>`, and `investor:<code>`
  composition provenance without overlay-generated values or traces.
- Shopping defaults `includeIneligible` to `false` because ineligible detail is
  not useful list traffic; an explicit `includeIneligible` value wins in either
  profile. Audit preserves the legacy default of returning ineligible rows.
- `trace: true` is valid only in audit. For shopping traffic, use exact-row
  drill-down when diagnostic evidence is needed rather than multiplying the
  list response and disabling row-outcome sharing.

`executionReduction: "bestExecution"` is an explicit shopping-only reduction.
It requires inline `pricing` with a pinned `pricing.rate`; audit combinations,
unpinned ladders, and shopping requests without inline pricing are rejected
with HTTP 400. Reduction is applied after pricing and after status filtering,
so it is response shaping rather than an eligibility mutation. The comparable
group deliberately treats product code, agency/investor, and execution path as
alternatives, while preserving consumer/product shape: loan type, amortization,
exact term, ARM fixed period/index/margin/cap family, interest-only behavior,
product family, canonical shopper-program set, and scoped fact-override
identity. Within each group the deterministic winner is ordered by:

1. eligibility status (`eligible`, then `conditional`, then `ineligible`);
2. priceable execution before unpriced or missing pricing;
3. higher price at the pinned rate;
4. fewer unresolved required inputs;
5. the unique row key in lexicographic order.

Non-price cost components are not commingled into one scalar because payer,
timing, recurrence, and units are not commensurable; they remain visible on
the returned winner. `summary.rowsBeforeExecutionReduction` and
`summary.executionReductionDrops` expose how response rows changed while the
eligible/conditional/ineligible counts continue to describe evaluated facts.

### Exact-row audit drill-down

`POST /api/evaluate/product-search/row` recomputes one exact row in audit shape
for a shopping integration:

```jsonc
{
  "key": "FNMA30:du@homeReady",
  "search": { /* the original product-search request object */ },
  "trace": true
}
```

The server parses the product and execution path from `key` only as catalog
selection narrowing. It forces `responseProfile: "audit"`,
`executionReduction: "none"`, and `includeIneligible: true`, while preserving
the caller's original facts, constraints semantics, fact overrides,
underwriting inputs, pricing inputs, revision (`asOf`), and environment. The
response is:

```jsonc
{
  "key": "FNMA30:du@homeReady",
  "responseProfile": "audit",
  "revision": "draft",
  "mode": "conditional",
  "trace": true,
  "row": { /* full audit row */ },
  "searchSummary": { /* summary of the narrowed re-evaluation */ },
  "selection": {"product": "FNMA30", "executionPath": "du"}
}
```

Because artifact rows are immutable within a revision, the returned row is the
same exact evaluated row the list response represented for the same request and
revision. If the supplied request would not produce that key, the endpoint
returns HTTP 404 rather than fabricating evidence. Diagnostic matrix
`performance` duration strings remain measurements, not stable identity data.

## Choosing an integration shape

Use the least expensive shape that answers the consumer's question; every shape
evaluates the same immutable rules against the same revision.

| Consumer need | Recommended shape |
|---|---|
| Loan-officer pricing list, one note-rate column | `responseProfile: "shopping"` with pinned `pricing.rate` and `mode: "conditional"` |
| One winning investor/execution per comparable shopping group | shopping **plus** `executionReduction: "bestExecution"` (requires pinned rate) |
| Full evidence for one row a user clicked | keep the list call shopping; call `/api/evaluate/product-search/row` for that row only |
| Diagnostic decision trace for one row | drill-down with `trace: true` — never `trace` on the list path |
| Underwriting audit, regression analysis, inventory navigation | `responseProfile: "audit"` (default), optionally `includeIneligible: true` and `groups` |
| Comparing every offered rate for one product | deliberately omit `pricing.rate` on a **constrained** single-product request; never unpinned wide open |
| Final deterministic credit decision | `mode: "strict"`; shopping or audit profile depending on evidence needs |

Rules of thumb:

1. **Pin a rate** for any traffic that compares one pricing column. Unpinned
   requests evaluate the whole rate ladder per priceable variant and multiply
   both compute and bytes.
2. **Constrain when the consumer knows the catalog slice.** `constraints` on
   products, loan types, or execution paths reduce both evaluation work and
   response size before any profile compaction.
3. **Keep list traffic trace-free.** Traces multiply response size and disable
   row-outcome sharing for the request; drill down per row instead.
4. **Do not paginate client-side what the contract already bounds.** With
   shopping + eligible-only defaults + best execution, the canonical wide-open
   response is tens of KB; audit/include-ineligible remains available when the
   full evaluated surface is genuinely required.
5. Release-build latency expectations and scaling evidence live in
   [`product-search-performance.md`](product-search-performance.md); capacity
   planning should use the release artifact, not debug numbers.

## Version-2 variant expansion

Program artifacts carry two pieces of platform metadata:

```jsonc
{
  "variant": {
    "attachment": "optional",        // optional | mandatory
    "behavior": "producesVariants"   // alwaysApplied | producesVariants
  },
  "compatibility": {
    "conflictsWith": ["otherProgram"]
  }
}
```

Semantics:

- `optional` + `producesVariants`: the search enumerates the baseline and
  compatible program subsets. Enumeration is deliberately independent of the
  program's legacy `autoWhen`; the variant row itself is the shopping
  hypothesis, and that program's eligibility rules decide whether it is viable.
  This is what allows a failed HomeReady row to coexist with an eligible
  standard FNMA baseline.
- `optional` + `alwaysApplied`: legacy behavior. Manual/auto attachment mutates
  every variant in place but does not create a new branch. This remains the
  default for existing tenant program/feature overlays. `kind: "investor"`
  artifacts are excluded from variant expansion entirely because they are
  execution overlays, not shopping choices.
- `mandatory` + `alwaysApplied`: the program must use auto attachment. When
  its `autoWhen` is true in the candidate context, it layers onto every variant
  for that product/path. High-balance and super-conforming use this behavior.
- `compatibility.conflictsWith` is symmetric at evaluation time even when only
  one program declares the pair. Conflicting optional programs may each produce
  single-program rows but never a combined row.

Expansion is bounded and explainable. Version 2 considers at most two optional
programs per variant and at most eight rows per product/execution path,
including the baseline. Ordering is deterministic: baseline first, then
single-program variants in key order, then compatible pairs in lexicographic
key order. `variantExpansion` reports the limits and any truncated
product/path keys.

## Response

```jsonc
{
  "version": 2,
  "revision": "draft",
  "mode": "conditional",
  "responseProfile": "audit",
  "executionReduction": "none",
  "appliedConstraints": {"selectedLoan": {"loanType": "conventional"}},
  "summary": {
    "productsScanned": 28,
    "productsExcluded": 20,
    "candidatesEvaluated": 16,
    "mainEvalInvocations": 8,
    "sharingHits": 8,
    "sharingMisses": 8,
    "unsharedRows": 0,
    "catalogPrevalidatedRows": 2,
    "engineCandidates": 14,
    "decisionEvalInvocations": 15,
    "fastFailProductSkips": 1,
    "evalWorkers": 8,
    "evalRuntimes": 8,
    "eligible": 5,
    "conditional": 2,
    "ineligible": 9,
    "rowsBeforeExecutionReduction": 16,
    "executionReductionDrops": 0,
    "returned": 16
  },
  "results": [
    {
      "key": "FNMA30:du@fnmaHighBalance+homeReady",
      "product": {"code": "FNMA30", "name": "Fannie Mae 30-Year Fixed"},
      "dimensions": {
        "agency": "fnma",
        "loanType": "conventional",
        "amortization": "fixed",
        "termMonths": 360,
        "termBucketMonths": 360,
        "executionPath": "du",
        "productFamily": "conforming",
        "investor": "fannie-mae",
        "interestOnly": "none"
      },
      "status": "conditional",
      "reasons": [],
      "requiredInputs": [],
      "assumptions": [
        {"path": "underwriting.ausRecommendation", "value": "approveEligible", "source": "underwriting.byPath.du"}
      ],
      "programs": [
        {"code": "fnmaHighBalance", "name": "Fannie Mae High Balance", "source": "mandatory", "layer": "program"},
        {"code": "homeReady", "name": "Fannie Mae HomeReady", "source": "variant", "layer": "program"}
      ],
      "variant": {
        "programSet": ["fnmaHighBalance", "homeReady"],
        "optionalPrograms": ["homeReady"],
        "mandatoryPrograms": ["fnmaHighBalance"],
        "alwaysAppliedPrograms": [],
        "optionalProgramCount": 6,
        "expansionTruncated": true
      },
      "executionContext": {
        "loan": {"type": "conventional", "amortization": "fixed", "termMonths": 360},
        "underwriting": {"path": "du", "ausRecommendation": "approveEligible"},
        "product": {"code": "FNMA30", "termMonths": 360, "exactTermMonths": 360},
        "variant": {
          "key": "FNMA30:du@fnmaHighBalance+homeReady",
          "programSet": ["fnmaHighBalance", "homeReady"],
          "optionalPrograms": ["homeReady"],
          "mandatoryPrograms": ["fnmaHighBalance"],
          "alwaysAppliedPrograms": []
        }
      },
      "pricing": {
        "status": "priced",
        "variantKey": "FNMA30:du@fnmaHighBalance+homeReady",
        "product": {"code": "FNMA30", "name": "Fannie Mae 30-Year Fixed"},
        "rateSheet": "FNMA30",
        "programs": [
          {"code": "fnmaHighBalance", "name": "Fannie Mae High Balance", "source": "mandatory", "layer": "program"},
          {"code": "homeReady", "name": "Fannie Mae HomeReady", "source": "variant", "layer": "program"}
        ],
        "lines": [{
          "rate": 6.5,
          "lockTermDays": 30,
          "basePrice": 99.0,
          "adjustmentTotal": -0.25,
          "price": 98.75,
          "adjustments": [],
          "costComponents": []
        }]
      }
    }
  ],
  "variantExpansion": {
    "maxOptionalProgramsPerVariant": 2,
    "maxVariantsPerProductPath": 8,
    "truncatedProductPaths": ["FNMA30:du"]
  },
  "pricingSummary": {"candidates": 7, "priced": 7, "unpriced": 0, "elapsedMs": 5.2},
  "groups": {
    "byProduct": {"FNMA30": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byAgency": {"fnma": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byInvestor": {"fannie-mae": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byLoanType": {"conventional": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byProductFamily": {"conforming": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byAmortization": {"fixed": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byTerm": {"360": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byProgram": {
      "fnmaHighBalance": ["FNMA30:du@fnmaHighBalance+homeReady"],
      "homeReady": ["FNMA30:du@fnmaHighBalance+homeReady"]
    },
    "byExecutionPath": {"du": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byStrictness": {"conditional": ["FNMA30:du@fnmaHighBalance+homeReady"]},
    "byStatus": {"conditional": ["FNMA30:du@fnmaHighBalance+homeReady"]}
  }
}
```

`executionContext` is a compact candidate-context projection: product-derived
loan dimensions use the canonical nested loan shape (`arm.initialFixedMonths`
for ARMs), `underwriting` is the actual merged per-path underwriting object
including `ausResultSource`, `product` carries catalog metadata, `derived`
contains derived economic facts when present, `referenceData` carries caller
resolver provenance, and v2 rows also carry the exact variant identity
evaluated. Row-level `assumptions`, `derivedFacts`, and `factOverrides` separate
shopping hypotheses, computed inputs, and explicit scoped overrides.

Row-level `programs` contains only shopper program/feature overlays. Investor
execution overlays are reported separately in `investorOverlays`; both entry
shapes carry `layer`, and overlay-generated reasons use `program:<code>` or
`investor:<code>` provenance. Investor overlays resolve automatically from
`product.investor` plus their `appliesTo`/`autoWhen` gates after input
preparation, compose after shopper programs, and never appear in
`variant.programSet` or the outcome key. Within a layer, suppressions union
before relax/additional rules in sorted key order. Investor overlays may waive
base/product/program reasons for a governed variance; same-layer overlays cannot
suppress reasons emitted by another overlay in that same layer.

### Catalog prevalidation and safe early exit

`catalogPrevalidatedRows` counts expanded rows that were conclusively rejected
by machine-readable catalog metadata before any base/product decision invocation.
`engineCandidates` counts the rows that still entered the normal decision spine.
Therefore:

```text
candidatesEvaluated = catalogPrevalidatedRows + engineCandidates
```

Prevalidation is deliberately conservative. Version-1 rules are simple owned
comparisons over canonical context paths:

- `in` fails when a present fact is outside the closed `values` set.
- `notIn` fails only when a present fact equals an explicitly impossible value.
- `min`/`max` fail when a present numeric fact crosses the bound.
- Numeric membership is representation-insensitive: integer and floating-point
  JSON spellings of the same number (for example `1` and `1.0`) are the same
  fact, without collapsing distinct large integers through float rounding.
- Missing, null, or type-incompatible facts never fail; they continue to the
  normal strict/conditional missing-input path.
- Optional `when` guards may only narrow applicability. Guard errors or
  non-boolean results are treated as not applicable.
- `mirrorsReasonId` identifies the normal decision reason mirrored by the
  cheap rule. If an exact attached shopper/investor overlay suppresses or
  relaxes that reason, prevalidation stands down for that row because the
  overlay may intentionally rescue the normal outcome.

A detailed catalog rejection is a normal structured hard reason whose source is
`catalogPrevalidation`. The nested `catalogPrevalidation` object carries owner,
path, operator, actual value, bound/values, optional guard/mirrored reason, and
the artifact/catalog provenance object. Owners use `product:<code>`,
`program:<code>`, or `investor:<code>` so the row explains which catalog layer
rejected it. Invalid prevalidation metadata is a catalog configuration error,
not silently ignored content.

`decisionEvalInvocations` counts individual base/product artifact evaluations
inside composed main-rule invocations. In strict mode with
`includeIneligible: false`, detailed ineligibility evidence is unused, so a row
whose base outcome already contains a hard failure may skip its product artifact
and increment `fastFailProductSkips`. That optimization is disabled for a whole
shared pre-overlay group whenever any row in the group has an overlay with
suppression or relaxation capability. It is never used in conditional mode or
when ineligible detail is requested. When trace is enabled, outcome sharing
remains disabled as before; fast-fail is still permitted only because filtered
ineligible rows are not returned at all.

### Dependency-aware main-rule sharing

`candidatesEvaluated` remains the number of expanded product/path/variant rows
represented by the response, including catalog-prevalidated rows.
`mainEvalInvocations` is the number of composed base+product eligibility
evaluations actually executed after conservative pre-overlay sharing.
`sharingMisses` are first evaluations of distinct shareable inputs,
`sharingHits` are additional rows served by those outcomes, and `unsharedRows`
are rows evaluated without reuse. Therefore:

```text
engineCandidates = sharingHits + sharingMisses + unsharedRows
mainEvalInvocations = sharingMisses + unsharedRows
```

Sharing is structural, not key-name-based. The input identity includes the
snapshot fingerprint, content hashes of the exact post-override base/product
artifacts, and a canonical hash of the evaluation context. Static dependency
analysis may omit the v2 `variant` object and catalog-identity product fields
only when every composed artifact is proven not to read them. Program and
investor overlays are not shared or approximated: they still attach and apply
afterward against each row's exact context. Product-specific fact overrides
and derived facts remain in the context hash.

`trace: true` disables reuse because a trace is row-specific evidence; every
traced row is executed and counted in `unsharedRows`. Unknown/dynamic graph
shapes or terminal pass-through output shapes that could leak candidate
identity also fall back to normal per-row evaluation rather than risking an
incorrect shared verdict.

Inline `pricing` reuses the exact merged context and exact v2 attachment set;
it does not re-infer overlays from `scenario.programs`. A priced row therefore
preserves variant-program economics, mandatory feature layering, investor-overlay
execution economics, derived facts, reference-data inputs, matrix activation
dimensions, suppression provenance, and normalized `costComponents`. Overlay-scoped
matrix lines retain the legacy `program` provenance string and expose structured
`activatedBy` layer/code evidence. If the row cannot be priced (for example the
pinned rate is not offered), the row carries `pricing.status: "unpriced"` with
a reason instead of failing the whole search. `pricingSummary` counts the
priceable candidates and measures the inline pricing fan-out. Audit-result `groups`
are server-computed row-key indexes for product, agency, investor, loan type,
product family, amortization, exact term, program, execution path, strictness,
and eligibility state; shopping responses omit them. Clients may additionally
filter rows locally on the same dimensions without another evaluation.

### Key stability

Keys are deterministic and suitable for diagnostics, row selection, and correlating
a later explicitly selected pricing call when an integration chooses not to use
inline pricing:

- without an execution path: `<productCode>`
- with an execution path: `<productCode>:<executionPath>`
- in v2, a non-empty canonical program set appends `@` plus sorted program keys
  joined by `+`

Examples: `FNMA30:du`, `FNMA30:du@homeReady`,
`FNMA30:du@fnmaHighBalance+homeReady`. The empty-program baseline does not
carry `@`; mandatory shopper programs are part of the canonical program set when
they apply. Investor execution overlays are not program-set members and never
affect the key. Results are ordered by product code, catalog execution-path
order, and variant-expansion order.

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
plumbing, not a complete unknown-fact dependency solver.

`includeIneligible: false` suppresses hard-ineligible rows. Eligible and
conditional rows remain because both are viable shopping outcomes. Catalog-
prevalidated rows are omitted before response materialization as well, while
`summary.ineligible` and `summary.catalogPrevalidatedRows` still describe the
evaluated candidate population. In strict mode this response shape also enables
the conservative fast-fail accounting described above; it does not change the
set of rows that would be eligible under the unoptimized path.

## Governed catalog writes (product create/edit)

Products are mutable catalog state, not immutable artifacts — they do not
participate in the draft/publish/promote lane. `POST /api/admin/products`
creates a catalog row and `PUT /api/admin/products/{code}` replaces its
catalog fields; both are admin-only and hash-chain audited as
`product.create`, `product.update`, or `product.deactivate` when active flips
to false. There is no delete endpoint: deactivation hides a product from
search (`WHERE active` in the scan) while preserving the row and its audit
evidence.

Write validation is all-or-nothing — invalid writes persist nothing and fail
with `400 {"error": "validation failed", "fields": {<camelCase field>:
<message>}}`. Validated surface:

- identity/shape enums: `loanType`, `amortization`, `interestOnly`, `agency`,
  `catalogLane` must be canonical; term fields bounded to 1-600 months;
  `armInitialFixedMonths` required for ARMs
- execution binding: `investor` must exist in the investor catalog,
  `eligibilityBase` must resolve to an existing decision artifact key,
  `rateSheetKey` must resolve to an existing rate sheet, execution paths are
  unique lowercase slugs
- `prevalidation` is parsed through the schema-v1 validator before
  persistence — a malformed spec can never enter the catalog

Rate source (`mndLabel`/`baseProductCode`/`rateAdjustment`) and lender margin
stay on their dedicated endpoints (`rate-config`, `margin`); the catalog
write surface does not carry them. `code` is immutable after creation.

Cache behavior: artifact snapshots cache decisions/matrices/sheets but never
product rows — the search scan re-reads the catalog on every request, so
catalog edits apply to the very next evaluation with no reseed, restart, or
explicit invalidation.

## Catalog metadata

Migration `0022_product_search_dimensions` adds exact terms, ARM initial fixed
periods, and execution paths. Migration `0023_product_variant_dimensions` adds
the remaining product-dimension carriers:

- `product_family` — coarse catalog family such as conforming, FHA, VA, USDA,
  jumbo, or non-agency.
- `investor` — investor/execution-owner metadata where configured.
- `arm_index`, `arm_margin`, `arm_cap_family` — nullable ARM structure fields;
  the seed catalog currently populates the SOFR index but leaves margin/cap
  details null until source-driven agency catalog phases provide authoritative
  values.
- `interest_only` — `none`, `optional`, or `required`.

Migration `0026_catalog_prevalidation` adds nullable product `prevalidation`
JSONB metadata. Versioned program artifacts may carry the same schema in
`spec.prevalidation` for overlay-owned restrictions. The seeded live catalog
uses this mechanism only for categorical restrictions mirrored by normal
rules, with source provenance and conservative missing-fact behavior.
Prevalidation is catalog evidence, not a heuristic shortcut or a replacement
for decision artifacts.

`term_months` remains the legacy term-bucket anchor exposed to existing rules
as `product.termMonths`; `exact_term_months` is the actual candidate term. The
seeded catalog marks FNMA as DU/manual, FHLMC as LPA/manual, government
products as manual/streamline, and non-agency rows as manual. This is catalog
metadata, not Rust agency branching.
