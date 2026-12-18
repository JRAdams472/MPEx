# MPEx

**MPEx** (Mortgage Pricing & Eligibility eXchange) is a centralized system for managing
mortgage product eligibility and pricing. Rules are metadata-driven and executed by the
[GoRules Zen Engine](https://gorules.io) (`zen-engine`, Rust) against a PII-free loan model.

## What it does

- **Eligibility rules** filter which products a loan scenario qualifies for. Shared base
  decisions (`eligibility.base.<group>`) carry each product group's fail conditions, including
  agency-specific term buckets keyed by the product's `termMonths` anchor; per-product
  decisions stay thin or absent (ARM fixed-period rules, for example). The pipeline composes
  both layers into one verdict — evaluation still runs in parallel across the catalog.
- **Pricing rules** execute in a single pass: base price from the product's rate sheet, then
  price-adjustment matrices apply on top — all products priced in parallel in one request.
  Matrix economics distinguish signed price points from structured fixed-dollar, upfront,
  financed, recurring, insurance/fee, credit, and buydown-subsidy components; non-price
  components surface in `costComponents[]` with payer/timing/provenance instead of being
  dimensionally forced into `price`.
- **Adjustment matrices** are edited excel-style: each row and column is a ZEN expression,
  and each cell is the adjustment that applies when both its row and column rules are true.
  Matrices compile to Zen decision tables at publish time. Single-cell ops edits are also
  exposed as `PATCH /api/matrices/{key}/cells` (and symmetrically
  `PATCH /api/rate-sheets/{key}/cells`) — sparse, draft-only, pricer-gated.
- **Rate sheets** are per-product base-curve grids (note-rate rows × lock-term columns → price)
  tied to a **publication** stamped with a publish date/time — so historic pricing can be
  re-run by passing an `asOf` timestamp. `products.termMonths` is a bucket anchor, not an
  exact-term constraint: in-bucket terms share the curve and exact-term deltas (20/25yr off
  the 30yr curve) price through term-adjustment matrices keyed on `loan.termMonths`.
- **Daily rate index**: admins can load today's index rates from MND's Daily Mortgage Rate
  Index. Products mapped to an index label take that rate directly; derived products use a
  base rate + per-product adjustment. Term bucketing does not change those labels or import
  math — bucket anchors share the same index curves and term LLPAs apply downstream. Imports
  preview ladder dimensions and margins first, then write full market-anchored rate × lock-term
  ladder drafts and stamp a rate-sheets-only publication. Generated sheets keep their pure curve
  plus sparse manual cell-edit deltas; edits that survive the next ladder's rate window are
  re-applied, and edits that fall out are dropped with audit provenance. Because MPEx is
  sample/test data, boot also runs an idempotent MPE-408 backfill that expands old
  import-linked one-cell-at-par sheets into the same full ladder shape so historic `asOf`
  pricing exercises realistic grids; manual and unrelated non-import artifacts are not
  candidates.
  Lender margin is configured globally in `/settings` (`GET`/`PUT
  /api/admin/pricing-settings`) and overridden per product
  (`PUT /api/admin/products/{code}/margin`); at the baseline lock term the par
  anchor prices at `100 − margin` before LLPAs. A daily scheduler can run the same import
  (`RATE_INDEX_DAILY_AT`).
- **Program/feature and investor overlays** are spec artifacts. Shopper programs
  (HomeReady, High Balance…) attach manually (`scenario.programs[]`) or automatically
  (`autoWhen` expressions, e.g. amount over the conforming limit resolved from the
  `limits.conforming` matrix). Investor execution overlays (`kind: "investor"`) resolve
  automatically from product investor metadata, compose after shopper programs, and never
  become shopping variants. Overlays waive eligibility reasons with relaxation re-checks,
  add overlay-specific rules, suppress LLPA exclusion groups, and activate overlay-scoped
  matrices — all with waterfall/verdict provenance (`program:<code>`/`investor:<code>`,
  structured `activatedBy`, and separate row-level `programs`/`investorOverlays`). The
  `/programs` admin surface authors every section as structured form controls, and the
  sandbox renders attachment and execution-layer provenance.
  Products carry an agency dimension (`fnma`, `fhlmc`, `gnma-fha`, `gnma-va`,
  `gnma-usda`, `non-agency`) so same-loan overlays filter to their agency curves;
  the seed catalog includes representative FNMA/FHLMC fixed+ARM curves, government
  FHA/VA/USDA curves, and agency program overlays. Seeds 004-008 implement the
  agency-faithful baseline as versioned rules content with source traceability,
  explicit process-only metadata, and documented input/data gaps; seed 009 adds
  a synthetic tenant-overlay catalog. See `docs/agency-rules-matrix.md`.
- **Value overrides** patch one scalar leaf inside any artifact — a decision graph node, a
  matrix or rate-sheet cell, a program spec value, an expression body — via JSON Pointer, without republishing the
  whole artifact. They resolve through the same draft→publish→promote pipeline and `asOf`
  history as everything else.
- **All rules are editable in the web UI**: embedded GoRules JDM editor for decision graphs
  with a Simple (business) table mode for single-table decisions, plus purpose-built matrix
  and rate-sheet grid editors.
- **Idempotent evaluation**: `POST /api/evaluate/eligibility` and `POST /api/evaluate/pricing`
  take the full loan model in the request body and need no external data beyond the resolved
  publication snapshot. Eligibility returns eligible products plus the complete ineligible
  reason bucket by default; `includeIneligible: false` shapes an eligible-only response.
  `POST /api/evaluate/product-search` is the versioned multi-agency shopping and
  LOS-orchestration contract: it separates common facts, constraints, catalog product
  dimensions, and per-path underwriting assumptions, expands product/program/path variants,
  and can price every eligible or conditional variant inline with the exact context that
  eligibility evaluated (`docs/product-search-api.md`). Shopping responses carry compact
  provenance, cost-component economics, exact row dimensions/drill-down keys, and
  optional deterministic best-execution reduction; explicit audit responses retain
  server-computed groups and full evidence for filtering by agency, investor, loan type,
  product family, amortization, exact term, program,
  execution path, strictness, and eligibility state. Wide-open search scans the realistic
  `live` catalog lane; legacy/demo regression fixtures stay in the explicit additive `test`
  lane so they cannot masquerade as sellable inventory.
- **Environment lanes**: artifacts and publications carry `env` (`dev`/`qa`/`uat`/`prod`).
  Drafts and publishes stay in `dev`; `POST /api/admin/promotions` copies changed artifacts
  one lane forward (`dev→qa→uat→prod`, audited, atomic). Eval requests select a lane with
  `env` (default `dev`), and `role_grants.envs` can restrict which lanes a principal may
  evaluate.

## Stack

| Layer | Technology |
|---|---|
| API | Rust, axum, sqlx, `zen-engine` v2 |
| DB | PostgreSQL (JSONB artifacts, sqlx migrations) |
| Web | Next.js (App Router), TypeScript, MUI + Emotion, React Query |
| Rule editing | `@gorules/jdm-editor` (embedded decision-graph editor) |
| Dev/deploy | Docker Compose |

## Getting started

```bash
cp .env.example .env             # then fill in the secret values (see docs/security.md)
docker compose up --build        # db + api + web
# or, API only (hot reload):
docker compose up db -d
cargo run
```

Compose interpolates secrets from `.env` and refuses to start without them;
`.env` is gitignored — never commit it.

Web UI: http://localhost:3000 · API: http://localhost:8080 (`/healthz`, `/api/health`).

For the synthetic VPS portfolio deployment, use the separate production shape in
`docker-compose.prod.yml`: either the optional Caddy profile is the only
published ingress or `web`/`dex` attach to an operator-managed shared proxy
network; Postgres/API stay on the private container network, one-shot seeding
excludes development principals, and steady-state services do not reseed.
Operator setup and firewall validation live in `docs/vps-production-deployment.md`.

## Security

- **AuthN/Z**: every `/api/*` route (except health) requires an OIDC bearer
  token validated against the issuer's JWKS with an algorithm allowlist.
  Roles — `viewer`, `pricer`, `admin`, `auditor`, `service` — resolve per
  request from `role_grants` (typed `sub`/`email`/`aud` subjects). Dev runs Dex in
  compose; humans log in via the web app's auth-code+PKCE BFF (tokens sealed
  in an httpOnly session cookie), services use client-credentials
  (`mpex-svc`, `mpex-ci`). Admins manage grants in the web UI at
  `/grants` (or via `GET`/`PUT /api/admin/grants` and
  `DELETE /api/admin/grants/{id}`) —
  audited, with self-revoke and last-admin lockout guards. A grant may list
  `envs` to restrict which environment lanes the principal can evaluate
  (`NULL` = all lanes).
