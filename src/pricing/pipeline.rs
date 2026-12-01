use serde::Serialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use zen_engine::{DecisionEngine, EvaluationSerializedOptions, EvaluationTraceKind};

use crate::error::AppError;
use crate::pricing::eligibility::{EvalRevision, ProductRef};
use crate::rules::rate_sheet::RateSheetSpec;
use crate::rules::snapshot::Snapshot;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdjustmentLine {
    /// Matrix key that produced this waterfall entry.
    pub matrix: String,
    /// Application order copied from the matrix spec (lower applied first) —
    /// the waterfall array itself is already in application order.
    pub priority: i32,
    /// Provenance (MPE-342/345): `applied` = at least one cell matched;
    /// `inactive` = evaluated but no cells matched; `error` = failed to
    /// evaluate (see `error`); `suppressed` = waived by an active program
    /// overlay (see `suppressedBy`).
    pub status: String,
    /// Aggregated matrix output (`op` applied to `adjustments`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Raw collected cell values from the compiled table.
    pub adjustments: Vec<Value>,
    /// Exclusion group the matrix belongs to, when declared — the handle a
    /// program overlay suppresses by.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusion_group: Option<String>,
    /// What suppressed this matrix (`program:<code>`) — present exactly
    /// when status is `suppressed` (MPE-345).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppressed_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub performance: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Value>,
    /// Set when the matrix failed to evaluate; contributes 0 to the price.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingLine {
    pub rate: f64,
    pub lock_term_days: u32,
    pub base_price: f64,
    pub adjustment_total: f64,
    /// basePrice + adjustmentTotal.
    pub price: f64,
    /// LLPA waterfall — one entry per applicable matrix.
    pub adjustments: Vec<AdjustmentLine>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PricedProduct {
    pub product: ProductRef,
    pub rate_sheet: String,
    /// Program overlays attached for this product's pricing (MPE-345) —
    /// suppressions and overlay-scoped matrices in the waterfall trace
    /// back to these.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub programs: Vec<Value>,
    pub lines: Vec<PricingLine>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpricedProduct {
    pub product: ProductRef,
    pub reason: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingReport {
    pub revision: String,
    pub priced: Vec<PricedProduct>,
    pub unpriced: Vec<UnpricedProduct>,
    pub elapsed_ms: f64,
}

/// Request-level pricing inputs — which products, at what rate/term.
pub struct PricingParams<'a> {
    /// Product codes to price; unlisted products are never priced.
    pub products: &'a [String],
    /// Pin pricing to one rate; None = a line per offered rate.
    pub rate: Option<f64>,
    /// Lock term in days; falls back to loan.scenario.lockTermDays, then the
    /// sheet's shortest term.
    pub lock_term_days: Option<u32>,
    pub trace: bool,
}

/// Prices each listed product in parallel: base price from the product's
/// rate sheet, then every applicable LLPA matrix (product-specific or
/// shared) evaluated against the loan plus `loan.rate` /
/// `loan.scenario.lockTermDays` for the line being priced.
///
/// Evaluation runs on spawn_blocking current-thread runtimes (zen `Variable`
/// is `Rc`-based/`!Send`) — no DB I/O inside.
#[tracing::instrument(
    name = "eval.pricing",
    skip(pool, snapshot, engine, loan, params),
    fields(
        revision = ?revision,
        products = params.products.len(),
        priced = tracing::field::Empty,
        unpriced = tracing::field::Empty,
        elapsed_ms = tracing::field::Empty
    )
)]
pub async fn evaluate_pricing(
    pool: &PgPool,
    snapshot: &Snapshot,
    engine: DecisionEngine,
    loan: &Value,
    params: &PricingParams<'_>,
    revision: EvalRevision,
) -> Result<PricingReport, AppError> {
    let started = std::time::Instant::now();

    let known: Vec<(String, String, String, String, i32, String)> = sqlx::query_as(
        "SELECT code, name, amortization, loan_type, term_months, agency
         FROM products WHERE code = ANY($1) ORDER BY code",
    )
    .bind(params.products)
    .fetch_all(pool)
    .await?;
    let mut unpriced: Vec<UnpricedProduct> = params
        .products
        .iter()
        .filter(|c| !known.iter().any(|(k, _, _, _, _, _)| k == *c))
        .map(|c| UnpricedProduct {
            product: ProductRef {
                code: c.clone(),
                name: String::new(),
            },
            reason: "unknown product".into(),
        })
        .collect();

    // Resolve each product's inputs on the async runtime, then price on
    // blocking threads — one task per product.
    let loan_term = loan
        .get("scenario")
        .and_then(|s| s.get("lockTermDays"))
        .and_then(Value::as_u64)
        .map(|v| v as u32);

    // Overlay resolution (MPE-345): conforming limit once per request via
    // the `limits.conforming` matrix, then loan-level attachment — manual
    // requests + autoWhen — filtered per product inside build_job.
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
    let loan_attached =
        crate::pricing::overlays::resolve_attachments(&loan_ctx, &snapshot.programs);
    let overlay_keys = crate::pricing::overlays::overlay_matrix_keys(&snapshot.programs);

    let mut jobs = Vec::new();
    for (code, name, amortization, loan_type, term_months, agency) in known {
        let product_ctx = crate::pricing::inject_product(
            &loan_ctx,
            &code,
            &loan_type,
            &amortization,
            term_months,
            &agency,
        );
        let product = ProductRef { code, name };
        let overlays = OverlayCtx {
            loan_attached: &loan_attached,
            overlay_keys: &overlay_keys,
        };
        if let Some(job) = build_job(
            product,
            &product_ctx,
            snapshot,
            params,
            loan_term,
            &mut unpriced,
            &overlays,
        ) {
            jobs.push(job);
        }
    }

    let opts = EvaluationSerializedOptions {
        trace: if params.trace {
            EvaluationTraceKind::Default
        } else {
            EvaluationTraceKind::None
        },
        ..Default::default()
    };

    let handles: Vec<_> = jobs
        .into_iter()
        .map(|job| {
            let engine = engine.clone();
            // Span is Send+Sync — the child span is created and entered inside
            // the blocking task so the eval stays under the request trace.
            let parent = tracing::Span::current();
            tokio::task::spawn_blocking(move || price_product(job, engine, opts, parent))
        })
        .collect();

    let mut priced = Vec::new();
    for join in futures::future::join_all(handles).await {
        match join {
            Ok(p) => priced.push(p),
            Err(e) => unpriced.push(UnpricedProduct {
                product: ProductRef {
                    code: "unknown".into(),
                    name: String::new(),
                },
                reason: format!("eval task failed: {e}"),
            }),
        }
    }
    priced.sort_by(|a, b| a.product.code.cmp(&b.product.code));

    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    tracing::Span::current()
        .record("priced", priced.len())
        .record("unpriced", unpriced.len())
        .record("elapsed_ms", elapsed_ms);
    Ok(PricingReport {
        revision: match revision {
            EvalRevision::Latest => "latest".to_string(),
            EvalRevision::Draft => "draft".to_string(),
            EvalRevision::AsOf(ts) => ts.to_rfc3339(),
        },
        priced,
        unpriced,
        elapsed_ms,
    })
}

