# Rules versioning & publications

MPEx stores rule artifacts (decisions, expressions, matrices, rate sheets,
overrides, programs) as **append-only rows keyed `(key, status, published_at)`**.
Nothing published is ever updated — history accumulates and `asOf` resolves a
point-in-time view over it.

## Lifecycle

```
 PUT /api/{decisions,expressions,matrices,rate-sheets,overrides,programs}/{key}
                                           →  mutable draft (one per key, dev lane)
 POST /api/publications                   →  atomic publish of every *changed* draft
 POST /api/admin/promotions               →  copy changed artifacts one lane forward
 GET  ...?asOf=<rfc3339>                  →  published snapshot at a timestamp
```

- **Drafts** are the working state — one mutable row per key, freely
  upsertable/deletable. Drafts never appear in `asOf` resolution.
- **Publish** (`POST /api/publications {label}`) runs in a single transaction:
  insert one `publications` row, copy each draft whose content differs from its
  latest published row into a new immutable `status='published'` row stamped
  with the publication's `published_at` and `publication_id`, commit. Changed
  drafts only — unchanged keys are not re-stored, so history doesn't duplicate
  documents. `409` when nothing changed (no empty publications).
- **`asOf`** resolution is `DISTINCT ON (key) ... WHERE status='published' AND
  published_at <= ts ORDER BY key, published_at DESC` per artifact kind —
  identically for decisions, expressions, and eval snapshots.
- **Snapshot cache** keys on a `(max(updated_at), count)` fingerprint per
  `(revision, env)`; publishing or promoting inserts rows, which bumps the
  fingerprint and invalidates the cached loader with no explicit eviction.

## Seed/release convergence

Seed SQL is source-controlled draft content. Seeds use idempotent draft upserts
so a repeated `RUN_SEED=1` boot converges long-lived dev databases to the same
source bytes as a fresh database. This never updates immutable published rows;
when a published row already exists for a key, operators must publish the seed
change intentionally so history and audit attribution remain explicit.

Production-style one-shot seeding can exclude environment-specific files with
`SEED_EXCLUDE_FILES` (comma-separated exact filenames). The VPS deployment uses
that seam to skip `002_dev_principals.sql`, while `SEED_BOOTSTRAP_GRANTS` adds
operator-specific typed role grants from deployment configuration instead of
committing production principals to seed SQL. `SEED_AND_EXIT=1` makes the API
binary run migrations/seeding as a convergence job and exit; steady-state
services should run without `RUN_SEED`.

For release validation, set `SEED_REQUIRE_PUBLISHED_CONVERGENCE=1` in the seeding
environment. After seeds run, boot fails if any dev draft decision, matrix,
rate sheet, or program differs from the latest published row for the same key —
the stale-published-shadow case that draft-fill otherwise hides. Draft-only
keys are allowed because a first publication is still a normal lifecycle step.
The validation is opt-in because ordinary dev lanes may intentionally carry
unpublished operator edits. Tenant expressions/overrides are customization
content rather than agency seed truth.

## Environment lanes

Every artifact row and publication carries `env ∈ {dev, qa, uat, prod}`
(MPE-153). Lanes are independent append-only histories — resolution is always
scoped to one lane.

- **dev is the working lane.** All drafts live here (PUT handlers never write
  another lane), `POST /api/publications` publishes dev drafts, and
  latest-published resolution fills never-published keys from drafts **only
  in dev** — draft content can never resolve in qa/uat/prod.
- **qa/uat/prod** hold `status='published'` rows only, written exclusively by
  `POST /api/admin/promotions {from, to, label}`: a single transaction that
  copies each source-lane latest-published row whose content differs from the
  target lane's latest into a new immutable row, stamped with the target
  lane and a new publication. Adjacency is enforced — `dev→qa→uat→prod`, no
  skips or reversals (`400`), and an empty delta is a `409` like an empty
  publish. Promotions audit as `promotion.create` and draw the mutation
  rate-limit bucket.
