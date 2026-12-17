# Product-search scaling and lean shopping performance megaplan

Status: active - Phases 1-3 merged; Phase 4 implementation; Phase 7 (product create/edit) added 2026-12-16
Date: 2026-12-16
Parent ticket: MPE-442

## Objective

Make wide-open product search scale with catalog complexity instead of row count, reduce work spent on impossible or unaudited rows, and make compact shopping responses the normal integration shape while preserving the immutable, idempotent, fully auditable evaluation model. The plan also includes the catalog-composition work needed to make sharing durable: common rules should be modeled once, with investor-specific behavior layered as explicit overlays analogous to the existing product/program overlay mechanism.

This is a performance, catalog-composition, and API-shape megaplan, not a credit-policy change. No phase may change which product/program/path variant is eligible for a correctly represented scenario, except where a response contract deliberately controls whether existing ineligible detail is returned.

## Current baseline and directional evidence

Current `main` benchmark evidence from `wide_open_variant_expanded_benchmark_artifact` on 2026-12-16:

| Measurement | Result |
|---|---:|
| Wide-open mixed-agency conforming refinance wall time | 351.21 ms |
| Pricing-stage elapsed time inside that response | 12.68 ms |
| Candidates evaluated / rows returned | 408 / 408 |
| Eligible and priced rows | 36 |
| Ineligible rows | 372 |
| Wide-open pinned-pricing response | 1,111,910 bytes |
| Constrained v2 variant-expanded search | 66 rows / 62.41 ms / 195,626 bytes |
| Sequential constrained median / p95 | 61.18 ms / 62.24 ms |
| Four-request concurrent batch | 326.97 ms |

These are debug-build local measurements, but they expose the scaling shape clearly: most rows are ineligible, response bytes are a first-class cost, and pricing is not the dominant wide-open cost.

Directional evidence from the investor-sharing experiment described for this plan:

- Sharing repeated rule work across investors helps, but program variants such as HomeReady, HomeStyle, and similar still repeat the same agency decision evaluation because each variant carries a different program set.
- In the explored catalog shape, roughly 589 expanded rows could collapse toward approximately one shared main-rule evaluation per product/execution path, about 60 evaluations, when the decision artifacts do not read program-variant fields.
- Eligible-only plus best-investor shopping output reduced one wide response from about 1.8 MB to about 268 KB.

The overlay consequence is architectural: memoization alone cannot remove duplication when near-identical investor requirements live in separate full rule artifacts. Shared base rules plus explicit investor overlays are required for durable scaling across both investors and programs.

Those exact counts are catalog-dependent. The megaplan should instrument and improve the scaling behavior rather than hard-code those counts as universal truth.

## Relationship to existing tickets

This plan absorbs or refines parts of the existing performance follow-ups:

- `MPE-428` already calls out v2 product-search variant memoization. Phases 1 and 4 implement that idea in the narrower eligibility-search path first. Matrix parallelism and decision-graph fusion may remain follow-up work after measurement.
- `MPE-430` already calls out pagination/field projection. Phase 5 implements the compact/projection portion needed for lean shopping; unbounded audit output remains explicit opt-in. If cursor pagination is still needed after Phase 5, it can remain a follow-up or become part of that phase's final design.
- `MPE-431` remains complementary. Lean rows make on-demand drill-down more important; the final phase should either implement enough drill-down for audit parity or keep `MPE-431` explicitly open.

The investor-only sharing change mentioned in the objective is treated as the starting point. If that change is not yet merged when Phase 1 begins, Phase 1 first reconciles or ports it before extending sharing across program variants.

## Non-negotiable correctness boundaries