- **Audit**: sensitive mutations and authenticated 403 denials append
  hash-chained `audit_events` rows inside the mutation's transaction —
  tamper-evident and append-only at the storage layer. Admins and auditors
  read it via `GET /api/audit` (or the `/audit` page — filters, detail
  expander, chain verification) and re-verify the chain via
  `GET /api/audit/verify` (incremental from a verified watermark;
  `?full=true` walks everything).
- **Product catalog management**: admins create and edit products in the
  `/products` screens (`POST`/`PUT /api/admin/products*`) — identity, product
  shape, execution binding (agency/investor/base decision/rate sheet),
  release disposition, and schema-v1 catalog prevalidation, validated
  server-side with field-level errors and hash-chain audited
  (`product.create`/`update`/`deactivate`). Products are mutable catalog
  state rather than immutable artifacts; edits apply to the next evaluation
  request with no reseed or restart, and deactivation — never deletion —
  hides a product from search while preserving its history.
- **Rate-index import**: `POST /api/admin/rate-index/preview` and
  `/import` fetch the MND daily index server-side (configurable via
  `RATE_INDEX_URL`), write full market-anchored ladder sheets, and stamp a
  rate-sheets-scoped publication — atomic on any fetch/parse failure, and
  unrelated drafts are never swept into the import's publication. Product
  rate sources are managed via `PUT /api/admin/products/{code}/rate-config`
  (`mndLabel` base | `baseProductCode` + `rateAdjustment` derived | manual);
  margins are managed globally via `GET`/`PUT /api/admin/pricing-settings`
  and per product via `PUT /api/admin/products/{code}/margin`. Sparse manual
  cell edits use `PATCH /api/rate-sheets/{key}/cells` and are preserved as
  deltas across regeneration while their rate remains in the shifted ladder.
  `GET /api/rate-index` (viewer+) lists the index labels and import
  provenance. `RATE_INDEX_DAILY_AT=HH:MM` enables a daily scheduled import
  audited under the `rate-index-scheduler` actor.