/// One product's resolved pricing inputs.
struct Job {
    product: ProductRef,
    sheet_key: String,
    sheet: RateSheetSpec,
    /// Applicable matrices in waterfall application order — priority
    /// ascending, key as the deterministic tiebreak.
    matrices: Vec<crate::rules::snapshot::MatrixMeta>,
    /// Exclusion group -> first suppressing program (`program:<code>`),
    /// resolved from this product's attached overlays (MPE-345).
    suppressed_groups: Vec<(String, String)>,
    /// Attached program provenance for the response.
    programs: Vec<Value>,
    /// Loan + limits + product metadata context matrices evaluate against.
    context: Value,
    term: u32,
    rates: Vec<f64>,
}

/// Resolves and validates one product's pricing inputs. On failure pushes the
/// reason to `unpriced` and returns None.
/// Overlay resolution inputs shared across every product's job (MPE-345).
struct OverlayCtx<'a> {
    loan_attached: &'a [crate::pricing::overlays::AttachedProgram],
    overlay_keys: &'a [String],
}

fn build_job(
    product: ProductRef,
    product_ctx: &Value,
    snapshot: &Snapshot,
    params: &PricingParams<'_>,
    loan_term: Option<u32>,
    unpriced: &mut Vec<UnpricedProduct>,
    overlays: &OverlayCtx<'_>,
) -> Option<Job> {
    let loan_attached = overlays.loan_attached;
    let overlay_keys = overlays.overlay_keys;
    let amortization = product_ctx
        .get("product")
        .and_then(|p| p.get("amortization"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let code = product.code.clone();
    let reject = |product: ProductRef, reason: String, unpriced: &mut Vec<UnpricedProduct>| {
        unpriced.push(UnpricedProduct { product, reason });
        None
    };
    let Some(spec_json) = snapshot.rate_sheets.get(&code) else {
        return reject(product, "no rate sheet".into(), unpriced);
    };
    let sheet = match RateSheetSpec::parse(spec_json) {
        Ok(s) => s,
        Err(e) => return reject(product, format!("invalid rate sheet: {e}"), unpriced),
    };
    let term = params
        .lock_term_days
        .or(loan_term)
        .or_else(|| sheet.lock_terms.iter().min().copied());
    let Some(term) = term else {
        return reject(product, "no lock term available".into(), unpriced);
    };
    if !sheet.lock_terms.contains(&term) {
        return reject(product, format!("lock term {term} not offered"), unpriced);
    }
    let rates: Vec<f64> = match params.rate {
        Some(r) => {
            if !sheet.rates.contains(&r) {
                return reject(product, format!("rate {r} not on sheet"), unpriced);
            }
            vec![r]
        }
        // Per-rate lines: every listed rate with a price at this term.
        None => sheet
            .rates
            .iter()
            .copied()
            .filter(|r| sheet.price(*r, term).is_some())
            .collect(),
    };
    if rates.is_empty() {
        return reject(product, format!("no prices at lock term {term}"), unpriced);
    }
    // Per-product overlay filtering (MPE-345): appliesTo matches the loan
    // type and this product's amortization.
    let agency = product_ctx
        .get("product")
        .and_then(|p| p.get("agency"))
        .and_then(Value::as_str)
        .unwrap_or("non-agency");
    let attached =
        crate::pricing::overlays::for_product(loan_attached, product_ctx, amortization, agency);
    let suppressed_groups = crate::pricing::overlays::suppressed_groups(&attached);
    // Overlay-scoped matrices activate only when their declaring program is
    // attached to this product; every other matrix is always-on.
    let active_overlay_keys: Vec<&str> = attached
        .iter()
        .filter_map(|p| p.spec.pricing.as_ref())
        .flat_map(|pr| pr.matrices.iter().map(String::as_str))
        .collect();
    let mut matrices: Vec<_> = snapshot
        .matrices
        .iter()
        .filter(|m| {
            if m.kind != "llpa"
                || !(m.product_code.is_none() || m.product_code.as_deref() == Some(code.as_str()))
            {
                return false;
            }
            if overlay_keys.iter().any(|k| k == &m.key) {
                // Overlay-scoped: active only when a program declaring it is
                // attached to this product (active_overlay_keys derives
                // exclusively from attached programs).
                active_overlay_keys.iter().any(|k| *k == m.key)
            } else {
                true
            }
        })
        .cloned()
        .collect();
    // Waterfall application order: priority ascending, key tiebreak — total
    // and deterministic even when two matrices share a priority.
    matrices.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.key.cmp(&b.key)));
    let programs: Vec<Value> = attached
        .iter()
        .map(|p| {
            json!({
                "code": p.key,
                "name": p.spec.name,
                "source": p.source,
            })
        })
        .collect();
    Some(Job {
        product,
        sheet_key: code,
        sheet,
        matrices,
        suppressed_groups,
        programs,
        context: product_ctx.clone(),
        term,
        rates,
    })
}