- **Evaluation** takes `env` (omitted = `dev`): `POST /api/evaluate/*`
  `{loan, env?, asOf?}`. `asOf="draft"` always resolves the dev lane. Each
  `role_grants` row may carry `envs TEXT[]` limiting which lanes that
  principal may evaluate; `NULL` (the default, and every pre-existing grant)
  is unrestricted. A principal whose grants permit only some lanes gets `403`
  outside them.

## Endpoints

| Route | Purpose |
|---|---|
| `GET /api/decisions[?asOf=&env=]` | Draft list, or published snapshot at `asOf` |
| `GET /api/decisions/{key}` | `{draft, published, history[]}` |
| `PUT /api/decisions/{key}` | Upsert draft (`{kind, productCode?, jdm}`; JDM validated) |
| `DELETE /api/decisions/{key}` | Delete draft only |
| `GET /api/expressions[?asOf=&env=]` | Draft list, or published snapshot at `asOf` |
| `GET /api/expressions/{key}` | `{draft, published, history[]}` |
| `PUT /api/expressions/{key}` | Upsert draft (`{kind?, description?, expression}`; ZEN compile-checked) |
| `DELETE /api/expressions/{key}` | Delete draft only |
| `GET /api/matrices[?asOf=&env=]` | Draft list, or published snapshot at `asOf` |
| `GET /api/matrices/{key}` | `{draft, published, history[]}` |
| `PUT /api/matrices/{key}` | Upsert draft (`{kind?, productCode?, spec}`; spec validated + compiled to JDM at write) |
| `DELETE /api/matrices/{key}` | Delete draft only |
| `POST /api/simulate/matrix` | `{spec, context}` → `{result, cells[]}` editor preview with per-cell match detail |
| `GET /api/rate-sheets[?asOf=&env=]` | Draft list, or published snapshot at `asOf` |
| `GET /api/rate-sheets/{key}` | `{draft, published, history[]}` (`key` = product code or associated shared sheet key) |
| `PUT /api/rate-sheets/{key}` | Upsert draft (`{spec}`; spec validated) |
| `PATCH /api/rate-sheets/{key}/cells` | Sparse cell edits on generated/manual grids (`{cells}`); generated sheets store deltas off `generated_spec` |
| `DELETE /api/rate-sheets/{key}` | Delete draft only |
| `GET /api/investors` | Investor/tenant catalog registry: kind, owner, content class, and provenance metadata |
| `GET /api/rate-index` | Index labels + rate-index import provenance |
| `POST /api/admin/rate-index/preview` | Resolve current index + product rate sources into ladder preview without writes |
| `POST /api/admin/rate-index/import` | Regenerate ladder drafts, reapply surviving cell overrides, scoped publish |
| `GET /api/admin/pricing-settings` | Global lender margin |
| `PUT /api/admin/pricing-settings` | Set global lender margin (`{lenderMargin}`) |
| `GET /api/products[?asOf=&env=]` | Dev working resolution (draft overlay + lifecycle metadata), or published snapshot at `asOf` |
| `GET /api/products/{code}/versions` | Per-product version trail: draft working copy + published stamps per lane |
| `POST /api/admin/products` | Create product as a dev draft (`{code, ...spec}`; structural validation only) |
| `PUT /api/admin/products/{code}` | Replace the dev draft spec (structural validation; referential integrity enforced at publish) |
| `PUT /api/admin/products/{code}/margin` | Set or clear product lender-margin override (`{margin}`; null inherits global) |
| `PUT /api/admin/products/{code}/rate-config` | Configure product rate source (`mndLabel` base, `baseProductCode` + `rateAdjustment` derived, or manual) |
| `GET /api/programs[?asOf=&env=]` | Draft list, or published snapshot at `asOf` |
| `GET /api/programs/{key}` | `{draft, published, history[]}` |
| `PUT /api/programs/{key}` | Upsert draft (`{spec}`; spec validated — code matches key, ZEN expressions compile) |
| `DELETE /api/programs/{key}` | Delete draft only |
| `GET /api/overrides[?asOf=&env=]` | Draft list, or published snapshot at `asOf` |
| `GET /api/overrides/{key}` | `{draft, published, history[]}` |
| `PUT /api/overrides/{key}` | Upsert draft (`{targetKind, targetKey, valuePath, value, description?}`; target + pointer + patched validity checked) |
| `DELETE /api/overrides/{key}` | Delete draft only |
| `POST /api/evaluate/eligibility` | `{loan, env?, asOf?, trace?, includeIneligible?}` → per-product `eligible`/`reasons` buckets |
| `POST /api/evaluate/product-search` | Versioned multi-agency search: `{version, commonFacts, constraints?, underwriting?, mode?, ...}` → candidate rows + dimension/execution-path groups (see `docs/product-search-api.md`) |
| `POST /api/evaluate/pricing` | `{loan, products[], rate?, lockTermDays?, asOf?, env?, trace?}` → per-rate lines + LLPA waterfall |
| `GET /api/publications` | Publications with artifact counts + `env` |
| `GET /api/publications/{id}` | Publication detail + stamped keys + `env` |
| `POST /api/publications` | `{label}` → atomic dev publish → `201` or `409` |
| `POST /api/admin/promotions` | `{from, to, label}` → adjacent-lane promote → `201`/`400`/`409` |

