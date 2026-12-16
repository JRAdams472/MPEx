# Investor Catalog Framework (MPE-424)

MPEx separates **agency execution** from **non-agency investor ownership**. `agency` remains the closed eligibility/architecture dimension (`fnma`, `fhlmc`, `gnma-fha`, `gnma-va`, `gnma-usda`, `non-agency`). `investor` is an open catalog dimension identifying the execution owner or tenant catalog that owns a non-agency product.

## Registry and ownership

`investors` is catalog metadata, not executable rules:

- `kind`: `agency`, `investor`, or `tenant`
- `owner`: accountable catalog owner (`platform` or a tenant identifier)
- `content_class`: `production`, `representative`, or `synthetic`
- `metadata`: provenance, migration status, and owner-specific notes

Executable behavior still lives only in immutable decisions, programs, matrices, and rate sheets. Those artifacts use the normal draft -> publish -> promote lifecycle. Investor registry rows are descriptive metadata and do not bypass publication. Seeded representative artifacts carry `metadata.ownership` and `metadata.source` so their owner and content class remain visible beside the executable artifact.

## Product association and rate sheets

A non-agency product may set `products.investor` to an investor code. `products.rate_sheet_key` optionally names the rate-sheet artifact used by pricing; when null, pricing preserves the existing product-code association. The Harborview representative products intentionally share `HV-JUMBO-CORE` to exercise explicit sheet association. This is an association mechanism, not an inference engine: MPEx does not merge sheets, choose among competing investor executions, or claim that one investor's sheet applies to another investor.

The MND importer remains product-key oriented. A shared investor sheet should therefore be managed as a deliberate sheet artifact unless a future importer mapping is added.

`rate_sheet_keys` is the registry that makes the association explicit. Product codes are registered automatically when product rows are inserted so the legacy product-code fallback keeps working. Shared investor keys must be registered deliberately by the catalog migration/seed before either a product references them or a sheet is written. Phase 12 does not add a public key-registry mutation UI; artifact writes still validate that the key is registered rather than silently inventing an execution owner.

## Investor overlay artifact model and composition

Investor execution differences use the existing immutable `programs` artifact store with `kind: "investor"`. MPEx deliberately does **not** maintain a parallel investor-rule table: versioned draft/publish/promote behavior, snapshot resolution, validation, audit history, and environment lanes are already the artifact platform's job. The `kind` value is now semantic rather than merely descriptive:

- `program` / `feature`: shopper or lender-configured composition. These may be manual, automatic, optional variant-producing, mandatory, or always-applied according to the existing program contract.
- `investor`: execution-layer variance owned by the investor selected by `products.investor`. Investor artifacts must use `attachment.mode: "auto"`, `variant.attachment: "mandatory"`, `variant.behavior: "alwaysApplied"`, and a non-empty `appliesTo.investors` list. They may not declare optional-variant `compatibility.conflictsWith`; because investor overlays are automatic execution layers rather than shopping combinations, mutually exclusive content must be explicit in `autoWhen` or artifact scope instead of being resolved silently.

Investor overlays are never requested through `scenario.programs`, never appear in `variant.programSet`, and never multiply product-search variants. They resolve automatically for each exact product execution when all scoped dimensions match. `appliesTo` dimensions AND together: loan type, amortization, closed agency vocabulary, and open investor code. `autoWhen` then evaluates against the exact prepared row context. Resolution and same-layer ordering use sorted artifact keys.

The evaluation contract is layered and deterministic:

1. the base+product decision graph produces the main verdict;
2. shopper program/feature overlays compose first using the pre-existing manual/auto/variant semantics;
3. investor execution overlays compose second, after shopper programs;
4. within one layer, suppressions union before relaxations and additional rules run in sorted artifact-key order;
5. program-layer suppression can waive only the incoming base/product reasons because programs are the first mutation layer;
6. investor-layer suppression may waive incoming base, product, or program-emitted reasons, which is how a governed investor variance can tighten or loosen a program outcome;
7. an overlay cannot suppress a reason emitted by another overlay in the same layer, because same-layer suppressions are resolved before any same-layer rules emit. Change same-layer behavior by publishing a new version of the responsible artifact, not by hidden ordering tricks. Optional-variant conflict metadata is rejected for investor overlays, so there is no implicit first-winner conflict resolution;
8. matrices still apply in priority/key waterfall order, and overlay-scoped matrices activate only when their declaring program or investor overlay is attached.

Provenance is explicit. Row-level `programs` and `investorOverlays` are separate arrays and each entry carries `layer`. Overlay-generated reasons use `program:<code>` or `investor:<code>` sources. Pricing suppression uses the same prefixes in `suppressedBy`; overlay-scoped matrix lines retain the legacy `program` provenance string and also expose structured `activatedBy: {layer, code, provenance}` evidence.

## Shared-base catalog pattern

The preferred non-agency shape is a shared structural base decision plus small governed investor overlays. The base owns execution-independent facts such as required loan fields, product/amortization fit, term fit, and broad loan-type identity. The investor overlay owns credit, ratio, amount, occupancy, feature, and pricing variance. This avoids copying a full decision graph for every investor while keeping every row's final verdict exact.

FNMA/FHLMC were reviewed as a possible additional pilot. They were not collapsed in this phase because their artifacts encode genuinely divergent agency credit policy rather than one common conventional base with investor-style variance. Concrete divergences include DU versus LPA outcome handling, different manual-underwriting ratio/credit/reserve matrices, occupancy/unit restrictions, conforming/high-cost amount logic, refinance seasoning/capacity rules, and ARM parameter policy. Extracting only mechanical input-presence checks would add composition complexity without meaningful fidelity or scaling benefit, and splitting those agency differences into investor-style overlays would risk implying a common conventional rulebook that the sources do not support. Harborview is the representative non-agency pilot; future agency refactoring should be source-driven rather than forced into visual similarity.

## Representative Harborview catalog

`seed/012_investor_catalog.sql` defines `harborview-financial` as **representative** synthetic catalog content and seeds:

- fixed 30-year and 15-year jumbo products
- a 7/1 ARM jumbo product
- a fixed 30-year interest-only product
- the shared `eligibility.base.nonagency.jumbo` structural base decision
- a shared representative rate sheet
- core representative eligibility assumptions in `hvCoreAssumptions`
- occupancy and interest-only investor execution overlays
- investor-gated price/feature matrices

Harborview is not a real lender or investor. The seed is a framework fixture: it demonstrates owner/content-class separation and deterministic investor overlay composition without making any universal non-agency eligibility claim. Missing borrower/debt facts fail closed through explicit representative assumptions.

## Migrating a named investor catalog

When source material is supplied:

1. add or update the investor registry row with `content_class='representative'` and owner/migration metadata;
2. reuse or extend a shared structural base when the source material supports it, then extract source facts into versioned artifacts using the agency-rules workflow: product rows, shared or investor-specific base decisions, investor overlays, matrices, rate sheets, and tests;
3. keep unknown or undocumented dimensions absent rather than inventing universal non-agency rules;
4. label partially executable/process-only requirements in artifact metadata;
5. golden-test wide-open search, explicit investor-filtered search, eligibility composition, and pricing;
6. only after owner review change `content_class` to `production` and migrate/publish through the normal immutable artifact lifecycle.

Do not treat a real investor overlay as a tenant customization merely because it is non-agency. Production investor content and tenant customization should be distinguishable by `kind`, `owner`, and `content_class`.
