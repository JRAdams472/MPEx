use serde::Serialize;
use serde_json::Value;
use sqlx::PgPool;
use zen_engine::{DecisionEngine, EvaluationSerializedOptions, EvaluationTraceKind};

use crate::error::AppError;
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
    /// Program overlays attached for this product, with provenance
    /// (manual = requested, auto = autoWhen matched) — MPE-345.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub programs: Vec<Value>,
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
}

pub(crate) struct ProductDecisionOutput {
    pub product: ProductRef,
    pub outcome: DecisionOutcome,
    pub attached: Vec<crate::pricing::overlays::AttachedProgram>,
    pub context: Value,
}

/// Evaluates composed base + product decisions on independent blocking
/// threads. zen Variable is Rc-based (!Send), so each thread gets its own
/// current-thread runtime; no database or other I/O occurs inside this spine.
pub(crate) async fn evaluate_product_decisions(
    engine: DecisionEngine,
    inputs: Vec<ProductDecisionEval>,
    trace: bool,
) -> Vec<Result<ProductDecisionOutput, tokio::task::JoinError>> {
    let opts = EvaluationSerializedOptions {
        trace: if trace {
            EvaluationTraceKind::Default
        } else {
            EvaluationTraceKind::None
        },
        ..Default::default()
    };
    let parent = tracing::Span::current();
    let handles: Vec<_> = inputs
        .into_iter()
        .map(|input| {
            let engine = engine.clone();
            let parent = parent.clone();
            tokio::task::spawn_blocking(move || {
                let span = tracing::info_span!(
                    parent: &parent,
                    "eval.decision",
                    product = %input.product.code,
                    candidate = %input.span_key,
                    ok = tracing::field::Empty,
                    eligible = tracing::field::Empty
                );
                let _g = span.enter();
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("eval runtime");
                let base_outcome = input.base_key.as_ref().map(|bk| {
                    rt.block_on(engine.evaluate_serialized(bk, input.context.clone().into(), opts))
                });
                let product_outcome = rt.block_on(engine.evaluate_serialized(
                    &format!("eligibility.{}", input.product.code),
                    input.context.clone().into(),
                    opts,
                ));
                let outcome = compose_outcomes(&input.product, base_outcome, product_outcome);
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
                }
            })
        })
        .collect();
    futures::future::join_all(handles).await
}

/// Structured reason contract (MPE-341): each reason is
/// `{id, message, source}` where `source` is `base | product | program:<code>`
/// (`system` for pipeline-generated errors). The pipeline normalizes
/// pass-through: objects keep their shape, bare strings are coerced to
/// `{id: "unstructured", message, source: "product"}` so the response
/// contract holds even for half-migrated decisions.
#[tracing::instrument(
    name = "eval.eligibility",
    skip(pool, snapshot, engine, loan),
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
    pool: &PgPool,
    snapshot: &crate::rules::snapshot::Snapshot,
    engine: DecisionEngine,
    loan: &Value,
    revision: EvalRevision,
    trace: bool,
    include_ineligible: bool,
) -> Result<EligibilityReport, AppError> {
    let started = std::time::Instant::now();
    let products: Vec<ProductEligibilityRow> = sqlx::query_as(
        "SELECT code, name, eligibility_base, amortization, loan_type, term_months, agency, investor, rate_sheet_key, interest_only
         FROM products WHERE active ORDER BY code",
    )
    .fetch_all(pool)
    .await?;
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
                let attached = crate::pricing::overlays::for_product(
                    &loan_attachments,
                    &product_ctx,
                    amortization,
                    agency,
                    investor.as_deref(),
                );
                ProductDecisionEval {
                    span_key: product.code.clone(),
                    base_key: base.clone(),
                    context: product_ctx,
                    attached,
                    product,
                }
            },
        )
        .collect();

    let evals = evaluate_product_decisions(engine, eval_inputs, trace).await;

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
                let programs: Vec<Value> = attached
                    .iter()
                    .map(|p| {
                        serde_json::json!({
                            "code": p.key,
                            "name": p.spec.name,
                            "source": p.source,
                        })
                    })
                    .collect();
                let row = EligibilityOutcome {
                    product,
                    eligible: is_eligible,
                    reasons,
                    programs,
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

pub(crate) type DecisionOutcome = Result<Value, Value>;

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
}