## Products (MPE-450)

Products are immutable versioned artifacts with the exact lifecycle of every
other artifact kind — before phase 8 they were the one evaluation input that
mutated in place, so historic evaluation could never reproduce what the
catalog looked like at a past instant.

- **`product_versions`** carries `(key, status, env, published_at,
  publication_id, spec)` rows; the full product definition rides in `spec`
  JSONB (camelCase keys matching the search/admin contract: `name`,
  `loanType`, `amortization`, `termMonths`, `exactTermMonths`,
  `armInitialFixedMonths`, `interestOnly`, `agency`, `investor`,
  `executionPaths`, `productFamily`, `eligibilityBase`, `rateSheetKey`,
  `catalogLane`, `active`, `prevalidation`, `armIndex`/`armMargin`/
  `armCapFamily`, `margin`, `mndLabel`, `baseProductCode`, `rateAdjustment`).
  A published row is the byte-complete reproduction of the product at that
  instant — `asOf` evaluation reproduces it exactly.
- **`products`** survives only as an identity registry (`id`, `code`,
  timestamps) so foreign keys (`decisions.product_code`,
  `base_product_code`, seed references) keep a permanent target even for
  products later deactivated. No mutable definition columns remain; nothing
  reads them.
- **Writes are draft-only.** `POST /api/admin/products` and
  `PUT /api/admin/products/{code}` validate structure (enums, term ranges,
  ARM/prevalidation shape) and upsert the dev draft — never a published row.
  The margin and rate-source editors patch the same draft spec.
- **Referential validation runs at publish**, not at write: drafts may be
  incomplete while iterating. `POST /api/publications` validates every
  changed product draft's references (investor exists, eligibility-base
  decision exists, rate sheet key registered, base product exists) and fails
  the entire publication with product-scoped field errors when any reference
  is broken — an invalid product can never become resolvable catalog state.
- **Resolution** mirrors decisions: dev evaluation is the working copy
  (draft overlays latest published per key); `asOf`/non-dev lanes resolve
  strictly published rows. Evaluation paths (search, eligibility, pricing)
  read products only from the resolved snapshot — no live table reads inside
  evaluation — so the fingerprint invalidates exactly once per catalog change
  and lane promotion carries products like any other artifact.
- **Deactivation is versioned**: `active=false` publishes as a spec change.
  Current resolution filters the product out of evaluation; historic `asOf`
  resolution still reproduces the active spec byte-identically. There is no
  hard-delete path.