/// Prices one product across its resolved rates. Runs on a spawn_blocking
/// current-thread runtime (zen `Variable` is `Rc`-based/`!Send`) — no DB I/O.
fn price_product(
    job: Job,
    engine: DecisionEngine,
    opts: EvaluationSerializedOptions,
    parent: tracing::Span,
) -> PricedProduct {
    let span = tracing::info_span!(
        parent: &parent,
        "eval.product",
        product = %job.product.code,
        rates = job.rates.len(),
        matrices = job.matrices.len()
    );
    let _g = span.enter();
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("eval runtime");
    let mut lines = Vec::new();
    for rate in &job.rates {
        // Inject the line's pricing inputs so matrix expressions
        // can key on them: loan.rate, loan.scenario.lockTermDays.
        let mut ctx = job.context.clone();
        ctx["loan"]["rate"] = json!(rate);
        ctx["scenario"]["lockTermDays"] = json!(job.term);
        let mut adjustments = Vec::new();
        let mut total = 0.0;
        for meta in &job.matrices {
            let eval = MatrixEvalCtx {
                meta,
                product_code: &job.product.code,
                rate: *rate,
                suppressed_groups: &job.suppressed_groups,
            };
            let line = eval_matrix(&rt, &engine, ctx.clone(), opts, &eval);
            if let Some(v) = line.value {
                total += v;
            }
            adjustments.push(line);
        }
        let base = job.sheet.price(*rate, job.term).unwrap_or(0.0);
        lines.push(PricingLine {
            rate: *rate,
            lock_term_days: job.term,
            base_price: base,
            adjustment_total: total,
            price: base + total,
            adjustments,
        });
    }
    PricedProduct {
        product: job.product,
        rate_sheet: job.sheet_key,
        programs: job.programs,
        lines,
    }
}