- Evaluation remains idempotent: the same request and resolved snapshot produce the same business outcome.
- No database, clock, random, network, or other I/O enters the engine path.
- Sharing is semantic memoization only. It must never reuse an outcome when the decision can read a differing input.
- Dependency analysis must be conservative. Unknown or dynamic input access makes a decision sensitive to that dimension rather than allowing unsafe sharing.
- Program and investor overlays/adjustments are reapplied per exact variant after any shared main-rule outcome is reused. A shared pre-overlay outcome must never cause one variant or investor execution to inherit another row's overlay mutation.
- Investor-overlay composition is explicit versioned rules content. It must have deterministic layering, conflict, suppression, tightening/loosening, and provenance semantics rather than relying on artifact authoring accidents.
- Trace/audit mode must not fabricate per-row evidence. If reused work cannot honestly produce row-specific traces, tracing either disables sharing for that request or the response explicitly identifies reuse according to a documented contract.
- Catalog prevalidation is conservative. Missing or ambiguous metadata means evaluate normally; it never means reject.
- Prevalidation may skip only candidates that are impossible under machine-readable catalog facts. It must not approximate credit policy or introduce heuristic false negatives.
- Row ordering, summary counts, pricing provenance, fact-override provenance, assumptions, and derived-fact provenance remain deterministic.
- Compact shopping responses must retain exact row identity and enough context to re-fetch or recompute full audit detail for a returned row.
- v1/v2 compatibility is not silently broken. Any changed default response shape is introduced through a versioned contract, an explicit response profile, or a documented migration path.

## Cross-phase measurement requirements

Every phase must extend the benchmark artifact rather than relying on wall time alone. The artifact should eventually include:

- expanded candidate rows;
- catalog-prevalidated rows;
- main eligibility decision invocations;
- shared-evaluation hits and misses by dimension;
- program/investor-overlay applications;
- pricing invocations;
- blocking-worker/runtime count or equivalent batching evidence;
- response bytes by response profile;
- sequential and concurrent wall time;
- correctness parity status against the unoptimized fixture.

Performance claims must compare the same machine, database seed, snapshot revision, request body, and debug/release build shape. The committed benchmark remains workload-shape evidence, not a production SLA.

## Phase 1 — Dependency-aware sharing across programs and investors

### Scope

- Reconcile the existing investor-only sharing work if it is not already merged.
- Build a conservative decision-input dependency model for eligibility artifacts. At minimum it must distinguish whether base/product decisions read:
  - program or program-set fields;
  - investor fields;
  - product fields;
  - execution-path or underwriting-path fields;
  - derived economic facts;
  - fact overrides.
- Prefer static artifact/input dependency analysis where the JDM structure is knowable. Treat dynamic or unanalyzable access as sensitive.
- Replace full-context string serialization in sharing keys with deterministic structural hashing or an equivalent cheap canonical projection. The key must include snapshot/revision identity, decision identity, trace/audit mode where relevant, and every input the decision can read.
- Share main base/product eligibility outcomes across program variants and investors only when the relevant decisions are insensitive to the differing dimension.
- Keep program overlay adjustment outside the reused work and apply it independently to every exact row.
- Add hit/miss counters and benchmark fields for actual decision invocations versus expanded rows.
- Add unit and golden tests with decisions that do and do not read program/investor fields, including overlay-carrying variants.

### Acceptance criteria

- Program variants whose governing decisions do not read program fields reuse the same pre-overlay main outcome; their post-overlay outcomes remain variant-specific.
- New optional programs do not inherently multiply main-rule invocations when decisions are program-insensitive.
- In the canonical catalog benchmark, main eligibility invocations move decisively toward the product/execution-path baseline rather than expanded-row count, with exact counts reported in the artifact.
- Golden outputs for representative FNMA/FHLMC/government/investor scenarios are unchanged after post-overlay application.
- Trace behavior is explicit and tested.
- The sharing key no longer requires serializing each row's full context into a retained string key.
- No regression in the no-DB-inside-engine or idempotence invariants.

## Phase 2 — Shared-base investor overlay composition

### Scope