- The admin list (`GET /api/products`) is the dev working resolution with
  lifecycle metadata (`status`, `hasPublished`, `publishedAt`) beside the
  spec fields; `?asOf=<ts>&env=<lane>` browses published history.
  `GET /api/products/{code}/versions` returns the per-product version trail.

## Programs (MPE-345)

`programs` are program/feature/investor overlay specs — structured configuration,
not JDM graphs. Composition happens in the eval pipeline, so suppression,
relaxation, layering, and provenance are uniform platform semantics rather than
per-product graph logic.

```jsonc
// spec
{
  "code": "homeReady",              // must match the artifact key
  "name": "Fannie Mae HomeReady",
  "kind": "program",                // program | feature | investor
  "appliesTo": {                    // optional attachment filter
    "loanTypes": ["conventional"],  //   matched against loan.type
    "amortization": ["fixed"],      //   matched against the product (it IS the curve)
    "agencies": ["fnma"],           //   matched against products.agency (MPE-364)
    "investors": ["harborview-financial"] // optional open execution-owner scope
  },
  "attachment": {
    "mode": "both",                 // manual | auto | both
    "autoWhen": "borrower.amiRatio <= 80 and loan.purpose == 'purchase'"
                                    // ZEN over loan + limits.conforming; required unless manual
  },
  "eligibility": {
    "suppressReasons": ["ltv.max"], // incoming reason ids waived while attached, subject to layer order
    "relax": [                      // relaxed re-checks: fire only when the relaxed
      {"reasonId": "ltv.max", "when": "loan.ltv > 97",   // threshold still fails;
       "message": "ltv exceeds 97% (HomeReady cap)"}     // provenance, not silent skips
    ],
    "additionalRules": [            // overlay-specific fail conditions
      {"when": "borrower.amiRatio > 80", "reasonId": "ami.max",
       "message": "HomeReady requires AMI ≤ 80%"}
    ]
  },
  "pricing": {
    "suppressGroups": ["ficoLtv"],  // exclusion groups waived: matrices mark
                                    // `suppressed` + layer-aware suppressedBy provenance
    "matrices": ["llpa.homeReady.cap"]  // overlay-scoped matrices, active only attached
  },
  "metadata": {                     // optional descriptive, non-evaluated notes
    "processOnly": ["representative appraisal and documentation waivers"]
  }
}
```

- **Attachment** for program/feature artifacts resolves per request: manual
  (`scenario.programs[]`) when the mode allows, auto (`autoWhen`) otherwise — then
  `appliesTo` filters per product (including agency/investor). Pure function of
  snapshot + loan; outcomes carry `programs[{code, source, layer}]` provenance, and
  the eligibility report carries loan-level `programAttachments[{code, source, reason}]`
  for sandbox preview. `/programs` + `/programs/{code}` author the spec as structured
  form sections (identity/scope, attachment, eligibility deltas, pricing declarations).
- **Investor execution overlays** use `kind: "investor"`. They must be automatic,
  mandatory/alwaysApplied, and explicitly scoped to at least one
  `appliesTo.investors` code. Optional-variant conflict metadata is rejected;
  mutually exclusive investor content must be explicit in `autoWhen` or scope.
  They are never manual scenario requests and never variant-producing shopping
  rows. They resolve from exact product execution metadata and appear separately
  as `investorOverlays`.
- **`limits.conforming`**: the pipeline evaluates the `limits.conforming`
  matrix once per request and injects it into the eval context, so overlay
  expressions (and any decision) can key on it — the High Balance auto-attach
  is `loan.amount > limits.conforming` with no platform constants.
