# Activation Gate Extension Plan (MPE-420 follow-up, item 1)

Context: PR #113 (phase 8) landed `activation.agencies` on matrix specs. Matrices
whose gate does not match the priced product are waterfall-inactive without engine
eval (`src/pricing/pipeline.rs` eval_matrix, gate inserted before `engine.evaluate_serialized`).
This plan extends the gate to more dimensions. Data-only + one match function; no agency
outcomes in Rust.

## Scope

1. **Gate dimensions** — extend the `activation` object in matrix specs:
   - `agencies`: existing (done)
   - `purposes`: e.g. `["purchase","rateTermRefi"]` — skip cash-out grids on purchase and vice versa
   - `amortization`: `["fixed"]` / `["arm"]`
   - `loanTypes`: e.g. `["fha"]` for UFMIP, `["va"]` funding fee, `["usda"]` guarantee fee
   Gate semantics: AND across dimensions; within a dimension, product must match one listed value.
   Absent dimension = no constraint (backwards compatible).

2. **Implementation points** (small):
   - `src/rules/snapshot.rs`: parse `activation.purposes/amortization/loanTypes` into
     `MatrixMeta` alongside `activation_agencies` (same serde pattern).
   - `src/pricing/pipeline.rs` eval_matrix: replace the agencies-only check with a
     `gate_matches(meta, ctx)` helper reading `ctx.product.agency`, `ctx.product.amortization`
     (verify exact injected keys via `inject_product` in `src/pricing/mod.rs`), and
     `ctx.loan.purpose` / product loanType. Inactive line shape unchanged.
   - IMPORTANT: verify which facts `inject_product` actually provides (agency, amortization,
     loanType?) before relying on them; purpose comes from `loan.purpose` in the loan facts.
   - Unit-test the match helper in `src/pricing/pipeline.rs` tests or matrix tests.

3. **Seed tagging**:
   - `seed/011_fhlmc_pricing.sql`: creditLtv.purchase -> purposes [purchase];
     creditLtv.noCashOut -> [rateTermRefi]; creditLtv.cashOut -> [cashOutRefi];
     features.standard -> [purchase, rateTermRefi]; features.cashOut -> [cashOutRefi];
     feature.manufacturedHome / superConforming / credits: purposes n/a (all).
   - `seed/010_fnma_pricing.sql`: same pattern (creditLtv.rateTerm is FNMA's name for no-cash-out).
   - `seed/001_demo.sql` or gov seeds: tag `llpa.fha.ufmip` loanTypes [fha],
     `llpa.va.fundingFee` [va], `llpa.usda.guaranteeFee` [usda] — find their files first
     (may be 001_demo.sql or gov-specific seeds).
   - NOTE: gate dims describe where the matrix CAN apply, not eligibility — never gate on
     facts inside rows (creditScore/LTV/cells).

4. **Verification**:
   - `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test` all green
   - benchmark: `cargo test --test pricing warm_path -- --nocapture` — record eval p95 before/after
     in the PR proof; expect meaningful drop from 12.8ms median as half the grids skip per eval
   - agency_catalog waterfall tests must stay green (gated matrices still appear as `inactive`)
   - IMPORTANT: local dev DB may be polluted by interrupted benchmark runs
     (`matrix.p4bench.shared` etc.) — delete those rows before trusting local test results;
     CI uses a fresh database.

5. **PR/CI/proof flow**: commit on `MPE-420-phase-8-fhlmc-pricing`, push, CI green,
   post proof on MPE-420 (including before/after benchmark numbers), wait for user merge approval.
   The phase-8 PR #113 is already open — this work rides on it.

## Out of scope (filed as MPE-XXX perf ticket)
- Intra-product matrix parallelism
- v2 search variant-eval memoization
- Decision-graph fusion / waterfall verbosity knob