- Define the canonical investor-overlay layer analogous to the existing product/program overlay mechanism: investor-specific behavior becomes an explicit delta over shared agency/product-family base rules instead of a near-duplicate full base decision.
- Decide whether the existing immutable program artifact model with `appliesTo.investors` is sufficient or whether a distinct investor-overlay artifact kind/metadata envelope is required. Prefer reusing the existing overlay composition machinery unless a concrete semantic gap is proven.
- Establish and document deterministic composition semantics across:
  - shared base decisions;
  - product decisions;
  - investor overlays;
  - program/product overlays;
  - pricing matrices and overlay-scoped matrices.
- Define precedence and provenance for tightening, loosening, suppression, relaxation, additional rules, and conflicting overlays. The design must handle cases such as an investor tightening a program allowance or applying an approved investor variance without relying on accidental artifact ordering.
- Treat investor as catalog/execution-owner dimension, not a borrower fact. This phase does not add tenant resolution, entitlement enforcement, or multi-tenant governance.
- Pilot the model with conventional FNMA/FHLMC catalog content where source fidelity permits: extract common rules into shared base artifacts and express Fannie/Freddie differences as versioned investor/agency-overlay artifacts.
- Use the existing Harborview representative catalog as the non-agency regression fixture for investor-targeted overlays; extend it only where needed to prove the generalized composition contract.
- Preserve immutable artifact lifecycle, ownership/content-class metadata, source traceability, and golden agency/investor tests.
- Align investor-overlay activation with pricing matrices so eligibility and pricing provenance explain the same execution layer.

### Acceptance criteria

- The investor-overlay composition contract is documented, including layer ordering, tightening/loosening behavior, conflicts, suppression, and tie-breaks.
- Representative FNMA/FHLMC scenarios preserve final eligibility and pricing outcomes after shared-base extraction; reason ids/messages remain stable unless a deliberate provenance improvement is documented.
- Investor overlay provenance is distinguishable from base, product, and program provenance in row output.
- A synthetic scaling fixture can add a new investor execution by supplying overlay artifacts without duplicating the full shared base decision.
- Investor overlays do not defeat Phase 1 sharing: shared pre-overlay outcomes remain reusable, and overlay applications are counted separately in the benchmark artifact.
- Agency catalog, investor catalog, seed catalog, and golden pricing/eligibility tests remain green.
- Full Rust/web/CI verification is green and proof is posted on the phase ticket before merge approval.

## Phase 3 — Catalog prevalidation and safe early exit

### Scope

- Add provenance-backed, machine-readable catalog prevalidation facts for basic impossible-fit dimensions. Represent categorical investor-overlay restrictions through the same mechanism when they are truly categorical rather than hiding them in expensive overlay expressions. Initial candidates include:
  - loan amount minimum/maximum bands;
  - loan type;
  - lien type;
  - occupancy;
  - purpose or refinance-family restrictions where truly categorical;
  - veteran/government-program categorical prerequisites where representable without private borrower data.
- Decide the schema location deliberately: product metadata, program metadata, investor metadata, or a versioned prevalidation artifact. Do not scatter unowned logic through code.
- Keep metadata conservative. Absence of a rule/fact means normal evaluation.
- Skip main decision evaluation for rows conclusively excluded by catalog facts.
- When `includeIneligible: true`, materialize cheap catalog-generated ineligible rows with structured prevalidation reasons rather than running fully explained rule passes.
- When `includeIneligible: false`, omit those rows before expensive row construction and avoid their rule evaluations entirely.
- Add safe fast-fail behavior for rule evaluation when the caller does not need ineligible detail and the row's final status can be proven without collecting every failure. Conditional mode must not accidentally convert missing-evidence outcomes into hard failures.
- Report prevalidated/skipped counts in summary and benchmark artifacts.

### Acceptance criteria

- Categorically impossible rows do not invoke the main eligibility decision path.
- Rows with missing/ambiguous prevalidation metadata still evaluate exactly as before.
- Final eligibility status parity is proven against the unoptimized path for a fixture matrix covering strict and conditional modes.
- `includeIneligible: false` measurably reduces both wall time and response bytes.
- `includeIneligible: true` remains auditable through structured catalog prevalidation reasons, even though it no longer pays for full rule explanation on impossible rows.
- Seed/catalog tests validate that prevalidation metadata is internally consistent and source-traceable.