- **Eligibility deltas** apply after base+product composition in deterministic
  layers. Shopper programs compose first: same-layer suppressions union, then
  relax re-checks and additional rules run in key order. Investor overlays compose
  second with the same intra-layer ordering, but their suppressions may waive
  incoming base/product/program reasons for governed variances. An overlay cannot
  suppress a reason emitted by another overlay in its own layer. The verdict
  re-derives from the surviving reasons — the same contract the decisions
  themselves use. Reason provenance is `program:<code>` or `investor:<code>`.
- Programs are override targets (`target_kind: 'program'` patches the spec)
  and ride publish/promote/asOf exactly like every other kind.

## Matrices

`matrices` store a row×column adjustment spec — each row and column is a
standard ZEN rule against the full context; a cell's scalar value applies when
its row AND column rules match. Overlap is legal: every matching cell collects
into `adjustments[]`, combined downstream by `op` (`sum` default | `list` |
`min` | `max`).

```jsonc
// spec
{
  "rows": [{"id": "hi", "expr": "loan.ltv > 80"}],
  "cols": [{"id": "good", "expr": "borrower.creditScore >= 740"}],
  "cells": {"hi:good": 0.25},
  "op": "sum"
}
```

At write time the spec compiles to a decision table: one input column with no
`field` (cells run as standard expressions), each populated cell → a rule
`(<rowExpr>) and (<colExpr>)`, output `adjustments[]` under `first` policy
(engine collect-column semantics — all matches gather while the output stays a
mergeable object). An aggregate node emits `{adjustments, value, op}`. Drafts
and published rows both carry the compiled `jdm`, so previews evaluate exactly
what a publish ships.

## Rate sheets & pricing

`rate_sheets` are per-product data artifacts — `key` is the product code, so a
product has exactly one sheet. The spec is a rate × lock-term price grid:

```jsonc
{
  "rates": [6.5, 6.75],
  "lockTerms": [30, 45],
  "prices": {"6.5:30": 100.0, "6.5:45": 99.75, "6.75:30": 99.5}
}
```

Missing cells mean the combo isn't offered. They version and publish like
every other artifact, but ship no JDM — snapshots resolve their `spec` beside
the decision loader.

Rate-index imports write full market-anchored ladders rather than a single
par row. `generated_spec` is the pure regenerated curve; `spec` is that curve
plus any sparse manual deltas in `rate_sheet_cell_overrides`, so
`PATCH /api/rate-sheets/{key}/cells` can edit individual cells without
flattening the whole artifact. Setting a cell back to its curve price clears
the delta. On the next import, deltas whose rates remain in the shifted
ladder are re-applied; deltas outside it are dropped and recorded in the
import audit detail. Index-generated rows also carry `generatedMeta`
(`parRate`, `margin`, `source`, `adjustment`, `baselineLockTermDays`) so the
UI can explain the sheet exactly as generated even after pricing settings or
product rate sources change. Margin is subtracted from every generated cell:
the exact par anchor prices at `100 − margin` before LLPAs at the baseline
lock term.

#### Legacy importer backfill (MPE-408)

MPEx is sample/test data rather than a production system of record, so boot
runs `rate_index::backfill::backfill_legacy_ladders` after migrations and
seed loading. It deliberately rewrites the pre-ladder importer artifact
shape — exactly one rate, the original 30-day lock term, and one price at
`100.0` — into a full curve-generated ladder while preserving each row's
original `published_at`. That makes historic `asOf` pricing resolve realistic
off-par rates and non-baseline lock terms instead of a single par cell.

The backfill is intentionally narrow and idempotent. Directly import-linked
published rows qualify through `rate_index_imports.publication_id`. Rows
without that link — the mutable draft left behind by an import, or a later
publish/promotion copy — qualify only when their key and anchor rate match an
import-linked legacy/backfilled row, so imported-rate copies backfill while
same-shaped manual test artifacts do not. Products with no rate source stay
manual, and malformed, multi-cell, non-30-day, or non-par-priced single-cell
rows are skipped. Rewritten rows receive `generated_spec` so later boots do
not rewrite them again. Backfilled rows carry `generatedMeta.backfilled:
true` plus `importLinked`/`provenance` details, and the batch writes a
`rate_sheet.legacy_backfill` audit event. Unlike normal artifact history,
this is a sanctioned sample-data repair of published rows — do not copy the
pattern into production artifact maintenance without an explicit
data-migration decision.