- **Investor catalogs**: non-agency products can carry an open-vocabulary
  `investor` plus an optional shared `rateSheetKey`. `GET /api/investors`
  exposes registry ownership/content classification; representative Harborview
  jumbo content is explicitly synthetic representative data, not universal
  non-agency guidance (see `docs/investor-catalog-framework.md`).
- **PII guard**: `/api/evaluate/*` loan payloads are recursively scanned
  before parsing — denylisted field names and SSN/email value shapes are
  rejected 400 with the JSON path only.
- **Edge**: per-IP rate limits (global + tighter mutation tier → 429 +
  `Retry-After`), 2 MiB body cap, bounded artifact keys/labels/spec sizes,
  allowlist CORS, and a `nosniff`/`DENY`/`no-referrer`/CSP/Permissions-Policy
  header baseline on API and web responses.
- **CI guards**: gitleaks secret scan, `cargo audit` (RUSTSEC), a
  filtered `npm audit` gate (high/critical in prod deps, minus documented
  exceptions in `clients/web/npm-audit-exceptions.json`), and a SonarQube
  Community scan + quality gate (ephemeral per-run instance; sources/
  suppressions in `sonar-project.properties`) run on every PR.
- Secrets, TLS termination, OIDC env, Seq ingest auth, and rotation:
  `docs/security.md`.