## Phase 4 — Batched evaluation workers and lazy row materialization

### Scope

- Replace the current one-current-thread-runtime-per-candidate shape in `evaluate_product_decisions` with a bounded batching model:
  - a small number of blocking workers;
  - one runtime per worker rather than one per row;
  - deterministic partitioning or work distribution;
  - original candidate ordering preserved when results are reassembled.
- Keep each row failure isolated so one panic/join failure cannot corrupt unrelated outcomes.
- Reduce avoidable context cloning where safe, especially shared base facts reused across rows.
- Materialize full response rows lazily:
  - retain compact evaluation metadata internally;
  - omit rows filtered by `includeIneligible: false` before constructing bulky provenance, execution-context, program, or pricing detail;
  - construct audit detail only for returned rows.
- Revisit structural-hash key cost after Phase 1 and optimize allocations/copies where measurement shows meaningful overhead.
- Add instrumentation proving the number of worker runtimes no longer scales linearly with expanded row count.

### Acceptance criteria

- A wide-open search no longer creates hundreds of independent small async runtimes.
- Output ordering and row identity remain deterministic across sequential and concurrent requests.
- Worker/runtime count is bounded independently of candidate count or scales only with configured parallelism.
- Benchmarks show reduced per-row overhead without correctness drift.
- Memory/copy improvements are reported qualitatively or quantitatively in the artifact.
- Golden integration tests and hardened concurrency tests remain green.

## Phase 5 — Lean shopping response contract and consumer migration

### Scope

- Define explicit response profiles or an equivalent versioned contract, for example:
  - `shopping` / compact: eligible and useful conditional rows, exact row identity, dimensions, variant/program identity, normalized status, pricing economics, required-input summary, and a drill-down key;
  - `audit` / full: current complete context, full reasons, assumptions, derived facts, program detail, and trace evidence.
- Make the loan-officer/shopping integration use the lean shape by default.
- Implement deterministic best-investor or best-execution reduction if that is part of the shopping contract. Ranking and tie-breakers must be documented and golden-tested; no arbitrary row ordering may decide the winner.
- Preserve full audit output as explicit opt-in rather than deleting capability.
- Decide the compatibility mechanism explicitly:
  - preferred: additive response-profile field on v2 plus client migration;
  - alternative: product-search v3 if defaults or row shape must change incompatibly.
- Use field projection/pagination work from `MPE-430` as needed to bound large results.
- Ensure compact rows retain enough exact context or a stable drill-down key to recompute full evidence for one row without reshaping the request manually.
- Keep compact overlay provenance sufficient to distinguish base, product, program, and investor-overlay contributions even when bulky audit detail is omitted.
- Update the web pricing/search sandbox or loan-officer view to consume the lean default and provide an explicit audit/detail path.

### Acceptance criteria

- The canonical wide-open shopping response is dramatically smaller than the full audit response; target approximately 300 KB or less for the workload represented by the directional 268 KB experiment, catalog permitting.
- Returned compact rows still carry exact product/program/path/variant pricing identity.
- Best-investor or best-execution reduction is deterministic and documented.
- Full audit mode remains available and byte-for-byte meaningful for the same snapshot/request.
- API contract docs, TypeScript types, tests, and web consumers are updated together.
- User-facing sandbox changes are covered by Playwright evidence.

## Phase 6 — End-to-end validation, capacity guidance, and closeout

### Scope

- Extend `wide_open_variant_expanded_benchmark_artifact` into a before/after scaling artifact with counters from every phase.
- Add at least one synthetic scaling fixture that demonstrates diminishing marginal cost when adding:
  - an investor execution sharing a common base with only a small investor overlay;
  - an optional program variant with identical main-rule inputs;
  - a categorically impossible product row.