`POST /api/evaluate/pricing` prices the listed `products` in parallel:

1. Base price = the product's sheet at (`rate`, `lockTermDays`). With `rate`
   omitted, every offered rate gets a **line**. `lockTermDays` falls back to
   `loan.scenario.lockTermDays`, then the sheet's shortest term.
2. Every `llpa` matrix scoped to the product (`productCode` = the product, or
   NULL = shared) evaluates with `loan.rate` / `loan.scenario.lockTermDays`
   injected — matrix expressions can key on them. Matrices apply in
   **priority order** (spec `priority` 1–1000, default 100 — lower first,
   key tiebreak); priority is pipeline-level metadata and never affects the
   compiled JDM.
3. Legacy price matrices still compute `price = basePrice + Σ price-point
   matrix values`. Matrices with non-price cost-component metadata are
   normalized into `costComponents[]` and are deliberately excluded from
   `adjustmentTotal`/`price`, because dollars, financed fees, recurring fees,
   and subsidies are not price points. Every matrix emits an `adjustments[]`
   waterfall entry in application order (`{matrix, economicsVersion, priority,
   status, value?, rawValue?, transformations?, adjustments, exclusionGroup?,
   suppressedBy?, component?, program?}`). `status` is `applied` (a cell
   matched), `inactive` (nothing matched), `error`, or `suppressed` (waived by
   an attached program through the matrix spec's `exclusionGroup` handle;
   `suppressedBy` carries `program:<code>`).

### Matrix economics semantics (MPE-416)

Matrix artifact semantics are versioned by immutable artifact shape:

- **Version 1 (legacy)** — no `component`, `cap`, or `rounding` metadata. The
  aggregated value is a signed price-point adjustment and participates in
  `adjustmentTotal`/`price` exactly as before.
- **Version 2** — the artifact declares component and/or post-aggregation
  mechanics. The response exposes `economicsVersion: 2`; immutable published
  history still resolves through the normal artifact revision/asOf contract.

`component` classifies the aggregate:

| Field | Values |
| --- | --- |
| `type` | `priceAdjustment`, `fee`, `credit`, `mortgageInsurance`, `fundingFee`, `guaranteeFee`, `buydownSubsidy`, `otherCost` |
| `unit` | `pricePoints`, `fixedDollar`, `percentOfLoanAmount`, `annualPercentOfLoanAmount`, `monthlyPercentOfLoanAmount` |
| `timing` | `price`, `upfront`, `financed`, `recurring` |
| `payer` | `borrower`, `lender`, `seller`, `investor`, `other` (required for non-price components) |
| `recurrence` | `monthly`, `annual`, `other` (required for recurring fixed-dollar amounts; optional context for recurring percent amounts) |
| `basis` | `loanAmount` (default) or `baseLoanAmount`; meaningful only for loan-percent units |
| `paymentEffect` | `none` or `upstreamCalculator`; required for `buydownSubsidy` |

Non-price cells are non-negative magnitudes; direction comes from `type`
(`cost` versus `credit`) rather than sign abuse. An explicit
`priceAdjustment`/`pricePoints`/`price` component preserves legacy signed
price behavior. Matrix row and column expressions evaluate against the full
product-scoped pricing context, so they may key on rate, lock term, product,
agency/investor, execution path (`underwriting.path`), loan facts, and program
attachment inputs; program-scoped matrices activate only through
`pricing.matrices` as before.

Post-aggregation mechanics run in deterministic order: `cap` min/max first,
then `rounding` (`nearest`, `up`, `down`; nearest breaks ties away from zero).
The waterfall records `rawValue` plus generic `transformations[]` entries so a
cap or rounding step is auditable without changing the compiled JDM.

