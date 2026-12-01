---
name: agency-rules-curator
description: Ingest agency guideline updates into MPEx as versioned, source-traceable rules content. Use when checking Fannie Mae, Freddie Mac, FHA, VA, or USDA publications, translating agency changes into decisions/matrices/programs/seeds/tests, or reviewing agency rule fidelity.
---

# Agency Rules Curator

Use this skill when a worker agent checks agency publications for updates or translates agency guidance into MPEx rules content. The goal is repeatable agency-faithful curation: every executable behavior lives in versioned rules data, every material rule carries provenance, and every change is backed by golden scenarios.

## Non-negotiable boundaries

- **No PII.** Inputs and persisted artifacts carry loan/scenario attributes only. Never introduce names, SSNs, addresses, account numbers, loan numbers, or borrower identifiers.
- **No agency-specific outcomes in Rust.** Rust may transport, validate, document, and expose input facts. Eligibility/pricing outcomes belong in decisions, matrices, programs/overlays, seeds, publications, and tests.
- **Immutable artifacts.** Never update published rows. Author draft replacements, publish a new point-in-time resolution, and use `asOf` for history.
- **Additive inputs only.** Canonical input fields are optional and backwards compatible. If a rule needs a missing fact, extend the input contract in a separate deliberate change instead of hiding a derivation or overloading an unrelated field.
- **No hidden clocks.** Evaluation must remain a pure function of request plus resolved revision. Do not write rule expressions that consult the current date. Represent effective-date-dependent behavior through publication timing, explicit input facts, or distinctly versioned artifacts.
- **Process-only requirements are metadata.** If MPEx cannot evaluate a requirement from PII-free inputs, do not fake it. Record it as process-only metadata with a source citation.
- **Unknown facts pass through.** Do not reject forward-compatible extension strings/fields unless the canonical contract intentionally uses a finite enum.

## Source inventory

Local PDFs are reference copies, not proof that the content is current. Always compare them with the agency's official publication channel during periodic checks.

| Agency | Local reference copy | Version evidence in the copy | Authoritative source to check |
| --- | --- | --- | --- |
| Fannie Mae | `docs/fannie-mae-selling-guide-2026-11-04.pdf` | Selling Guide published November 4, 2026 | Fannie Mae Selling Guide and Selling Guide announcements/letters |
| Freddie Mac | `docs/freddie-mac-seller-servicer-guide-2026-11-04.pdf` | Guide current as of Bulletin 2026-15, published November 4, 2026; chapter footers can be older | Freddie Mac Single-Family Seller/Servicer Guide, Guide Bulletins, and AllRegs official text |
| FHA | `docs/fha-single-family-housing-policy-handbook-4000-1-2026-08-12.pdf` | Handbook 4000.1 transmittal issued August 12, 2026; effective dates vary by section | HUD Handbook 4000.1, Mortgagee Letters, and transmittal pages |
| VA | no local copy yet | Acquire the current VA Pamphlet 26-7 before Phase 5 work | VA Pamphlet 26-7 and VA circulars/lender updates |
| USDA | no local copy yet | Acquire the current HB-1-3555 before Phase 6 work | USDA Rural Development HB-1-3555 and procedure notices |

When adding or replacing a reference PDF, use a descriptive filename that includes agency, document, and publication date. Public PDFs may be committed when repository size is acceptable; do not degrade readability just to save space.

## Periodic update workflow

