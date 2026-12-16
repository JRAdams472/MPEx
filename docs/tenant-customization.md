# Tenant customization and golden-scenario regression harness

MPE-381 phase 7 demonstrates tenant/investor customization using the rules
content primitives MPEx already has. It does **not** add a tenant schema,
tenant resolver, tenant-aware cache key, or any agency/investor outcome logic
to Rust.

## Current platform limitation

MPEx currently has no first-class tenant or investor primitive:

- products have an `agency` dimension, but `agency` describes the agency/base
  program family (`fnma`, `fhlmc`, `gnma-fha`, `gnma-va`, `gnma-usda`, or
  `non-agency`), not a buying tenant/investor;
- program overlay `appliesTo.agencies` intentionally uses that finite agency
  vocabulary, so a tenant cannot be represented as a new agency value without
  changing platform semantics;
- there is no canonical PII-free `tenant`/`investor` input fact, no tenant
  catalog table, no tenant resolution service, and no tenant-aware publication
  or snapshot lane;
- program expressions cannot ask whether another program is attached.

Phase 7 therefore models tenant customization as **layered versioned rules
content**: manual program overlays plus overlay-scoped matrix artifacts. The
agency base decisions remain untouched. A caller layers a tenant by listing
its overlay codes in `scenario.programs`; standard program composition then
adds/suppresses reasons and activates overlay matrices. This is deliberately
explicit and useful for regression testing, but it is not a complete tenant
platform model.

## Seeded synthetic overlays

`seed/009_tenant_customization.sql` adds four synthetic `tenantAlpha*` overlays
scoped to conventional fixed FNMA products. They are examples of tenant
preferences, not agency guidance and not confidential investor pricing:

| Artifact key | Demonstration |
| --- | --- |
| `tenantAlphaStrictCredit` | Stricter credit: fails representative credit scores below 700 with `tenant.fico.min`. |
| `tenantAlphaStatePropertyExclusion` | State/property exclusions: FL properties and condos fail with tenant-namespaced reasons. |
| `tenantAlphaPricingOverlay` | Pricing overlay: activates `llpa.tenantAlpha.priceOverlay`, a synthetic +0.375 price adjustment. |
| `tenantAlphaHomeReadyTightening` | Tightened program behavior: intended to be layered with `homeReady`; re-tightens the tenant's LTV cap to 95%. |

All four use `attachment.mode = "manual"`. They are selected with:

```json
{
  "scenario": {
    "programs": ["tenantAlphaStrictCredit"]
  }
}
```

The reasons they emit carry normal overlay provenance such as
`source: "program:tenantAlphaStrictCredit"`. Artifact specs also carry
metadata identifying them as `layer: "tenant-overlay"`, synthetic examples,
their exact `reasonSource`, and process-only notes about the missing
tenant-selection primitive.

The pricing matrix is overlay-scoped because only `tenantAlphaPricingOverlay`
declares it in `pricing.matrices`. It never participates in ordinary pricing
unless that program is attached to the product being priced.

## Golden-scenario harness

`tests/support/golden.rs` is a reusable, data-driven regression harness. It is
generic infrastructure rather than rules content: it contains no agency,
program, tenant, or investor outcomes. A catalog declares scenarios as JSON;
the harness POSTs each one to either `/api/evaluate/eligibility` or
`/api/evaluate/pricing` and asserts the response.

Catalog shape:

```json
{
  "version": 1,
  "scenarios": [
    {
      "id": "stable.unique.id",
      "description": "human-readable purpose",
      "endpoint": "eligibility",
      "input": {
        "loan": {"type": "conventional", "ltv": 90},
        "borrower": {"creditScore": 700},
        "property": {"type": "sfr", "state": "TX"},
        "scenario": {"lockTermDays": 30, "programs": []}
      },
      "expect": {
        "outcomes": {
          "FNMA30": {
            "bucket": "eligible",
            "reasonIdsExact": [],
            "reasonIdsInclude": [],
            "reasonIdsExclude": ["tenant.fico.min"],
            "reasonSources": {"ltv.max": "program:exampleOverlay"},
            "programCodesInclude": ["exampleOverlay"],
            "programCodesExclude": []
          }
        }
      }
    }
  ]
}
```