Matrix specs may also carry object-valued `metadata` for source/provenance
notes. Metadata is immutable artifact context, is preserved by the matrix
editor, and is never interpreted by the pricing engine; economics must remain
in executable fields rather than free-text provenance.

`costComponents[]` normalizes each applied matrix with type, direction,
unit, timing, payer/recurrence/basis/payment-effect, amount in the declared
unit, and `amountUsd` when the unit is convertible. Percent-of-loan conversion
uses canonical `loan.amount` unless the artifact declares
`basis: "baseLoanAmount"`, in which case explicit `loan.baseAmount` is the
basis. Annual/monthly percent units describe their stated period; MPEx does not
smuggle them into note-rate or payment calculations. Buydown subsidies use
`paymentEffect: "upstreamCalculator"` when payment scheduling belongs to an
upstream calculator — they are never represented as fake note-rate changes.

Products without a sheet (or an offered rate/term) land in `unpriced[]` with a
reason. Responses memoize on `(snapshot fingerprint, loan, products, rate,
lockTerm, trace)` — evaluation is pure, and a publish bumps the fingerprint so
stale entries never serve.

## Expressions

`expressions` are named reusable ZEN fragments (`kind`: `standard` | `unary`),
versioned exactly like decisions. They're validated at save time
(`zen_expression::compile_{,unary_}expression`) and resolve into the eval
snapshot alongside decisions — each expression is wrapped in a synthetic
single-purpose decision, so rule graphs call it via `decisionNode` on its key:

- `standard` (e.g. `borrower.creditScore >= 740 ? 'prime' : 'near-prime'`) evaluates
  against the full context and emits `{result: <value>}`.
- `unary` (e.g. `<= 80`) is wrapped in a one-rule decision table that
  predicates the caller's `input` field and emits `{result: bool}` — set
  `input` upstream (e.g. an expressionNode `input = loan.ltv`) before the
  decisionNode call.

The sub-decision's `{result}` merges into the passing context, so the next
node reads `result` directly. Keep `expr.*` key namespacing — a collision
with a decision/matrix key skips the expression (logged warn). Snapshot
fingerprints cover `expressions`, so republishing one invalidates cached
snapshots and pricing memos like any other artifact.

Matrix axis expressions can't call `decisionNode` — they're plain ZEN
compiled at save time — so matrices don't reference named expressions
directly; wrap the matrix in a decision graph that evaluates them.

## Overrides

`overrides` (MPE-126) are append-only artifact rows for surgical value
changes — patch one scalar inside a target artifact without republishing the
whole graph or spec. A row carries:

```jsonc
{
  "targetKind": "decision",      // decision | expression | matrix | rate_sheet
  "targetKey": "eligibility.FIXED30",
  "valuePath": "/nodes/2/content/expressions/0/value",  // RFC 6901 JSON Pointer
  "value": "false",              // scalar leaf (string may carry ZEN text)
  "description": "kill switch"
}
```

The pointer addresses the document the snapshot pipeline consumes:

| `targetKind` | Patchable document |
|---|---|
| `decision` | the JDM graph (`decisions.jdm`) |
| `matrix` | the authoring spec (`matrices.spec`) — loader JDM re-derives after patching |
| `rate_sheet` | the sheet spec (`rate_sheets.spec`) |
| `expression` | `{"expression": <text>}` — the stored source text |

Overrides resolve through the same revision/lane pipeline as their targets:
drafts apply to the dev working set, published rows to published/asOf
snapshots, `LatestPublished` fills unpublished keys from dev drafts.
Application is deterministic — overrides sort by key and apply in order
(last wins on pointer collisions), after base resolution and before the
compile pass, so the `(key, content_hash)` compile cache recompiles only the
patched key.