- Re-run the canonical benchmark matrix:
  - wide-open full audit;
  - wide-open lean shopping;
  - constrained shopping;
  - government program/path variants;
  - representative investor/jumbo economics;
  - sequential and concurrent traffic.
- Compare debug-local results and, where practical, release-build results so capacity guidance is not based only on debug binaries.
- Update `docs/product-search-api.md`, `docs/product-search-performance.md`, README claims, and operator/integration guidance.
- Reconcile overlapping tickets `MPE-428`, `MPE-430`, and `MPE-431`: close absorbed scope, retain remaining scope with updated descriptions, or file focused follow-ups.
- Confirm whether the shared-base investor-overlay model leaves any full duplicated investor decisions behind deliberately, and document why those remain.
- Post the parent close-out report with measurements, coverage, residual risks, and follow-ups.

### Acceptance criteria

- Wide-open shopping cost scales primarily with distinct decision inputs and useful returned rows, not raw expanded-row count.
- The benchmark artifact proves lower decision invocations, fewer prevalidated rows reaching the engine, bounded worker/runtime behavior, and lower lean-response bytes.
- No golden eligibility or pricing regression is introduced.
- CI remains fully green: Rust, web, E2E, audits, gitleaks, and SonarQube.
- Documentation tells integrators exactly when to use lean shopping, full audit, constraints, pinned pricing, and trace drill-down.
- Remaining performance opportunities are explicit tickets rather than undocumented assumptions.

## Phase 7 — Product create and edit screens

This phase is additive catalog-management scope attached to the same parent. It is not
performance work and is intentionally sequenced after the scaling closeout so the
performance validation in Phase 6 is not blocked by unrelated UI scope.

### Scope

- Products are currently seed-only catalog rows: `GET /api/products` is read-only and the
  admin API exposes only margin and rate-config mutation. The `/products` web screens
  mirror that limitation — catalog identity fields cannot be created or edited outside SQL.
- Add governed admin API endpoints for product create and update:
  - identity and shape: code, name, description, loan type, amortization, term months or
    exact term, ARM initial fixed months, interest-only flags;
  - execution binding: agency, investor linkage, execution paths, product family,
    eligibility base decision key, rate sheet key;
  - release disposition: catalog lane and active flag. Deactivation rather than deletion;
    no hard deletes of rows that historic evaluation or audit evidence may reference.
  - prevalidation metadata, validated through the schema-v1 parser before persistence.
- Validate referential integrity before write: eligibility base artifact exists, investor
  exists, rate sheet key resolves, execution path shape is representable, enum fields are
  canonical, and prevalidation metadata parses. Invalid writes fail loudly with field-level
  errors rather than partial persistence.
- Record hash-chained audit events for create/update/deactivate with before/after field
  evidence. Product edits mutate catalog state directly rather than the immutable artifact
  lane, so the audit trail is the governance record; document that boundary explicitly.
- Build the web create/edit experience:
  - create screen with sectioned form (identity, product shape, execution binding, release
    disposition, rate source, optional prevalidation JSON with inline validation);
  - edit screen reusing the same form, with the existing margin/rate-config editing folded
    into one coherent product-editing surface rather than parallel one-off panels;
  - admin-role gating consistent with the existing role model; viewer read access unchanged;
  - empty/error/validation states consistent with the existing dark design system.
- Product search and evaluation behavior must reflect edits on the next snapshot resolution
  without requiring reseed or restart; document cache-invalidation behavior.

### Acceptance criteria

- An admin can create a new product through the UI and evaluate it in product search
  without touching SQL or reseeding.
- An admin can edit catalog fields on an existing product; edits are validated, audited,
  and visible to subsequent evaluation.
- Invalid references (missing decision key, unknown investor, malformed prevalidation) are
  rejected with field-level errors and write nothing.