Eligibility assertions cover:

- `bucket` (`eligible` or `ineligible`);
- exact ordered reason ids (`reasonIdsExact`) when ordering matters;
- inclusion/exclusion of reason ids;
- reason provenance through `reasonSources`;
- attached program inclusion/exclusion.

Pricing scenarios use `endpoint: "pricing"` plus an explicit `products` filter
and optional `rate`/`lockTermDays`. Pricing assertions cover:

- `bucket` (`priced` or `unpriced`) and `lineCount`;
- selected line values (`rate`, `lockTermDays`, `basePrice`,
  `adjustmentTotal`, `price`);
- adjustment matrix key, waterfall status, and numeric value;
- matrix keys that must be absent;
- attached program inclusion/exclusion.

Before any HTTP call, catalog validation rejects duplicate ids, malformed
endpoint-specific sections, non-object inputs, obvious PII keys, and SSN-shaped
strings. The API's own PII guard remains authoritative; the harness check is a
fast fixture-authoring guardrail.

`tests/fixtures/tenant_golden_scenarios.json` is the compact phase-7 catalog.
It exercises passing/failing strict-credit boundaries, wrong-agency
non-application, state/property exclusions, baseline versus tenant-tightened
HomeReady behavior, and pricing overlay activation/inactivity. The harness can
run future agency baseline catalogs without embedding or duplicating those
rules in Rust.

## Running

```bash
# Pure harness/catalog tests; the DB-gated acceptance test reports a skip when
# DATABASE_URL is absent.
cargo test --test tenant_customization_harness

# Full end-to-end pass against a Postgres database:
DATABASE_URL=postgres://mpex:PASSWORD@localhost:5432/mpex \
  cargo test --test tenant_customization_harness -- --nocapture
```

The DB-gated test runs migrations and every seed file in filename order, then
evaluates the catalog at `asOf: "draft"`.

## Platform gaps and intentional non-goals

1. **No tenant identity/resolution.** Real tenant selection needs an explicit
   platform design: canonical tenant/investor input or routing context,
   tenancy-scoped artifact ownership, validation, publication/promotion
   semantics, snapshot cache dimensions, and authorization.
2. **Manual attachment is not tenant governance.** Any caller can request any
   manual program overlay it knows about. That is acceptable for a demonstration and
   regression catalog, not for enforcing tenant-specific entitlements. This is
   distinct from `kind: "investor"` execution overlays, which are not manually
   requestable and resolve from product execution metadata.
3. **Inter-program conditions are limited to composition facts.** Overlay
   eligibility expressions can inspect the exact shopper `variant.programSet`
   (for example, whether `homeReady` is present), but they cannot inspect
   another overlay's private spec, emitted-only reasons before same-layer rules
   run, or investor execution overlays as shopping choices. Richer conditional
   overlay composition still needs deliberate platform semantics rather than a
   hidden Rust special case.
4. **Finite agency scope.** `appliesTo.agencies` is agency vocabulary, not a
   tenant extension point. Tenant artifacts are scoped above existing agencies
   (here, FNMA); they cannot define a new base agency.
5. **Pricing provenance is matrix-level.** The waterfall records overlay
   matrix activation and suppression provenance, including the program/investor
   layer, but there is still no separate tenant authorization or tenancy dimension
   in the response schema.
6. **No tenant-specific rate sheets or products.** This phase demonstrates
   pricing through an overlay matrix. True tenant-specific product trees,
   rate-sheet namespaces, or investor delivery commitments are outside the
   current model.

Those gaps should be designed as platform work in a separate ticket rather
than smuggled into rules content or agency-specific Rust branches.