1. **Establish the baseline.** Identify the document version currently represented in rules content: agency, document, publication/bulletin/transmittal date, sections, effective dates, and last-reviewed date. If Phase 8 traceability artifacts do not exist yet, reconstruct the baseline from artifact metadata, seeds, tests, and git history.
2. **Check only authoritative channels.** Use the agency's official guide/handbook/pamphlet plus bulletins, announcements, mortgagee letters, circulars, or procedure notices. Do not rely on secondary summaries except as a discovery hint; confirm every requirement in the primary text.
3. **Extract deltas precisely.** Capture exact section numbers, quoted requirement language or close paraphrase, publication date, effective date, and whether the change is new, revised, removed, or clarified. Preserve agency terminology in the notes even when mapping to canonical inputs.
4. **Classify each delta before editing:**
   - `executable-eligibility` — can be decided from canonical PII-free inputs.
   - `executable-pricing` — affects LLPAs, fees, rates, or price adjustments.
   - `process-only` — operational, documentation, appraisal, servicing, or compliance work outside the evaluable model.
   - `input-gap` — executable in principle, but the canonical input contract lacks the fact.
   - `data-gap` — requires external reference data such as county limits, geocoding, or residual-income tables.
   - `no-impact` — does not affect MPEx eligibility/pricing/rules content.
5. **Write an impact note first.** For anything other than `no-impact`, record affected artifact keys, programs, products, tests, and required input/data work before editing. This can be a Linear comment or PR description section; do not silently jump from PDF reading to rule edits.
6. **Implement in small batches.** One agency bulletin or coherent requirement group per commit/PR slice where practical. Follow the MPEx branch and Linear workflow in `AGENTS.md`.
7. **Report coverage.** End every periodic run with the report template below, even when no update was found.

## Translating requirements into MPEx artifacts

Use the existing compositional architecture instead of copying monolithic logic:

- **Shared base decisions** (`eligibility.base.<group>`) own agency/product-group constraints shared by multiple products.
- **Thin product decisions** (`eligibility.<PRODUCT_CODE>`) contain only genuinely product-specific constraints, such as ARM fixed-period identity. They may be absent when the base is sufficient.
- **Program specs** (`programs`) represent named agency programs/features and overlays: attachment, `appliesTo`, eligibility suppress/relax/additional rules, pricing matrix declarations, and metadata.
- **Matrix specs** (`llpa.*`) represent pricing/fee adjustments. Keep pricing out of eligibility decisions unless the agency requirement is itself eligibility-dispositive.
- **Runtime curation uses the rule APIs.** A worker operating against a running MPEx environment must create/edit drafts, validate, publish, and promote through the admin/rule API surface so validation, audit attribution, publication semantics, cache invalidation, and environment lanes all apply. Never mutate a running environment with ad hoc SQL.
- **Seeds/migrations are the only direct-datastore path.** Repo-reviewed bootstrap or regression catalog content may use the append-only seed/migration style used by the repo. Draft rows may be idempotently upserted for seed repeatability; published rows stay immutable. Treat seed SQL as source-controlled content for fresh/reset environments, not as the worker's live-update mechanism.
- **Rust changes** are limited to contract transport/validation, pipeline mechanics, API shape, tests, and documentation. A red flag is any Rust condition resembling `if agency == ...` or encoding an agency eligibility outcome.

### Decision-table shape

Eligibility decisions should expose every fail rule represented by a matched table row, without adding extra evaluation passes. Zen's current `first` hit policy plus `reasons[]` collect outputs gathers all matching fail rows it evaluates; if a future engine limitation prevents that, first-failure output is acceptable and must be documented:

- Use fail-condition rows writing structured objects to `reasons[]`.
- Use the established collect pattern and final verdict expressions:
  - `eligible = len(reasons ?? []) == 0`
  - `reasons = reasons ?? []`
- Reason objects are `{id, message, source}`.
  - `id`: stable lowercase dot-namespace, e.g. `ltv.max`, `fico.min`, `term.bucket`.
  - `source`: `base`, `product`, or `program:<code>`; pipeline errors use `system`.
- Keep reason ids stable across products when the underlying rule concept is the same so overlays can suppress/relax them intentionally.
- When testing API responses, pass `includeIneligible: true` if the test needs the complete ineligible bucket. Omitted currently preserves the legacy full-bucket behavior; `false` shapes an eligible-only response.

### Program overlay shape

Use program specs for agency named programs and tenant/investor customization layered above baselines. Do not copy the whole agency baseline into each program. Prefer:

- `appliesTo` for loan type, amortization, and agency scope.
- `attachment.mode` and `autoWhen` for attach behavior.
- `eligibility.suppressReasons` only when the program truly removes a base failure.
- `eligibility.relax` when the same reason id remains but its threshold/message changes.
- `eligibility.additionalRules` for program-specific extra constraints.
- `pricing.suppressGroups` and `pricing.matrices` for pricing deltas.
- `metadata.processOnly` for non-executable obligations.

## Canonical input mapping

Use canonical input paths from `docs/loan-model.md` and `src/domain/loan.rs`. Do not invent ad hoc aliases when a canonical fact exists.

| Agency terminology / fact | Canonical input path |
| --- | --- |
| Representative credit score | `borrower.creditScore` |
| FHA minimum decision credit score (MDCS) | `borrower.minimumDecisionCreditScore` |
| Credit model | `borrower.creditModel` |
| Credit score source/collateral method | `borrower.creditScoreSource` |
| DU underwriting path | `underwriting.path = 'du'` |
| LPA underwriting path | `underwriting.path = 'lpa'` |
| Manual underwriting | `underwriting.path = 'manual'` |
| Streamline/non-credit-qualifying path | `underwriting.path = 'streamline'` |
| AUS recommendation | `underwriting.ausRecommendation` |
| Identity of interest | `underwriting.identityOfInterest` |
| Tenant/landlord relationship | `underwriting.tenantLandlordRelationship` |
| LTV | `loan.ltv` |
| CLTV | `loan.cltv` |
| FNMA HCLTV / Freddie HTLTV | `loan.hcltv` |
| TLTV | `loan.tltv` |
| Housing-expense ratio | `loan.housingExpenseRatio` |
| Total DTI | `loan.totalDti` (`loan.dti` is the legacy alias) |
| Residual income | `loan.residualIncome` |
| Temporary buydown | `transaction.temporaryBuydown.*` |
| Renovation cost/type | `transaction.renovationCost`, `transaction.renovationType` |
| Energy-improvement cost | `transaction.energyImprovementCost` |
| Refinance benefit inputs | `transaction.refinanceBenefit.*` |
| Existing-loan agency/type | `existingLoan.agency`, `existingLoan.type` |
| Seasoning | `existingLoan.monthsSeasoned` |
| Payment history | `existingLoan.paymentHistory.*` |
| Current/proposed payment | `existingLoan.currentPayment`, `existingLoan.proposedPayment` |
| Household income | `borrower.householdIncome` |
| First-time buyer | `borrower.firstTimeBuyer` |
| Homeownership education | `borrower.homeownershipEducationComplete` |
| Housing counseling | `borrower.housingCounselingComplete` |
| VA entitlement/COE/funding-fee facts | `borrower.va.*` |
| Rural eligibility | `property.ruralEligible` |
| Condo/project approval | `property.projectApprovalStatus`, `property.projectApprovalSource` |
| Manufactured-home class | `property.manufacturedHomeClass` |
| ADU count | `property.aduCount` |
| Leasehold | `property.leasehold` |
| Disaster-area facts | `property.declaredDisasterArea`, `property.disasterType` |

If a requirement needs a fact missing from this table, stop and classify it as `input-gap`. Do not smuggle it into an unrelated field, derive it silently, or encode it as a constant when it is scenario-specific.

## Agency-specific interpretation cautions

