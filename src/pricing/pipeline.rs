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
    /// Provenance (MPE-342): `applied` = at least one cell matched;
    /// `inactive` = evaluated but no cells matched; `error` = failed to
    /// evaluate (see `error`); `suppressed` = waived by an active program
    /// overlay (no suppression sources exist until phase 4).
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
    /// What suppressed this matrix (`program:<code>`) — always absent until
    /// phase 4 wires overlay suppression into the pipeline.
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

    let known: Vec<(String, String)> =
        sqlx::query_as("SELECT code, name FROM products WHERE code = ANY($1) ORDER BY code")
            .bind(params.products)
            .fetch_all(pool)
            .await?;
    let mut unpriced: Vec<UnpricedProduct> = params
        .products
        .iter()
        .filter(|c| !known.iter().any(|(k, _)| k == *c))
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

    let mut jobs = Vec::new();
    for (code, name) in known {
        let product = ProductRef { code, name };
        if let Some(job) = build_job(product, snapshot, params, loan_term, &mut unpriced) {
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
            let loan = loan.clone();
            // Span is Send+Sync — the child span is created and entered inside
            // the blocking task so the eval stays under the request trace.
            let parent = tracing::Span::current();
            tokio::task::spawn_blocking(move || price_product(job, engine, loan, opts, parent))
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
    term: u32,
    rates: Vec<f64>,
}

/// Resolves and validates one product's pricing inputs. On failure pushes the
/// reason to `unpriced` and returns None.
fn build_job(
    product: ProductRef,
    snapshot: &Snapshot,
    params: &PricingParams<'_>,
    loan_term: Option<u32>,
    unpriced: &mut Vec<UnpricedProduct>,
) -> Option<Job> {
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
    let mut matrices: Vec<_> = snapshot
        .matrices
        .iter()
        .filter(|m| {
            m.kind == "llpa"
                && (m.product_code.is_none() || m.product_code.as_deref() == Some(code.as_str()))
        })
        .cloned()
        .collect();
    // Waterfall application order: priority ascending, key tiebreak — total
    // and deterministic even when two matrices share a priority.
    matrices.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.key.cmp(&b.key)));
    Some(Job {
        product,
        sheet_key: code,
        sheet,
        matrices,
        term,
        rates,
    })
}

/// Prices one product across its resolved rates. Runs on a spawn_blocking
/// current-thread runtime (zen `Variable` is `Rc`-based/`!Send`) — no DB I/O.
fn price_product(
    job: Job,
    engine: DecisionEngine,
    loan: Value,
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
        let mut ctx = loan.clone();
        ctx["loan"]["rate"] = json!(rate);
        ctx["scenario"]["lockTermDays"] = json!(job.term);
        let mut adjustments = Vec::new();
        let mut total = 0.0;
        for meta in &job.matrices {
            let line = eval_matrix(
                &rt,
                &engine,
                meta,
                ctx.clone(),
                opts,
                &job.product.code,
                *rate,
            );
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
        lines,
    }
}

/// Evaluates one LLPA matrix and folds the outcome into an `AdjustmentLine`.
/// A failed matrix records its error and contributes no value to the price.
fn eval_matrix(
    rt: &tokio::runtime::Runtime,
    engine: &DecisionEngine,
    meta: &crate::rules::snapshot::MatrixMeta,
    ctx: Value,
    opts: EvaluationSerializedOptions,
    product_code: &str,
    rate: f64,
) -> AdjustmentLine {
    let mspan = tracing::info_span!(
        "eval.matrix",
        product = %product_code,
        matrix = %meta.key,
        rate,
        ok = tracing::field::Empty,
        value = tracing::field::Empty
    );
    let _mg = mspan.enter();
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