/// Evaluates one LLPA matrix and folds the outcome into an `AdjustmentLine`.
/// A failed matrix records its error and contributes no value to the price.
struct MatrixEvalCtx<'a> {
    meta: &'a crate::rules::snapshot::MatrixMeta,
    product_code: &'a str,
    rate: f64,
    suppressed_groups: &'a [(String, String)],
}

fn eval_matrix(
    rt: &tokio::runtime::Runtime,
    engine: &DecisionEngine,
    ctx: Value,
    opts: EvaluationSerializedOptions,
    eval: &MatrixEvalCtx<'_>,
) -> AdjustmentLine {
    let meta = eval.meta;
    let product_code = eval.product_code;
    let rate = eval.rate;
    let suppressed_groups = eval.suppressed_groups;
    let mspan = tracing::info_span!(
        "eval.matrix",
        product = %product_code,
        matrix = %meta.key,
        rate,
        ok = tracing::field::Empty,
        value = tracing::field::Empty
    );
    let _mg = mspan.enter();
    // MPE-345: an active program overlay waiving this matrix's exclusion
    // group suppresses it — it never evaluates, contributes nothing, and
    // the waterfall records exactly who waived it.
    if let Some(group) = &meta.exclusion_group {
        if let Some((_, suppressed_by)) = suppressed_groups.iter().find(|(g, _)| g == group) {
            mspan.record("ok", true);
            return AdjustmentLine {
                matrix: meta.key.clone(),
                priority: meta.priority,
                status: "suppressed".to_string(),
                value: None,
                adjustments: vec![],
                exclusion_group: meta.exclusion_group.clone(),
                suppressed_by: Some(suppressed_by.clone()),
                performance: None,
                trace: None,
                error: None,
            };
        }
    }
    match rt.block_on(engine.evaluate_serialized(meta.key.as_str(), ctx.into(), opts)) {
        Ok(out) => {
            let result = &out["result"];
            let value = result.get("value").and_then(Value::as_f64);
            mspan.record("ok", true);
            if let Some(v) = value {
                mspan.record("value", v);
            }
            let adjustments = result
                .get("adjustments")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            // applied = at least one cell matched; inactive = evaluated clean
            // but nothing matched. suppressed is unwritable until phase 4.
            let status = if adjustments.is_empty() {
                "inactive"
            } else {
                "applied"
            };
            AdjustmentLine {
                matrix: meta.key.clone(),
                priority: meta.priority,
                status: status.to_string(),
                value,
                adjustments,
                exclusion_group: meta.exclusion_group.clone(),
                suppressed_by: None,
                performance: out
                    .get("performance")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                trace: out.get("trace").cloned(),
                error: None,
            }
        }
        Err(e) => {
            mspan.record("ok", false);
            AdjustmentLine {
                matrix: meta.key.clone(),
                priority: meta.priority,
                status: "error".to_string(),
                value: None,
                adjustments: vec![],
                exclusion_group: meta.exclusion_group.clone(),
                suppressed_by: None,
                performance: None,
                trace: None,
                error: Some(e.to_string()),
            }
        }
    }
}