- **Fannie Mae:** use DU terminology and Fannie occupancy/unit/purpose matrices. HCLTV maps to canonical `loan.hcltv`. HomeReady, RefiNow, high-balance, renovation, energy, manufactured-housing, and temporary-buydown behavior belongs in program overlays above the FNMA base.
- **Freddie Mac:** do not copy FNMA tables. Use LPA/manual terminology and Freddie's LTV/TLTV/HTLTV vocabulary in source notes. HTLTV maps to canonical `loan.hcltv`; TLTV maps to `loan.tltv`. HomePossible, HomeOne, RefiPossible, CHOICERenovation, CHOICEHome, GreenCHOICE, and super-conforming behavior belongs in FHLMC-scoped overlays.
- **FHA:** MDCS is `borrower.minimumDecisionCreditScore`, not representative score. Identity-of-interest and tenant/landlord facts are inputs. Streamline and refinance-benefit behavior must use explicit input facts. County-limit dependence is a data gap unless supplied as input/reference data.
- **VA:** do not invent a VA minimum credit score. Residual income is an input until derived-input automation exists. Treat the 41% DTI benchmark faithfully rather than as a universal hard cap. COE/entitlement/funding-fee facts come from `borrower.va.*`; IRRRL seasoning/payment/benefit facts come from `existingLoan.*` and `transaction.refinanceBenefit.*`.
- **USDA:** rural eligibility and household income are inputs until geocoding/income-limit automation exists. Guarantee/annual-fee treatment is pricing content, not a Rust branch.

## Source traceability metadata

Every new or materially updated substantive rule artifact should carry metadata in the closest artifact spec or seed comment. Use this shape unless the repo later adopts a stricter schema:

```json
{
  "metadata": {
    "source": {
      "agency": "fnma",
      "document": "Selling Guide",
      "published": "2026-11-04",
      "section": "B2-3-04",
      "effective": "2026-11-04",
      "url": "<official source URL used>",
      "accessed": "<ISO date>"
    },
    "ruleStatus": "executable",
    "processOnly": [
      "exact operational requirement that cannot be evaluated"
    ],
    "lastReviewed": "<ISO date>"
  }
}
```

For decision tables without a natural metadata object, put the citation in the seed comment immediately adjacent to the artifact and mirror it in the phase documentation/test catalog. Do not omit provenance just because the artifact format lacks a first-class metadata field.

## Golden coverage expectations

Every agency rule change needs golden scenarios. At minimum:

1. A passing scenario just inside the boundary.
2. A failing scenario just outside the boundary.
3. For multi-rule products, an assertion that all applicable fail reason ids the current Zen table semantics collect are present in stable order. Zen's `reasons[]` collect outputs may collect multiple matching rows even when the table hit policy is `first`; do not add a second evaluation pass just to force more failures.
4. Program/overlay scenarios proving baseline-only, overlay-attached, and not-applicable wrong-agency behavior.
5. Pricing scenarios for fee/LLPA/guarantee-fee changes, including matrix priority or suppression behavior when relevant.
6. Regression proof that no agency outcome moved into Rust (code review plus focused tests; no special test framework required).

Use realistic PII-free inputs. `tests/fixtures/canonical_agency_loan.json` is a maximal schema fixture, not a scenario template; copy only the fields relevant to the rule under test.

## Verification before handoff

Run the repo-required checks from `AGENTS.md`:

```bash
cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test
cd clients/web && npm run lint && npm run typecheck && npm test -- --ci && npm run build
```

For user-facing changes, capture Playwright screenshots. For rule-content changes, include evaluation JSON excerpts showing the golden reason ids and, where applicable, pricing waterfall entries. Post proof on the Linear phase ticket and wait for explicit user approval before merge.

## Periodic worker report template

```markdown
## Agency update check — <agency> — <date>

- Baseline document/version: <document, publication/bulletin/transmittal date>
- Authoritative channel checked: <official channel and URL>
- Updates found: <none | bulletin/letter/transmittal ids>
- Effective dates: <dates or none>
- Impact classification:
  - executable-eligibility: <count/list>
  - executable-pricing: <count/list>
  - process-only: <count/list>
  - input-gap: <count/list>
  - data-gap: <count/list>
  - no-impact: <count/list>
- Artifacts changed: <decision/program/matrix/seed keys>
- Golden tests added/updated: <test names/scenarios>
- Source metadata updated: <yes/no/details>
- Verification: <commands/results/CI link>
- Follow-up tickets needed: <input gaps, data gaps, process automation>
```

If no update is found, still record the checked version/channel/date so the next worker has a baseline.