## Observability

`docker compose up` also starts **Seq** (logs, http://localhost:5341) and
**Jaeger** (traces, http://localhost:16686). The API ships both over OTLP when
the env flags are set — compose wires them for you:

| Var | Effect |
|---|---|
| `OTEL_EXPORTER_OTLP_ENDPOINT` | Trace spans → OTLP/gRPC (compose: `http://jaeger:4317`) |
| `SEQ_URL` | `tracing` events → OTLP logs — full `v1/logs` path (compose: `http://seq/ingest/otlp/v1/logs`) |
| `SEQ_API_KEY` | `x-seq-apikey` header — required by the Seq container's ingest auth |
| `OTEL_SERVICE_NAME` | Resource `service.name` (default `mpex-api`) |

Unset = stdout JSON only (`docker logs mpex-api-1` keeps working either way).
Traces cover request handling (TraceLayer), `snapshot.resolve`/`build` per
revision, `eval.eligibility`/`eval.pricing` fanning out to per-product
`eval.decision`/`eval.product`/`eval.matrix` spans on the eval threads, and
`publish.transaction` with stamped-key counts.

## Verification

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd clients/web && npm run lint && npm run typecheck && npm test -- --ci && npm run build

# e2e (Playwright): needs the dev stack up and seeded —
#   docker compose up db -d && RUN_SEED=1 cargo run   (or docker compose up api)
cd clients/web && npm run e2e    # specs in e2e/, auto-starts `next dev`
```

## Layout

- `src/` — Rust binary (`api/`, `domain/`, `rules/`, `pricing/`)
- `migrations/` — sqlx migrations
- `clients/web/` — Next.js admin app
- `seed/` — lane-tagged demo/platform fixtures plus versioned agency baseline rules content
- `deploy/` — production ingress/proxy configuration and deployment rendering scripts
- `docs/` — loan model schema, product-search API/performance docs, agency rules/input/golden-scenario catalogs, tenant customization, VPS deployment, architecture notes

## Status

All planned phases are in: loan model + eligibility spine, rules persistence and
publications, adjustment matrices, rate sheets and pricing, the admin/rule-editing UI,
agency and representative-investor catalogs, derived input preparation, and final
LOS-style product-search orchestration. The pricer sandbox (`/sandbox`) now includes both
the selected-product eligibility/pricing workflow and a wide-open product-search panel:
strictness selection, compact shopping rows by default, explicit full-audit and trace
opt-ins, result filtering/grouping, on-demand exact-row audit drill-down, assumptions and
required-input evidence, inline pricing, cost-component detail, and optional best-execution
reduction.
Representative benchmark methodology and artifacts live in
`docs/product-search-performance.md`, including the scaling-megaplan before/after
evidence (408 wide-open rows collapse to 63 shared rule invocations on 32 bounded
runtimes; canonical wide-open shopping is ~72 ms / ~170 KB in release-build
measurements) and marginal-cost proof for adding investor executions, program
variants, and impossible rows; determinism/concurrency coverage remains in
`tests/hardening.rs` and product-search integration coverage in `tests/product_search.rs`.

`POST /api/publications` atomically publishes changed drafts under a named
publication; `POST /api/admin/promotions` advances them through
`dev→qa→uat→prod` lanes; `asOf` resolves point-in-time snapshots; matrix
specs compile to Zen decision tables; `POST /api/evaluate/pricing` returns
per-rate pricing lines with a component-aware waterfall per line. See
`docs/rules-versioning.md`.
See Linear team **MPE** for the phased plan.
