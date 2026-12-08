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

## Overlay and matrix precedence/composition

Programs can target investors with `appliesTo.investors`; matrices can target them with `activation.investors`. Both dimensions are open-vocabulary exact matches. They compose with the existing dimensions by AND:

- loan type matches the loan/product lane
- amortization matches the product
- agency matches the product's closed agency value
- investor matches the product's investor value

Overlay composition remains deterministic:

1. attachments resolve in sorted artifact-key order;
2. suppression is unioned across attached programs before overlay rules run;
3. relaxations and additional rules apply in sorted program order;
4. matrices sort by priority and key;
5. overlay-scoped matrices activate only when their declaring program is attached;
6. compatibility conflicts are explicit and symmetric.

There is no tenant-specific numeric precedence override in this phase. That is deliberate: deterministic artifact ordering plus explicit suppression/conflict metadata is the precedence contract.

## Representative Harborview catalog

`seed/012_investor_catalog.sql` defines `harborview-financial` as **representative** synthetic catalog content and seeds:

- fixed 30-year and 15-year jumbo products
- a 7/1 ARM jumbo product
- a fixed 30-year interest-only product
- a shared representative rate sheet
- core representative eligibility assumptions
- occupancy and interest-only feature overlays
- investor-gated price/feature matrices

Harborview is not a real lender or investor. The seed is a framework fixture: it demonstrates owner/content-class separation and deterministic investor overlay composition without making any universal non-agency eligibility claim. Missing borrower/debt facts fail closed through explicit representative assumptions.

## Migrating a named investor catalog

When source material is supplied:

1. add or update the investor registry row with `content_class='representative'` and owner/migration metadata;
2. extract source facts into versioned artifacts using the agency-rules workflow: product rows, program overlays, matrices, rate sheets, and tests;
3. keep unknown or undocumented dimensions absent rather than inventing universal non-agency rules;
4. label partially executable/process-only requirements in artifact metadata;
5. golden-test wide-open search, explicit investor-filtered search, eligibility composition, and pricing;
6. only after owner review change `content_class` to `production` and migrate/publish through the normal immutable artifact lifecycle.

Do not treat a real investor overlay as a tenant customization merely because it is non-agency. Production investor content and tenant customization should be distinguishable by `kind`, `owner`, and `content_class`.