`PUT` validates against the current working set (draft else latest
dev-published): the target must resolve, `valuePath` must be a JSON Pointer
addressing an existing scalar leaf — structural nodes can't be replaced —
and the *patched* document must still be a valid artifact of its kind (JDM
parses, matrix spec compiles, rate-sheet spec validates, expression
compiles). At build time a row whose target or pointer stopped resolving is
skipped with a warn rather than failing the snapshot.

Deleting a draft stops it applying to draft resolution; a published override
stays immutable in history like every artifact — supersede it with a new
draft + publish. Mutations audit as `override.put` / `override.delete`.

## Evaluation revisions

## Eligibility composition (MPE-343)

A product's eligibility verdict composes two decision layers:

1. **Base** — the shared group decision at `products.eligibility_base` (full
   decision key, e.g. `eligibility.base.conventionalFixed`; NULL = no base).
   Carries the group's fail conditions with reason `source: 'base'`.
2. **Product** — `eligibility.<code>`, thin or absent: only genuinely
   product-specific rules (exact term, ARM fixed months) with
   `source: 'product'`.

The pipeline ANDs both `eligible` flags and concatenates reasons base-first
(so reason order matches the pre-restructure monolithic tables). A missing
product decision is tolerated when a base evaluates — thin-or-absent is the
intended shape. A missing base when `eligibility_base` is set is a loud
config error. Traces nest per layer under `{base, product}`.

`POST /api/evaluate/eligibility` accepts `asOf`: omitted = latest published
(with draft fallback for keys never published — dev-lane ergonomics),
`"draft"` = dev drafts only (editor preview), RFC3339 = historic published
snapshot within the request's `env` lane.

Eligibility responses always include the eligible product bucket. The legacy
behavior also includes every ineligible product with its complete collected
fail-reason set; pass `includeIneligible: false` to suppress that bucket for
smaller eligible-only responses. Passing `includeIneligible: true` (or omitting
it) returns both buckets. Eligibility decisions use structured `reasons[]`
collect outputs; under Zen's current first-hit-collect semantics those outputs
collect every matching fail rule the engine evaluates. Do not add extra eval
passes just to force more failures. Overlays may add, relax, or suppress
reasons after the decision result is collected.

## Investor-overlay composition and artifact duplication policy (MPE-448)

Non-agency investor executions share one structural base decision per product
shape (for example `eligibility.base.nonagency.jumbo`) rather than carrying a
full copied decision per investor. Investor-specific behavior lives in
versioned `kind: "investor"` overlay programs that attach automatically from
the product's investor metadata and compose after shopper program overlays,
with `investor:<code>` provenance on affected evidence.

Deliberate artifact boundaries, confirmed in the Phase 6 closeout audit of the
seeded catalog:

- **No full duplicated investor eligibility decisions exist or remain.** The
  non-agency catalog was built shared-base from the start; adding an investor
  execution costs one small overlay artifact, never a copied decision tree.
- **Per-agency base pairs** (`eligibility.base.fnma.fixed/.arm`,
  `eligibility.base.fhlmc.fixed/.arm`, and the government agency bases) are
  deliberately separate artifacts. Fannie Mae and Freddie Mac publish genuinely
  different eligibility rulebooks; merging them into one artifact would couple
  independent agency change management. Runtime cost is already controlled
  without merging: dependency-aware invocation sharing collapses evaluations
  whose static input projections match, even across distinct artifact keys,
  while each artifact keeps independent versioning and provenance.
- **LLPA/pricing matrices keyed per investor** (for example `llpa.hv.*`) are
  execution-economics artifacts, not duplicated eligibility logic, and remain
  per-investor by design because rate-sheet economics are investor-specific
  commitments.

When a future investor genuinely cannot be represented as base-plus-overlay —
for example a structurally different underwriting sequence rather than
tightened or loosened thresholds — prefer a new shared base keyed by that
structural shape over copying an existing investor's full artifact set.
