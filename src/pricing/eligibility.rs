use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use zen_engine::{DecisionEngine, EvaluationSerializedOptions, EvaluationTraceKind};

use crate::error::AppError;
use crate::rules::dependencies::{DecisionDependencyProfile, VOLATILE_PRODUCT_FIELDS};
use crate::rules::loader::Revision;

/// How evaluate endpoints select the decision revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EvalRevision {
    Latest,
    Draft,
    AsOf(chrono::DateTime<chrono::Utc>),
}

impl EvalRevision {
    /// Parses the request `asOf` field: null/omitted -> latest published
    /// (with draft fallback), "draft" -> draft row, RFC3339 -> historic.
    pub fn parse(as_of: Option<&str>) -> Result<Self, AppError> {
        match as_of {
            None => Ok(Self::Latest),
            Some("draft") => Ok(Self::Draft),
            Some(ts) => chrono::DateTime::parse_from_rfc3339(ts)
                .map(|t| Self::AsOf(t.with_timezone(&chrono::Utc)))
                .map_err(|_| {
                    AppError::BadRequest(format!("asOf must be 'draft' or RFC3339, got {ts:?}"))
                }),
        }
    }

    pub fn to_loader_revision(self) -> Revision {
        match self {
            Self::Latest => Revision::LatestPublished,
            Self::Draft => Revision::Draft,
            Self::AsOf(ts) => Revision::AsOf(ts),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRef {
    pub code: String,
    pub name: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityOutcome {
    pub product: ProductRef,
    pub eligible: bool,
    pub reasons: Vec<Value>,
    /// Shopper program overlays attached for this product, with attachment
    /// provenance (manual = requested, auto/variant/mandatory per composition).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub programs: Vec<Value>,
    /// Investor execution overlays resolved from the product's investor
    /// metadata. These are separate from shopper programs and never appear in
    /// scenario.programs or variant program sets.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub investor_overlays: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgramAttachmentPreview {
    pub code: String,
    pub name: String,
    /// manual = requested in scenario.programs; auto = autoWhen matched.
    pub source: String,
    /// Human-readable attachment cause for the sandbox preview.
    pub reason: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EligibilityReport {
    pub revision: String,
    pub eligible: Vec<EligibilityOutcome>,
    pub ineligible: Vec<EligibilityOutcome>,
    /// Loan-level overlay attachment preview, before per-product appliesTo
    /// filtering (MPE-348).
    pub program_attachments: Vec<ProgramAttachmentPreview>,
    pub elapsed_ms: f64,
}

/// Runs every active product's `eligibility.<code>` decision against the loan
/// in parallel and buckets the products into eligible / ineligible.
///
/// Decision output contract: `{ "eligible": bool, "reasons": [...] }` —
/// `reasons` lists why the product was rejected (typically collected via a
/// `reasons[]` output column on a fail-condition decision table).
///
type ProductEligibilityRow = (
    String,
    String,
    Option<String>,
    String,
    String,
    i32,
    String,
    Option<String>,
    Option<String>,
    String,
);

/// One product decision evaluation with its fully constructed context.
/// Search and legacy eligibility share this spine; callers own how the
/// context and attachments were constructed so legacy selected-lane behavior
/// does not change while search can inject per-candidate dimensions.
pub(crate) struct ProductDecisionEval {
    pub product: ProductRef,
    pub base_key: Option<String>,
    pub context: Value,
    pub attached: Vec<crate::pricing::overlays::AttachedProgram>,
    pub span_key: String,
    /// Structural pre-overlay input identity, or None when the composed
    /// artifacts are not safe for reuse. Computed before evaluation so the
    /// worker spine does not need artifact metadata or database access.
    pub share_key: Option<[u8; 32]>,
}

pub(crate) struct ProductDecisionOutput {
    pub product: ProductRef,
    pub outcome: DecisionOutcome,
    pub attached: Vec<crate::pricing::overlays::AttachedProgram>,
    pub context: Value,
    /// Actual base/product decision evaluations performed for this representative
    /// unique input. Shared rows reuse the outcome and do not increment counters.
    pub decision_eval_count: usize,
    /// True when a proven-ineligible base outcome made the product decision
    /// unnecessary in eligible-only strict search.
    pub product_evaluation_skipped: bool,
}

/// Execution reuse counters for one product-decision batch. `misses` are the
/// first evaluations of distinct shareable inputs; `hits` are additional rows
/// served by those outcomes. Rows are `unshared` when traces are requested or
/// static dependency analysis cannot prove reuse safe.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ProductDecisionEvalStats {
    pub main_eval_invocations: usize,
    pub sharing_hits: usize,
    pub sharing_misses: usize,
    pub unshared_rows: usize,
    /// Individual base/product artifact evaluations inside the composed main
    /// invocations. Fast-fail can make this lower than two per composed row.
    pub decision_eval_invocations: usize,
    /// Product artifact evaluations skipped because the base artifact already
    /// proved strict ineligible status and no overlay could rescind that failure.
    pub fast_fail_product_skips: usize,
    /// Blocking workers spawned for this batch. Bounded by host parallelism,
    /// never by candidate count.
    pub eval_workers: usize,
    /// Current-thread async runtimes created for this batch. Exactly one per
    /// worker; before batching this scaled linearly with candidate count.
    pub eval_runtimes: usize,
}

pub(crate) struct ProductDecisionEvalBatch {
    pub results: Vec<Result<ProductDecisionOutput, String>>,
    pub stats: ProductDecisionEvalStats,
}

/// Builds the canonical pre-overlay input identity for one candidate. The
/// projection starts with the complete evaluation context and removes only
/// catalog-identity fields that every composed decision is statically proven
/// not to read. Everything else — loan facts, underwriting, derived facts,
/// fact overrides, product dimensions, and reference data — remains hashed.
pub(crate) fn decision_share_key(
    snapshot: &crate::rules::snapshot::Snapshot,
    base_key: Option<&str>,
    product_code: &str,
    context: &Value,
) -> Option<[u8; 32]> {
    let product_key = format!("eligibility.{product_code}");
    let mut combined = DecisionDependencyProfile::neutral();
    for key in base_key
        .into_iter()
        .chain(std::iter::once(product_key.as_str()))
    {
        if let Some(profile) = snapshot.decision_dependencies.get(key) {
            if !profile.shareable {
                return None;
            }
            combined.merge(profile);
        }
    }
    if !combined.shareable {
        return None;
    }

    let base_present =
        base_key.is_some_and(|key| snapshot.decision_content_hashes.contains_key(key));
    let base_identity = match base_key {
        None => "none".to_string(),
        Some(key) => snapshot
            .decision_content_hashes
            .get(key)
            .map(|hash| format!("content:{hash}"))
            // A missing configured base is a configuration error whose message
            // can name that exact key, so it is not interchangeable.
            .unwrap_or_else(|| format!("missing:{key}")),
    };
    let product_identity = match snapshot.decision_content_hashes.get(&product_key) {
        Some(hash) => format!("content:{hash}"),
        None if base_present => "missing:tolerated-with-present-base".to_string(),
        // Product-only missing decisions surface the missing key in their
        // error; keep the key in the identity rather than sharing the wrong
        // error evidence across products.
        None => format!("missing:{product_key}"),
    };

    let mut hasher = Sha256::new();
    hash_len_prefixed_str(&mut hasher, &snapshot.fingerprint);
    hash_len_prefixed_str(&mut hasher, &base_identity);
    hash_len_prefixed_str(&mut hasher, &product_identity);
    hash_sharing_projection(&mut hasher, context, &combined);
    Some(hasher.finalize().into())
}

/// Hashes the sharing projection of `context` without materializing the
/// projected clone first (MPE-445). Removal semantics are shallow and exact:
/// `variant` only at the root, volatile product fields only directly inside a
/// root-level object-valued `product`. Non-object values at either position
/// hash unchanged, matching the original remove-if-present projection.
fn hash_sharing_projection(
    hasher: &mut Sha256,
    context: &Value,
    profile: &DecisionDependencyProfile,
) {
    let Some(root) = context.as_object() else {
        hash_json_value(hasher, context);
        return;
    };
    let drop_variant = !profile.variant_sensitive && root.contains_key("variant");
    hasher.update([5]);
    hasher.update(((root.len() - usize::from(drop_variant)) as u64).to_be_bytes());
    let mut keys: Vec<_> = root.keys().collect();
    keys.sort();
    for key in keys {
        if drop_variant && key == "variant" {
            continue;
        }
        hash_len_prefixed_str(hasher, key);
        if key == "product" {
            hash_product_projection(hasher, &root[key], profile);
        } else {
            hash_json_value(hasher, &root[key]);
        }
    }
}

fn hash_product_projection(
    hasher: &mut Sha256,
    value: &Value,
    profile: &DecisionDependencyProfile,
) {
    let Some(product) = value.as_object() else {
        hash_json_value(hasher, value);
        return;
    };
    let drops = |key: &str| {
        VOLATILE_PRODUCT_FIELDS.contains(&key) && !profile.sensitive_product_fields.contains(key)
    };
    let dropped = product.keys().filter(|key| drops(key.as_str())).count();
    hasher.update([5]);
    hasher.update(((product.len() - dropped) as u64).to_be_bytes());
    let mut keys: Vec<_> = product.keys().collect();
    keys.sort();
    for key in keys {
        if drops(key.as_str()) {
            continue;
        }
        hash_len_prefixed_str(hasher, key);
        hash_json_value(hasher, &product[key]);
    }
}

fn hash_len_prefixed_str(hasher: &mut Sha256, value: &str) {
    hasher.update((value.len() as u64).to_be_bytes());
    hasher.update(value.as_bytes());
}

/// Deterministic structural JSON hash. Object keys are sorted explicitly so
/// the key does not depend on insertion order or serde_json's map backing;
/// no full-context serialized representation is retained.
fn hash_json_value(hasher: &mut Sha256, value: &Value) {
    match value {
        Value::Null => hasher.update([0]),
        Value::Bool(value) => {
            hasher.update([1]);
            hasher.update([u8::from(*value)]);
        }
        Value::Number(value) => {
            hasher.update([2]);
            hash_len_prefixed_str(hasher, &value.to_string());
        }
        Value::String(value) => {
            hasher.update([3]);
            hash_len_prefixed_str(hasher, value);
        }
        Value::Array(values) => {
            hasher.update([4]);
            hasher.update((values.len() as u64).to_be_bytes());
            for value in values {
                hash_json_value(hasher, value);
            }
        }
        Value::Object(values) => {
            hasher.update([5]);
            hasher.update((values.len() as u64).to_be_bytes());
            let mut keys: Vec<_> = values.keys().collect();
            keys.sort();
            for key in keys {
                hash_len_prefixed_str(hasher, key);
                hash_json_value(hasher, &values[key]);
            }
        }
    }
}

/// Evaluates composed base + product decisions on bounded blocking workers.
/// zen Variable is Rc-based (!Send), so each worker thread gets one
/// current-thread runtime and evaluates its deterministic contiguous chunk of
/// unique inputs in sequence; no database or other I/O occurs inside this
/// spine. Worker count is bounded by host parallelism, never by row count.
///
/// Rows with the same conservative pre-overlay identity evaluate once and
/// reuse only the composed decision outcome. Program overlays are still
/// applied afterward against each row's exact context. Trace mode disables
/// reuse because traces can contain row-specific input evidence; sharing them
/// would fabricate evidence rather than explain the row.
pub(crate) async fn evaluate_product_decisions(
    engine: DecisionEngine,
    inputs: Vec<ProductDecisionEval>,
    trace: bool,
    fast_fail: bool,
) -> ProductDecisionEvalBatch {
    let input_count = inputs.len();
    let mut stats = ProductDecisionEvalStats::default();
    let allow_sharing = !trace;
    let mut key_to_unique: std::collections::HashMap<[u8; 32], usize> =
        std::collections::HashMap::new();
    let mut assignment = vec![None::<usize>; input_count];
    let mut unique_indices = Vec::new();

    for (index, input) in inputs.iter().enumerate() {
        let share_key = if allow_sharing { input.share_key } else { None };
        if let Some(key) = share_key {
            if let Some(unique) = key_to_unique.get(&key) {
                stats.sharing_hits += 1;
                assignment[index] = Some(*unique);
            } else {
                stats.sharing_misses += 1;
                let unique = unique_indices.len();
                key_to_unique.insert(key, unique);
                unique_indices.push(index);
                assignment[index] = Some(unique);
            }
        } else {
            stats.unshared_rows += 1;
            let unique = unique_indices.len();
            unique_indices.push(index);
            assignment[index] = Some(unique);
        }
    }
    stats.main_eval_invocations = unique_indices.len();

    // Fast-fail is safe only for an entire shared pre-overlay group. A reused
    // outcome must remain complete enough for every row in that group, so one
    // row with a suppressing/relaxing overlay disables the optimization for
    // the representative evaluation as well.
    let mut group_fast_fail = vec![fast_fail; unique_indices.len()];
    if fast_fail {
        for (index, input) in inputs.iter().enumerate() {
            if input_has_rescinding_overlay(input) {
                let unique = assignment[index].expect("eval assignment");
                group_fast_fail[unique] = false;
            }
        }
    }

    let opts = EvaluationSerializedOptions {
        trace: if trace {
            EvaluationTraceKind::Default
        } else {
            EvaluationTraceKind::None
        },
        ..Default::default()
    };
    let parent = tracing::Span::current();
    let mut slots: Vec<Option<ProductDecisionEval>> = inputs.into_iter().map(Some).collect();

    // Bounded worker batching (MPE-445): unique inputs partition into
    // contiguous deterministic chunks, one blocking worker per chunk, one
    // current-thread runtime per worker. Before batching every unique input
    // built its own runtime, so runtime count scaled linearly with expanded
    // rows even when the machine could only run a few in parallel.
    let unique_count = unique_indices.len();
    let parallelism = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let worker_target = unique_count.min(parallelism);
    let chunk_len = unique_count.div_ceil(worker_target.max(1)).max(1);

    let mut chunks: Vec<Vec<(usize, ProductDecisionEval)>> = Vec::new();
    let mut current_chunk: Vec<(usize, ProductDecisionEval)> = Vec::new();
    for (unique, input_index) in unique_indices.iter().enumerate() {
        let input = slots[*input_index]
            .take()
            .expect("representative eval input");
        current_chunk.push((unique, input));
        if current_chunk.len() == chunk_len {
            chunks.push(std::mem::take(&mut current_chunk));
        }
    }
    if !current_chunk.is_empty() {
        chunks.push(current_chunk);
    }
    stats.eval_workers = chunks.len();
    stats.eval_runtimes = chunks.len();

    let handles: Vec<_> = chunks
        .into_iter()
        .map(|chunk| {
            let chunk_uniques: Vec<usize> = chunk.iter().map(|(unique, _)| *unique).collect();
            let group_fast_fail = group_fast_fail.clone();
            let engine = engine.clone();
            let parent = parent.clone();
            let handle = tokio::task::spawn_blocking(move || {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("eval runtime");
                let mut outputs = Vec::with_capacity(chunk.len());
                for (unique, input) in chunk {
                    // Row-failure isolation: a panic inside one evaluation must
                    // not discard the other rows sharing this worker. RefCell
                    // borrow guards release during unwinding, so the runtime
                    // remains usable for subsequent rows.
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        evaluate_single_decision(
                            &engine,
                            &rt,
                            input,
                            group_fast_fail[unique],
                            opts,
                            &parent,
                        )
                    }));
                    let output = match result {
                        Ok(output) => Ok(output),
                        Err(payload) => Err(panic_payload_message(&payload)),
                    };
                    outputs.push((unique, output));
                }
                outputs
            });
            (chunk_uniques, handle)
        })
        .collect();

    // spawn_blocking workers start immediately, so awaiting the handles in
    // spawn order does not serialize the work itself.
    let mut unique_results: Vec<Option<Result<ProductDecisionOutput, String>>> =
        (0..unique_count).map(|_| None).collect();
    for (chunk_uniques, handle) in handles {
        match handle.await {
            Ok(outputs) => {
                for (unique, output) in outputs {
                    unique_results[unique] = Some(output);
                }
            }
            Err(join_err) => {
                // Infrastructure failure outside the per-row catch (for example
                // runtime construction): fail only this worker's rows rather
                // than the whole batch.
                let message = format!("eval worker failed: {join_err}");
                for unique in chunk_uniques {
                    unique_results[unique] = Some(Err(message.clone()));
                }
            }
        }
    }
    let mut unique_results: Vec<Option<Result<ProductDecisionOutput, String>>> = unique_results
        .into_iter()
        .map(|result| {
            Some(result.unwrap_or_else(|| {
                Err("eval worker finished without reporting this row".to_string())
            }))
        })
        .collect();

    for output in unique_results.iter().flatten().flatten() {
        stats.decision_eval_invocations += output.decision_eval_count;
        stats.fast_fail_product_skips += usize::from(output.product_evaluation_skipped);
    }

    let mut final_results: Vec<Option<Result<ProductDecisionOutput, String>>> =
        (0..input_count).map(|_| None).collect();
    for index in 0..input_count {
        let unique = assignment[index].expect("eval assignment");
        if unique_indices[unique] == index {
            continue;
        }
        let input = slots[index].take().expect("shared eval input");
        let result = match unique_results[unique].as_ref().expect("unique eval result") {
            Ok(representative) => Ok(ProductDecisionOutput {
                outcome: shared_outcome_for_product(&representative.outcome, &input.product),
                product: input.product,
                attached: input.attached,
                context: input.context,
                decision_eval_count: representative.decision_eval_count,
                product_evaluation_skipped: representative.product_evaluation_skipped,
            }),
            Err(err) => Err(err.clone()),
        };
        final_results[index] = Some(result);
    }
    for (unique, input_index) in unique_indices.iter().enumerate() {
        final_results[*input_index] = Some(
            unique_results[unique]
                .take()
                .expect("representative eval result"),
        );
    }

    ProductDecisionEvalBatch {
        results: final_results
            .into_iter()
            .map(|result| result.expect("eval result populated"))
            .collect(),
        stats,
    }
}

/// Evaluates one composed base+product decision on the worker's shared
/// current-thread runtime. Context conversion borrows the row context instead
/// of deep-cloning the serde tree first; each artifact evaluation still
/// receives its own independent `Variable` conversion, so one evaluation can
/// never observe another's internal mutations.
fn evaluate_single_decision(
    engine: &DecisionEngine,
    rt: &tokio::runtime::Runtime,
    input: ProductDecisionEval,
    fast_fail_for_group: bool,
    opts: EvaluationSerializedOptions,
    parent: &tracing::Span,
) -> ProductDecisionOutput {
    let span = tracing::info_span!(
        parent: parent,
        "eval.decision",
        product = %input.product.code,
        candidate = %input.span_key,
        ok = tracing::field::Empty,
        eligible = tracing::field::Empty
    );
    let _g = span.enter();
    let mut decision_eval_count = 0usize;
    let base_outcome = input.base_key.as_ref().map(|bk| {
        decision_eval_count += 1;
        rt.block_on(engine.evaluate_serialized(
            bk,
            zen_expression::Variable::from(&input.context),
            opts,
        ))
    });
    let skip_product =
        fast_fail_for_group && base_outcome.as_ref().is_some_and(base_proves_ineligible);
    let mut product_evaluation_skipped = false;
    let outcome = if skip_product {
        product_evaluation_skipped = true;
        base_outcome.expect("base outcome used for fast-fail")
    } else {
        decision_eval_count += 1;
        let product_outcome = rt.block_on(engine.evaluate_serialized(
            &format!("eligibility.{}", input.product.code),
            zen_expression::Variable::from(&input.context),
            opts,
        ));
        compose_outcomes(&input.product, base_outcome, product_outcome)
    };
    let eligible = outcome
        .as_ref()
        .ok()
        .and_then(|v| v.get("result"))
        .and_then(|r| r.get("eligible"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    span.record("ok", outcome.is_ok());
    span.record("eligible", eligible);
    ProductDecisionOutput {
        product: input.product,
        outcome,
        attached: input.attached,
        context: input.context,
        decision_eval_count,
        product_evaluation_skipped,
    }
}

fn panic_payload_message(payload: &dyn std::any::Any) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        format!("eval panicked: {message}")
    } else if let Some(message) = payload.downcast_ref::<String>() {
        format!("eval panicked: {message}")
    } else {
        "eval panicked with non-string payload".to_string()
    }
}

/// Structured reason contract (MPE-341): each reason is
/// `{id, message, source}` where `source` is `base | product | program:<code>`
/// (`system` for pipeline-generated errors). The pipeline normalizes
/// pass-through: objects keep their shape, bare strings are coerced to
/// `{id: "unstructured", message, source: "product"}` so the response
/// contract holds even for half-migrated decisions.
#[tracing::instrument(
    name = "eval.eligibility",
    skip(snapshot, engine, loan),
    fields(
        revision = ?revision,
        trace,
        products = tracing::field::Empty,
        eligible = tracing::field::Empty,
        ineligible = tracing::field::Empty,
        elapsed_ms = tracing::field::Empty
    )
)]
pub async fn evaluate_eligibility(
    snapshot: &crate::rules::snapshot::Snapshot,
    engine: DecisionEngine,
    loan: &Value,
    revision: EvalRevision,
    trace: bool,
    include_ineligible: bool,
) -> Result<EligibilityReport, AppError> {
    let started = std::time::Instant::now();
    // Versioned catalog resolution (MPE-450): products come from the same
    // snapshot as every other evaluation input, so historic asOf evaluation
    // reproduces the product definition in effect at that instant. Only the
    // active disposition enters evaluation.
    let products: Vec<ProductEligibilityRow> = snapshot
        .products
        .iter()
        .filter(|meta| meta.spec.active)
        .map(|meta| {
            let spec = &meta.spec;
            (
                meta.key.clone(),
                spec.name.clone(),
                spec.eligibility_base.clone(),
                spec.amortization.clone(),
                spec.loan_type.clone(),
                spec.term_months,
                spec.agency.clone(),
                spec.investor.clone(),
                spec.rate_sheet_key.clone(),
                spec.interest_only.clone(),
            )
        })
        .collect();
    tracing::Span::current().record("products", products.len());

    // Overlay resolution (MPE-345): the conforming limit resolves once per
    // request by evaluating the `limits.conforming` matrix — data, not a
    // platform constant — and injects into every overlay expression context.
    // Runs on its own blocking thread (zen Variable is Rc-based/!Send); the
    // resolved scalar is plain JSON and crosses task boundaries freely.
    let conforming = {
        let engine = engine.clone();
        let loan = loan.clone();
        tokio::task::spawn_blocking(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("eval runtime");
            rt.block_on(engine.evaluate_serialized(
                "limits.conforming",
                loan.into(),
                EvaluationSerializedOptions::default(),
            ))
            .ok()
            .and_then(|out| {
                out.get("result")
                    .and_then(|r| r.get("value"))
                    .and_then(Value::as_f64)
            })
        })
        .await
        .ok()
        .flatten()
    };
    let loan_ctx = crate::pricing::overlays::inject_limits(loan, conforming);
    let snapshot_programs = snapshot.programs.as_slice();
    let mut attachment_union: std::collections::BTreeMap<
        String,
        crate::pricing::overlays::AttachedProgram,
    > = std::collections::BTreeMap::new();

    let eval_inputs: Vec<_> = products
        .iter()
        .map(
            |(
                code,
                name,
                base,
                amortization,
                loan_type,
                term_months,
                agency,
                investor,
                rate_sheet_key,
                interest_only,
            )| {
                let product = ProductRef {
                    code: code.clone(),
                    name: name.clone(),
                };
                // Product metadata joins the eval context here (MPE-346):
                // `product.termMonths` is the term-bucket anchor shared base
                // decisions use. Attachment resolves after this injection so
                // autoWhen may use explicit product/feature dimensions.
                let product_ctx = crate::pricing::inject_product(
                    &loan_ctx,
                    crate::pricing::ProductContext {
                        code: &product.code,
                        loan_type,
                        amortization,
                        term_months: *term_months,
                        agency,
                        investor: investor.as_deref(),
                        rate_sheet_key: rate_sheet_key.as_deref(),
                        interest_only,
                    },
                );
                let loan_attachments =
                    crate::pricing::overlays::resolve_attachments(&product_ctx, snapshot_programs);
                // The response preview remains pre-appliesTo, but product-scoped
                // autoWhen can now differ by candidate. Unioning in sorted key
                // order keeps that deterministic without claiming every previewed
                // program attaches to every product.
                for program in &loan_attachments {
                    attachment_union
                        .entry(program.key.clone())
                        .or_insert_with(|| program.clone());
                }
                let mut attached = crate::pricing::overlays::for_product(
                    &loan_attachments,
                    &product_ctx,
                    amortization,
                    agency,
                    investor.as_deref(),
                );
                attached.extend(crate::pricing::overlays::resolve_investor_overlays(
                    &product_ctx,
                    snapshot_programs,
                    amortization,
                    agency,
                    investor.as_deref(),
                ));
                let share_key =
                    decision_share_key(snapshot, base.as_deref(), &product.code, &product_ctx);
                ProductDecisionEval {
                    span_key: product.code.clone(),
                    base_key: base.clone(),
                    context: product_ctx,
                    attached,
                    product,
                    share_key,
                }
            },
        )
        .collect();

    let evals = evaluate_product_decisions(engine, eval_inputs, trace, false)
        .await
        .results;

    let mut eligible = Vec::new();
    let mut ineligible = Vec::new();
    for join in evals {
        let (product, outcome, attached, loan_ctx) = match join {
            Ok(output) => (
                output.product,
                output.outcome,
                output.attached,
                output.context,
            ),
            Err(e) => {
                ineligible.push(EligibilityOutcome {
                    product: ProductRef {
                        code: "unknown".to_string(),
                        name: String::new(),
                    },
                    eligible: false,
                    reasons: vec![serde_json::json!({
                        "id": "error.evalTask",
                        "message": format!("eval task failed: {e}"),
                        "source": "system",
                    })],
                    programs: vec![],
                    investor_overlays: vec![],
                    result: None,
                    performance: None,
                    trace: None,
                });
                continue;
            }
        };
        // MPE-343 composition merge. A missing product decision is tolerated
        // when a base decision evaluated — thin-or-absent is the restructured
        // shape. A missing base when the product declares one is a loud
        // config error (the product can never pass). Reasons concatenate
        // base-first so provenance order matches evaluation order.
        match outcome {
            Ok(value) => {
                let result = value.get("result").cloned();
                let is_eligible = result
                    .as_ref()
                    .and_then(|r| r.get("eligible"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let reasons: Vec<Value> = result
                    .as_ref()
                    .and_then(|r| r.get("reasons"))
                    .and_then(Value::as_array)
                    .map(|rs| rs.iter().map(normalize_reason).collect())
                    .unwrap_or_default();
                // MPE-345 overlay deltas: suppression/relax/additional rules
                // rewrite the reason set; the verdict re-derives from it —
                // exactly the contract the decisions themselves use
                // (eligible = no fail reasons). Provenance rides each
                // reason's source (program:<code>).
                let reasons = if attached.is_empty() {
                    reasons
                } else {
                    crate::pricing::overlays::apply_eligibility_deltas(
                        reasons, &attached, &loan_ctx,
                    )
                };
                let is_eligible = if attached.is_empty() {
                    is_eligible
                } else {
                    reasons.is_empty()
                };
                let (program_layer, investor_layer) =
                    crate::pricing::overlays::partition_layers(&attached);
                let programs: Vec<Value> = program_layer
                    .iter()
                    .map(crate::pricing::overlays::attachment_json)
                    .collect();
                let investor_overlays: Vec<Value> = investor_layer
                    .iter()
                    .map(crate::pricing::overlays::attachment_json)
                    .collect();
                let row = EligibilityOutcome {
                    product,
                    eligible: is_eligible,
                    reasons,
                    programs,
                    investor_overlays,
                    result,
                    performance: value
                        .get("performance")
                        .and_then(Value::as_str)
                        .map(str::to_string),
                    trace: value.get("trace").cloned(),
                };
                if is_eligible {
                    eligible.push(row);
                } else {
                    ineligible.push(row);
                }
            }
            Err(err_value) => {
                ineligible.push(EligibilityOutcome {
                    product,
                    eligible: false,
                    reasons: vec![json_reason(&err_value)],
                    programs: vec![],
                    investor_overlays: vec![],
                    result: None,
                    performance: None,
                    trace: None,
                });
            }
        }
    }

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    tracing::Span::current()
        .record("eligible", eligible.len())
        .record("ineligible", ineligible.len())
        .record("elapsed_ms", elapsed_ms);
    let program_attachments = attachment_union
        .values()
        .map(|p| ProgramAttachmentPreview {
            code: p.key.clone(),
            name: p.spec.name.clone(),
            source: p.source.to_string(),
            reason: if p.source == "manual" {
                "requested in scenario.programs".to_string()
            } else {
                format!(
                    "autoWhen matched: {}",
                    p.spec.attachment.auto_when.as_deref().unwrap_or("")
                )
            },
        })
        .collect();
    Ok(EligibilityReport {
        revision: match revision {
            EvalRevision::Latest => "latest".to_string(),
            EvalRevision::Draft => "draft".to_string(),
            EvalRevision::AsOf(ts) => ts.to_rfc3339(),
        },
        eligible,
        ineligible: if include_ineligible {
            ineligible
        } else {
            Vec::new()
        },
        program_attachments,
        elapsed_ms,
    })
}

fn input_has_rescinding_overlay(input: &ProductDecisionEval) -> bool {
    input.attached.iter().any(|overlay| {
        overlay
            .spec
            .eligibility
            .as_ref()
            .is_some_and(|delta| !delta.suppress_reasons.is_empty() || !delta.relax.is_empty())
    })
}

/// Conservative proof used by strict eligible-only search: a successful base
/// outcome with an explicit negative verdict and at least one emitted failure
/// reason cannot become eligible through a product decision when no attached
/// overlay can rescind it. Errors, missing artifacts, malformed verdicts, and
/// unusual successful-but-empty outputs do not use this optimization.
fn base_proves_ineligible(outcome: &DecisionOutcome) -> bool {
    let Ok(value) = outcome else {
        return false;
    };
    let Some(result) = value.get("result") else {
        return false;
    };
    let explicitly_ineligible = result
        .get("eligible")
        .and_then(Value::as_bool)
        .is_some_and(|eligible| !eligible);
    let has_reasons = result
        .get("reasons")
        .and_then(Value::as_array)
        .is_some_and(|reasons| !reasons.is_empty());
    explicitly_ineligible && has_reasons
}

pub(crate) type DecisionOutcome = Result<Value, Value>;

/// Reused outcomes carry the representative run's timing and composed
/// product label. Strip the timing rather than fabricate a measurement, and
/// relabel the platform-generated product field so row evidence names the
/// row actually being returned. Decision-authored output is unchanged: it is
/// reusable only when static analysis proved it cannot depend on omitted row
/// identity fields.
fn shared_outcome_for_product(outcome: &DecisionOutcome, product: &ProductRef) -> DecisionOutcome {
    match outcome {
        Ok(value) => {
            let mut value = value.clone();
            if let Some(object) = value.as_object_mut() {
                object.remove("performance");
                if let Some(result) = object.get_mut("result").and_then(Value::as_object_mut) {
                    if result.contains_key("product") {
                        result.insert("product".into(), Value::String(product.code.clone()));
                    }
                }
            }
            Ok(value)
        }
        Err(err) => Err(err.clone()),
    }
}

/// zen-loader misses surface inside the error value's message — the only
/// signal available without reaching into the loader. Matched leniently.
fn is_not_found(err: &Value) -> bool {
    err.to_string().contains("did not find item")
}

/// Merges the base + product decision outcomes into the single outcome shape
/// the collection loop consumes (MPE-343).
///
/// - No base configured: the product outcome passes through verbatim
///   (legacy behavior).
/// - Product decision missing but base present: the base verdict stands
///   alone — per-product decisions are thin-or-absent after the restructure.
/// - Base missing/mis-evaluated: a system error reason — the product can
///   never pass on a broken configuration.
/// - Both present: `eligible` ANDs, reasons concatenate base-first, traces
///   nest under `{base, product}`.
pub(crate) fn compose_outcomes(
    product: &ProductRef,
    base: Option<DecisionOutcome>,
    product_outcome: DecisionOutcome,
) -> DecisionOutcome {
    let product_missing = product_outcome.as_ref().err().is_some_and(is_not_found);

    match base {
        None => product_outcome,
        Some(Err(base_err)) => {
            // A missing base is a configuration error either way; if the
            // product decision is ALSO missing there's nothing at all —
            // surface the product key in that case (legacy error shape).
            if product_missing && is_not_found(&base_err) {
                product_outcome
            } else {
                Err(base_err)
            }
        }
        Some(Ok(base_value)) => match product_outcome {
            Err(_) if product_missing => Ok(base_value),
            Err(err) => Err(err),
            Ok(product_value) => Ok(merge_verdicts(product, &base_value, &product_value)),
        },
    }
}

/// ANDs two successful decision evaluations into one verdict value shaped
/// like a single decision output (`{result, performance?, trace?}`).
fn merge_verdicts(product: &ProductRef, base: &Value, product_eval: &Value) -> Value {
    let empty = Vec::new();
    let base_reasons = base
        .get("result")
        .and_then(|r| r.get("reasons"))
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let product_reasons = product_eval
        .get("result")
        .and_then(|r| r.get("reasons"))
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let mut reasons = base_reasons.clone();
    reasons.extend(product_reasons.iter().cloned());

    let base_eligible = base
        .get("result")
        .and_then(|r| r.get("eligible"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let product_eligible = product_eval
        .get("result")
        .and_then(|r| r.get("eligible"))
        .and_then(Value::as_bool)
        .unwrap_or(false);

    let mut merged = serde_json::json!({
        "result": {
            "eligible": base_eligible && product_eligible,
            "reasons": reasons,
            "product": product.code,
        }
    });

    // Traces nest by layer — absent layers are omitted. Performance strings
    // concatenate; both are informational-only fields.
    let base_trace = base.get("trace").cloned();
    let product_trace = product_eval.get("trace").cloned();
    match (base_trace, product_trace) {
        (Some(b), Some(p)) => merged["trace"] = serde_json::json!({"base": b, "product": p}),
        (Some(b), None) => merged["trace"] = serde_json::json!({"base": b}),
        (None, Some(p)) => merged["trace"] = serde_json::json!({"product": p}),
        (None, None) => {}
    }
    let perf = [
        base.get("performance").and_then(Value::as_str),
        product_eval.get("performance").and_then(Value::as_str),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" + ");
    if !perf.is_empty() {
        merged["performance"] = Value::String(perf);
    }
    merged
}

/// Pipeline-generated decision errors use the structured reason contract
/// with `source: "system"`.
pub(crate) fn json_reason(err: &Value) -> Value {
    let message = match err {
        Value::String(s) => format!("decision error: {s}"),
        other => format!("decision error: {other}"),
    };
    serde_json::json!({
        "id": "error.decision",
        "message": message,
        "source": "system",
    })
}

/// Coerces a decision-emitted reason into the structured `{id, message,
/// source}` contract. Compliant objects pass through verbatim; bare strings
/// (half-migrated decisions) become `unstructured` reasons.
pub(crate) fn normalize_reason(value: &Value) -> Value {
    match value {
        Value::Object(_) => value.clone(),
        Value::String(s) => serde_json::json!({
            "id": "unstructured",
            "message": s,
            "source": "product",
        }),
        other => serde_json::json!({
            "id": "malformed",
            "message": other.to_string(),
            "source": "product",
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalize_reason_passes_structured_objects_through() {
        let obj = json!({"id": "ltv.max", "message": "ltv exceeds 97%", "source": "base"});
        assert_eq!(normalize_reason(&obj), obj);
    }

    #[test]
    fn normalize_reason_coerces_bare_strings() {
        assert_eq!(
            normalize_reason(&Value::String("ltv exceeds 97%".into())),
            json!({"id": "unstructured", "message": "ltv exceeds 97%", "source": "product"})
        );
    }

    #[test]
    fn normalize_reason_coerces_malformed() {
        assert_eq!(
            normalize_reason(&json!(42)),
            json!({"id": "malformed", "message": "42", "source": "product"})
        );
    }

    #[test]
    fn json_reason_is_structured() {
        let r = json_reason(&Value::String("boom".into()));
        assert_eq!(r["id"], "error.decision");
        assert_eq!(r["source"], "system");
        assert_eq!(r["message"], "decision error: boom");
    }

    #[test]
    fn shared_outcome_relabels_product_and_drops_representative_timing() {
        let outcome: DecisionOutcome = Ok(json!({
            "result": {"eligible": true, "reasons": [], "product": "SHAREA"},
            "performance": "1ms"
        }));
        let shared = shared_outcome_for_product(
            &outcome,
            &ProductRef {
                code: "SHAREB".into(),
                name: "Sharing fixture B".into(),
            },
        )
        .unwrap();
        assert_eq!(shared["result"]["product"], "SHAREB");
        assert!(shared.get("performance").is_none());
        assert_eq!(shared["result"]["eligible"], true);
    }
}