- Viewer and pricer roles cannot mutate; role enforcement is proven by API tests.
- Deactivation hides the product from default search while preserving historic audit
  evidence; no hard delete path exists.
- API integration tests cover create/update/validation/audit/role-gating; web tests cover
  form behavior; Playwright screenshots document the screens.
- Docs updated: product-search API surface, security/role documentation, and README product
  management claims. CI fully green with proof posted before merge approval.

## Phase 8 — Versioned products with rule-style promotion

This phase is additive catalog-governance scope attached to the same parent. It closes
the remaining gap between the immutable-artifact invariant and the product catalog:
products are the one evaluation input that still mutates in place, so historic
evaluation cannot exactly reproduce a product definition that has since been edited.

### Scope

- Products are currently mutable catalog rows: edits UPDATE in place, seeds upsert in
  place, and hash-chained audit events are the only governance record. Every other
  evaluation input (decisions, matrices, rate sheets, programs, overrides) is already
  an immutable artifact keyed `(key, status, published_at)` and resolved through
  point-in-time publications.
- Re-model products as versioned artifacts:
  - immutable product versions keyed `(code, status, published_at)`, carrying the full
    product definition (identity, shape, execution binding, rate source, prevalidation
    metadata, catalog lane, active disposition);
  - draft working copies editable in the dev lane; publish/promote flows match the
    existing artifact lifecycle, including environment lanes and publication resolution;
  - snapshot resolution treats the product catalog as part of the immutable publication:
    historic `asOf` evaluation resolves the product version in effect at that instant,
    and the snapshot fingerprint must change when the resolved product set changes.
- Migrate existing rows: backfill current catalog state as the initial published
  baseline per lane; convert seed scripts to idempotent versioned upserts in the draft
  lane without rewriting published history.
- Move referential-integrity validation (eligibility base exists, investor exists, rate
  sheet key resolves, execution path shape representable, prevalidation parses) to
  publish time so invalid drafts never become resolvable catalog state.
- Deactivation becomes a versioned disposition change rather than a mutable flag flip;
  no hard deletes of versions that historic evaluation or audit evidence may reference.
- Align the Phase 7 create/edit screens with the versioned lifecycle: editing produces
  draft working copies and publish/promote follows the same UX patterns as programs,
  decisions, and matrices, rather than direct mutation plus audit events. Where Phase 7
  ships first on the mutable model, this phase migrates its editing surface and documents
  the governance-boundary change.
- Product search constraints, dimension metadata, and wide-open expansion must resolve
  against the same versioned catalog as evaluation; no parallel read path may bypass
  publication resolution.

### Acceptance criteria

- Historic evaluation reproduces exactly: re-running a past `asOf` search after editing
  a product returns byte-identical row evidence for the version in effect at that time.
- Publish/promote of a product version invalidates the snapshot fingerprint exactly once
  and is reflected in subsequent evaluation without reseed or restart.
- Draft edits are invisible to published-lane evaluation until published.
- Invalid references are rejected at publish time with field-level errors; drafts may be
  saved incomplete but never resolve.
- Seeds converge the draft lane idempotently without rewriting published versions.
- Deactivation is versioned and auditable; historic evidence for prior versions is
  preserved.
- API integration tests cover versioned lifecycle, historic reproduction, fingerprint
  invalidation, and role gating; web tests and Playwright screenshots document the
  updated editing/promotion surface.
- Docs updated: immutable-artifact invariant claims, rules-versioning documentation,
  operator guidance, README. CI fully green with proof posted before merge approval.

## Suggested quantitative targets

These are targets, not correctness requirements. They should be re-baselined after Phase 1 measurement:

- Main eligibility invocations in the canonical insensitive-variant workload within 2x of the product/execution-path baseline, with a clear explanation for any remaining multiplier.
- At least 50 percent lower wide-open full-audit wall time on the same debug benchmark, before response-shape savings.
- At least 70 percent lower wall time or response-processing cost for the lean shopping path compared with the current wide-open full-audit path, measured end to end.
