use serde::Serialize;
use serde_json::{json, Value};
use zen_engine::{DecisionEngine, EvaluationSerializedOptions, EvaluationTraceKind};

use crate::error::AppError;
use crate::pricing::eligibility::{EvalRevision, ProductRef};
use crate::rules::matrix::{MatrixCap, MatrixComponent, MatrixRounding};
use crate::rules::rate_sheet::RateSheetSpec;
use crate::rules::snapshot::Snapshot;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransformationLine {
    /// cap | rounding — generic post-aggregation matrix mechanics.
    #[serde(rename = "type")]
    pub transformation_type: String,
    pub before: f64,
    pub after: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub increment: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AdjustmentLine {
    /// Matrix key that produced this waterfall entry.
    pub matrix: String,
    /// Economics semantics version inferred from the immutable artifact shape:
    /// 1 = legacy scalar price-points only; 2 = component and/or post-aggregation
    /// mechanics present. Clients can feature-detect without inspecting drafts.
    pub economics_version: u8,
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
    /// Economic component metadata. Omitted means the legacy signed
    /// price-points adjustment semantics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<MatrixComponent>,
    /// Legacy provenance string (`program:<code>` or `investor:<code>`) for
    /// the overlay that activated this overlay-scoped matrix, when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Structured activating-overlay provenance for new consumers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activated_by: Option<Value>,
    /// Aggregated value before cap/rounding mechanics.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_value: Option<f64>,
    /// Generic post-aggregation transformations in application order.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub transformations: Vec<TransformationLine>,
}

/// Normalized economic component for comparison and downstream cost/payment
/// accounting. Price adjustments remain visible here for completeness, but
/// only they participate in legacy `adjustmentTotal`/`price`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CostComponentLine {
    pub matrix: String,
    pub priority: i32,
    /// Same artifact semantics version as the source waterfall entry.
    pub economics_version: u8,
    /// priceAdjustment | fee | credit | mortgageInsurance | fundingFee |
    /// guaranteeFee | buydownSubsidy | otherCost.
    #[serde(rename = "type")]
    pub component_type: String,
    /// price | cost | credit — a directional interpretation of the component type.
    pub effect: String,
    pub unit: String,
    pub timing: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recurrence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment_effect: Option<String>,
    /// Explicit dollar-conversion basis declared by the artifact. Omitted
    /// means legacy `loanAmount` behavior.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub basis: Option<String>,
    /// Post-cap/rounding amount in `unit`. Non-price components are magnitudes;
    /// legacy price adjustments retain their sign.
    pub amount: f64,
    /// Dollar equivalent using the artifact's declared loan-amount basis when
    /// the unit is convertible. Percent units are loan-amount percentage
    /// equivalents; annual/monthly units describe their stated period.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub amount_usd: Option<f64>,
    /// Legacy provenance string (`program:<code>` or `investor:<code>`) for
    /// the overlay that activated this overlay-scoped matrix, when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Structured activating-overlay provenance for new consumers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activated_by: Option<Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingLine {
    pub rate: f64,
    pub lock_term_days: u32,
    pub base_price: f64,
    pub adjustment_total: f64,
    /// basePrice + adjustmentTotal. Only legacy price-point components are
    /// included; fixed-dollar, financed, recurring, and subsidy economics are
    /// exposed through `costComponents` rather than being dimensionally abused.
    pub price: f64,
    /// LLPA/economics waterfall — one entry per applicable matrix.
    pub adjustments: Vec<AdjustmentLine>,
    /// Normalized applied economic components for this rate/lock line.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub cost_components: Vec<CostComponentLine>,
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
    /// Investor execution overlays resolved for this exact product execution.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub investor_overlays: Vec<Value>,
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

struct PricingProductRow {
    code: String,
    name: String,
    amortization: String,
    loan_type: String,
    term_months: i32,
    agency: String,
    investor: Option<String>,
    rate_sheet_key: Option<String>,
    interest_only: String,
}

impl PricingProductRow {
    fn from_meta(meta: &crate::rules::snapshot::ProductMeta) -> Self {
        let spec = &meta.spec;
        Self {
            code: meta.key.clone(),
            name: spec.name.clone(),
            amortization: spec.amortization.clone(),
            loan_type: spec.loan_type.clone(),
            term_months: spec.term_months,
            agency: spec.agency.clone(),
            investor: spec.investor.clone(),
            rate_sheet_key: spec.rate_sheet_key.clone(),
            interest_only: spec.interest_only.clone(),
        }
    }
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
    skip(snapshot, engine, loan, params),
    fields(
        revision = ?revision,
        products = params.products.len(),
        priced = tracing::field::Empty,
        unpriced = tracing::field::Empty,
        elapsed_ms = tracing::field::Empty
    )
)]
pub async fn evaluate_pricing(
    snapshot: &Snapshot,
    engine: DecisionEngine,
    loan: &Value,
    params: &PricingParams<'_>,
    revision: EvalRevision,
) -> Result<PricingReport, AppError> {
    let started = std::time::Instant::now();

    // Versioned catalog resolution (MPE-450): pricing reads the same
    // snapshot-resolved product definitions as eligibility and search.
    let mut known: Vec<PricingProductRow> = snapshot
        .products
        .iter()
        .filter(|meta| params.products.contains(&meta.key))
        .map(PricingProductRow::from_meta)
        .collect();
    known.sort_by(|a, b| a.code.cmp(&b.code));
    let mut unpriced: Vec<UnpricedProduct> = params
        .products
        .iter()
        .filter(|c| !known.iter().any(|row| row.code == c.as_str()))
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
    // the `limits.conforming` matrix. Attachment is resolved per product inside
    // build_job after product dimensions enter the context.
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
    let overlay_keys = crate::pricing::overlays::overlay_matrix_keys(&snapshot.programs);

    let mut jobs = Vec::new();
    for row in known {
        let product_ctx = crate::pricing::inject_product(
            &loan_ctx,
            crate::pricing::ProductContext {
                code: &row.code,
                loan_type: &row.loan_type,
                amortization: &row.amortization,
                term_months: row.term_months,
                agency: &row.agency,
                investor: row.investor.as_deref(),
                rate_sheet_key: row.rate_sheet_key.as_deref(),
                interest_only: &row.interest_only,
            },
        );
        let product = ProductRef {
            code: row.code,
            name: row.name,
        };
        let overlays = OverlayCtx {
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
    /// Exclusion group -> first suppressing overlay (`program:<code>` or
    /// `investor:<code>`), resolved from this product's attached overlays.
    suppressed_groups: Vec<(String, String)>,
    /// Attached shopper-program provenance for the response.
    programs: Vec<Value>,
    /// Attached investor-overlay provenance for the response.
    investor_overlays: Vec<Value>,
    /// Overlay-scoped matrix key -> first attached overlay declaring it.
    matrix_programs: Vec<(String, String)>,
    /// Loan + limits + product metadata context matrices evaluate against.
    context: Value,
    term: u32,
    rates: Vec<f64>,
}

/// Resolves and validates one product's pricing inputs. On failure pushes the
/// reason to `unpriced` and returns None.
/// Overlay resolution inputs shared across every product's job (MPE-345).
struct OverlayCtx<'a> {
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
    let amortization = product_ctx
        .get("product")
        .and_then(|p| p.get("amortization"))
        .and_then(Value::as_str)
        .unwrap_or_default();
    let agency = product_ctx
        .get("product")
        .and_then(|p| p.get("agency"))
        .and_then(Value::as_str)
        .unwrap_or("non-agency");
    let investor = product_ctx
        .get("product")
        .and_then(|p| p.get("investor"))
        .and_then(Value::as_str);
    let loan_attached =
        crate::pricing::overlays::resolve_attachments(product_ctx, snapshot.programs.as_slice());
    let mut attached = crate::pricing::overlays::for_product(
        &loan_attached,
        product_ctx,
        amortization,
        agency,
        investor,
    );
    attached.extend(crate::pricing::overlays::resolve_investor_overlays(
        product_ctx,
        snapshot.programs.as_slice(),
        amortization,
        agency,
        investor,
    ));
    build_job_for_attachment(
        product,
        product_ctx,
        snapshot,
        params,
        loan_term,
        unpriced,
        overlays,
        attached,
    )
}

/// Builds a pricing job from the exact attachment set used by eligibility.
/// Product search v2 variants already resolve mandatory/optional/manual
/// overlays as part of their execution identity; pricing must reuse that set
/// rather than re-inferring attachment from a reshaped loan request.
#[allow(clippy::too_many_arguments)]
fn build_job_for_attachment(
    product: ProductRef,
    product_ctx: &Value,
    snapshot: &Snapshot,
    params: &PricingParams<'_>,
    loan_term: Option<u32>,
    unpriced: &mut Vec<UnpricedProduct>,
    overlays: &OverlayCtx<'_>,
    attached: Vec<crate::pricing::overlays::AttachedProgram>,
) -> Option<Job> {
    let overlay_keys = overlays.overlay_keys;
    let code = product.code.clone();
    let sheet_key = product_ctx
        .get("product")
        .and_then(|p| p.get("rateSheetKey"))
        .and_then(Value::as_str)
        .unwrap_or(&code)
        .to_string();
    let reject = |product: ProductRef, reason: String, unpriced: &mut Vec<UnpricedProduct>| {
        unpriced.push(UnpricedProduct { product, reason });
        None
    };
    let Some(spec_json) = snapshot.rate_sheets.get(&sheet_key) else {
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
    let suppressed_groups = crate::pricing::overlays::suppressed_groups(&attached);
    // Overlay-scoped matrices activate only when their declaring program or
    // investor overlay is attached to this exact product execution; every other
    // matrix is always-on.
    let active_overlay_keys: Vec<&str> = attached
        .iter()
        .filter_map(|p| p.spec.pricing.as_ref())
        .flat_map(|pr| pr.matrices.iter().map(String::as_str))
        .collect();
    let mut matrix_programs: Vec<(String, String)> = Vec::new();
    for program in &attached {
        if let Some(pricing) = &program.spec.pricing {
            for matrix in &pricing.matrices {
                if !matrix_programs.iter().any(|(key, _)| key == matrix) {
                    matrix_programs.push((
                        matrix.clone(),
                        crate::pricing::overlays::overlay_source(program),
                    ));
                }
            }
        }
    }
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
    let (program_layer, investor_layer) = crate::pricing::overlays::partition_layers(&attached);
    let programs: Vec<Value> = program_layer
        .iter()
        .map(crate::pricing::overlays::attachment_json)
        .collect();
    let investor_overlays: Vec<Value> = investor_layer
        .iter()
        .map(crate::pricing::overlays::attachment_json)
        .collect();
    Some(Job {
        product,
        sheet_key,
        sheet,
        matrices,
        suppressed_groups,
        programs,
        investor_overlays,
        matrix_programs,
        context: product_ctx.clone(),
        term,
        rates,
    })
}

/// Prices one already-assembled product/program/path execution context. This
/// is the product-search orchestration entry point: the caller supplies the
/// exact derived facts and variant attachment identity evaluated for
/// eligibility, so no LOS integration has to reshape the loan or reconstruct
/// overlays before pricing.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn price_prepared_candidate(
    snapshot: &Snapshot,
    engine: DecisionEngine,
    product: ProductRef,
    context: Value,
    attached: Vec<crate::pricing::overlays::AttachedProgram>,
    rate: Option<f64>,
    lock_term_days: Option<u32>,
    trace: bool,
) -> Result<PricedProduct, String> {
    let product_codes = vec![product.code.clone()];
    let params = PricingParams {
        products: &product_codes,
        rate,
        lock_term_days,
        trace,
    };
    let mut unpriced = Vec::new();
    let loan_term = context
        .get("scenario")
        .and_then(|s| s.get("lockTermDays"))
        .and_then(Value::as_u64)
        .map(|v| v as u32);
    let overlay_keys = crate::pricing::overlays::overlay_matrix_keys(&snapshot.programs);
    let overlays = OverlayCtx {
        overlay_keys: &overlay_keys,
    };
    let Some(job) = build_job_for_attachment(
        product,
        &context,
        snapshot,
        &params,
        loan_term,
        &mut unpriced,
        &overlays,
        attached,
    ) else {
        return Err(unpriced
            .first()
            .map(|u| u.reason.clone())
            .unwrap_or_else(|| "pricing inputs unavailable".into()));
    };
    let opts = EvaluationSerializedOptions {
        trace: if trace {
            EvaluationTraceKind::Default
        } else {
            EvaluationTraceKind::None
        },
        ..Default::default()
    };
    let parent = tracing::Span::current();
    tokio::task::spawn_blocking(move || price_product(job, engine, opts, parent))
        .await
        .map_err(|e| format!("pricing eval task failed: {e}"))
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
        let mut cost_components = Vec::new();
        let mut total = 0.0;
        for meta in &job.matrices {
            let eval = MatrixEvalCtx {
                meta,
                product_code: &job.product.code,
                rate: *rate,
                suppressed_groups: &job.suppressed_groups,
                matrix_programs: &job.matrix_programs,
            };
            let line = eval_matrix(&rt, &engine, ctx.clone(), opts, &eval);
            let component = line
                .component
                .clone()
                .unwrap_or_else(MatrixComponent::legacy_price_adjustment);
            if let Some(v) = line.value {
                if component.is_price_adjustment() {
                    total += v;
                }
            }
            if line.status == "applied" && line.value.is_some() {
                cost_components.push(cost_component_for_line(&line, &ctx));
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
            cost_components,
        });
    }
    PricedProduct {
        product: job.product,
        rate_sheet: job.sheet_key,
        programs: job.programs,
        investor_overlays: job.investor_overlays,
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
    matrix_programs: &'a [(String, String)],
}

fn matrix_economics_version(meta: &crate::rules::snapshot::MatrixMeta) -> u8 {
    if meta.component.is_some() || meta.cap.is_some() || meta.rounding.is_some() {
        2
    } else {
        1
    }
}

fn round_to_increment(value: f64, rounding: &MatrixRounding) -> f64 {
    let scaled = value / rounding.increment;
    let units = match rounding.mode.as_str() {
        "up" => scaled.ceil(),
        "down" => scaled.floor(),
        // Rust f64::round breaks halves away from zero, matching the documented
        // matrix semantics. The small epsilon protects decimal representations
        // that land infinitesimally beside their intended increment.
        _ => (scaled + scaled.signum() * 1e-12).round(),
    };
    units * rounding.increment
}

fn apply_matrix_mechanics(
    value: f64,
    cap: Option<MatrixCap>,
    rounding: Option<&MatrixRounding>,
) -> (f64, Vec<TransformationLine>) {
    let mut out = value;
    let mut transformations = Vec::new();
    if let Some(cap) = cap {
        let capped = match (cap.min, cap.max) {
            (Some(min), _) if out < min => min,
            (_, Some(max)) if out > max => max,
            _ => out,
        };
        if capped != out {
            transformations.push(TransformationLine {
                transformation_type: "cap".into(),
                before: out,
                after: capped,
                min: cap.min,
                max: cap.max,
                increment: None,
                mode: None,
            });
            out = capped;
        }
    }
    if let Some(rounding) = rounding {
        let rounded = round_to_increment(out, rounding);
        if (rounded - out).abs() > 1e-12 {
            transformations.push(TransformationLine {
                transformation_type: "rounding".into(),
                before: out,
                after: rounded,
                min: None,
                max: None,
                increment: Some(rounding.increment),
                mode: Some(rounding.mode.clone()),
            });
            out = rounded;
        }
    }
    (out, transformations)
}

fn activated_by_json(provenance: Option<&str>) -> Option<Value> {
    let provenance = provenance?;
    let (layer, code) = provenance.split_once(':')?;
    Some(json!({
        "layer": layer,
        "code": code,
        "provenance": provenance,
    }))
}

fn cost_component_for_line(line: &AdjustmentLine, ctx: &Value) -> CostComponentLine {
    let component = line
        .component
        .clone()
        .unwrap_or_else(MatrixComponent::legacy_price_adjustment);
    let amount = line.value.unwrap_or(0.0);
    let loan = ctx.get("loan");
    let basis_key = match component.basis.as_deref() {
        Some("baseLoanAmount") => "baseAmount",
        _ => "amount",
    };
    let loan_amount = loan
        .and_then(|loan| loan.get(basis_key))
        .and_then(Value::as_f64);
    let amount_usd = match component.unit.as_str() {
        "fixedDollar" => Some(amount),
        "pricePoints"
        | "percentOfLoanAmount"
        | "annualPercentOfLoanAmount"
        | "monthlyPercentOfLoanAmount" => loan_amount.map(|basis| amount * basis / 100.0),
        _ => None,
    };
    let effect = match component.component_type.as_str() {
        "priceAdjustment" => "price",
        "credit" | "buydownSubsidy" => "credit",
        _ => "cost",
    };
    CostComponentLine {
        matrix: line.matrix.clone(),
        priority: line.priority,
        economics_version: line.economics_version,
        component_type: component.component_type,
        effect: effect.into(),
        unit: component.unit,
        timing: component.timing,
        payer: component.payer,
        recurrence: component.recurrence,
        payment_effect: component.payment_effect,
        basis: component.basis,
        amount,
        amount_usd,
        program: line.program.clone(),
        activated_by: line.activated_by.clone(),
    }
}

fn gate_dimension_matches(allowed: Option<&[String]>, actual: Option<&str>) -> bool {
    match allowed {
        None => true,
        Some(values) => actual
            .map(|actual| values.iter().any(|value| value == actual))
            .unwrap_or(false),
    }
}

/// Structured activation gate: dimensions AND together; within one dimension
/// the product/loan fact may match any listed value. An absent dimension is
/// unconstrained for backwards compatibility, while a present dimension with
/// a missing fact cannot match.
fn gate_matches(meta: &crate::rules::snapshot::MatrixMeta, ctx: &Value) -> bool {
    let product = ctx.get("product");
    let product_fact = |key: &str| product.and_then(|p| p.get(key)).and_then(Value::as_str);
    let purpose = ctx
        .get("loan")
        .and_then(|loan| loan.get("purpose"))
        .and_then(Value::as_str);
    // Products always inject agency; the fallback preserves the original
    // agency-gate behavior for synthetic/non-agency contexts.
    let agency = product_fact("agency").unwrap_or("non-agency");
    gate_dimension_matches(meta.activation_agencies.as_deref(), Some(agency))
        && gate_dimension_matches(
            meta.activation_investors.as_deref(),
            product_fact("investor"),
        )
        && gate_dimension_matches(meta.activation_purposes.as_deref(), purpose)
        && gate_dimension_matches(
            meta.activation_amortization.as_deref(),
            product_fact("amortization"),
        )
        && gate_dimension_matches(
            meta.activation_loan_types.as_deref(),
            product_fact("loanType"),
        )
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
    let component = meta.component.clone();
    let program = eval
        .matrix_programs
        .iter()
        .find(|(key, _)| key == &meta.key)
        .map(|(_, program)| program.clone());
    let activated_by = activated_by_json(program.as_deref());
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
                economics_version: matrix_economics_version(meta),
                priority: meta.priority,
                status: "suppressed".to_string(),
                value: None,
                adjustments: vec![],
                exclusion_group: meta.exclusion_group.clone(),
                suppressed_by: Some(suppressed_by.clone()),
                performance: None,
                trace: None,
                error: None,
                component: component.clone(),
                program: program.clone(),
                activated_by: activated_by.clone(),
                raw_value: None,
                transformations: vec![],
            };
        }
    }
    // A matrix whose structured activation gate cannot match the priced
    // product/loan is waterfall-inactive without paying the engine-eval cost.
    // This keeps warm-path scaling proportional to the matrices that can
    // actually apply rather than the whole catalog.
    if !gate_matches(meta, &ctx) {
        mspan.record("ok", true);
        return AdjustmentLine {
            matrix: meta.key.clone(),
            economics_version: matrix_economics_version(meta),
            priority: meta.priority,
            status: "inactive".to_string(),
            value: None,
            adjustments: vec![],
            exclusion_group: meta.exclusion_group.clone(),
            suppressed_by: None,
            performance: None,
            trace: None,
            error: None,
            component: component.clone(),
            program: program.clone(),
            activated_by: activated_by.clone(),
            raw_value: None,
            transformations: vec![],
        };
    }
    match rt.block_on(engine.evaluate_serialized(meta.key.as_str(), ctx.into(), opts)) {
        Ok(out) => {
            let result = &out["result"];
            let raw_value = result.get("value").and_then(Value::as_f64);
            let (value, transformations) = if let Some(raw) = raw_value {
                let (transformed, transformations) =
                    apply_matrix_mechanics(raw, meta.cap, meta.rounding.as_ref());
                (Some(transformed), transformations)
            } else {
                (None, Vec::new())
            };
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
            // but nothing matched. Suppression is handled before evaluation.
            let status = if adjustments.is_empty() {
                "inactive"
            } else {
                "applied"
            };
            AdjustmentLine {
                matrix: meta.key.clone(),
                economics_version: matrix_economics_version(meta),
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
                component: component.clone(),
                program: program.clone(),
                activated_by: activated_by.clone(),
                raw_value,
                transformations,
            }
        }
        Err(e) => {
            mspan.record("ok", false);
            AdjustmentLine {
                matrix: meta.key.clone(),
                economics_version: matrix_economics_version(meta),
                priority: meta.priority,
                status: "error".to_string(),
                value: None,
                adjustments: vec![],
                exclusion_group: meta.exclusion_group.clone(),
                suppressed_by: None,
                performance: None,
                trace: None,
                error: Some(e.to_string()),
                component,
                program,
                activated_by,
                raw_value: None,
                transformations: vec![],
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::snapshot::MatrixMeta;

    fn meta() -> MatrixMeta {
        MatrixMeta {
            key: "matrix.test".into(),
            kind: "llpa".into(),
            product_code: None,
            priority: 100,
            exclusion_group: None,
            component: None,
            cap: None,
            rounding: None,
            activation_agencies: None,
            activation_investors: None,
            activation_purposes: None,
            activation_amortization: None,
            activation_loan_types: None,
        }
    }

    fn ctx() -> Value {
        json!({
            "product": {
                "agency": "fnma",
                "amortization": "fixed",
                "loanType": "conventional"
            },
            "loan": {"purpose": "purchase"}
        })
    }

    #[test]
    fn activation_gate_absent_dimensions_are_unconstrained() {
        assert!(gate_matches(&meta(), &json!({})));
    }

    #[test]
    fn activation_gate_matches_agency() {
        let mut meta = meta();
        meta.activation_agencies = Some(vec!["fnma".into()]);
        assert!(gate_matches(&meta, &ctx()));

        let mut other = ctx();
        other["product"]["agency"] = json!("fhlmc");
        assert!(!gate_matches(&meta, &other));
    }

    #[test]
    fn activation_gate_ands_purpose_amortization_and_loan_type() {
        let mut meta = meta();
        meta.activation_purposes = Some(vec!["purchase".into(), "rateTermRefi".into()]);
        meta.activation_amortization = Some(vec!["fixed".into()]);
        meta.activation_loan_types = Some(vec!["conventional".into()]);
        assert!(gate_matches(&meta, &ctx()));

        let mut purpose = ctx();
        purpose["loan"]["purpose"] = json!("cashOutRefi");
        assert!(!gate_matches(&meta, &purpose));

        let mut amortization = ctx();
        amortization["product"]["amortization"] = json!("arm");
        assert!(!gate_matches(&meta, &amortization));

        let mut loan_type = ctx();
        loan_type["product"]["loanType"] = json!("fha");
        assert!(!gate_matches(&meta, &loan_type));
    }

    #[test]
    fn activation_gate_matches_investor() {
        let mut meta = meta();
        meta.activation_investors = Some(vec!["harborview-financial".into()]);
        let mut investor = ctx();
        investor["product"]["investor"] = json!("harborview-financial");
        assert!(gate_matches(&meta, &investor));
        investor["product"]["investor"] = json!("other-investor");
        assert!(!gate_matches(&meta, &investor));
        assert!(!gate_matches(&meta, &ctx()));
    }

    #[test]
    fn activation_gate_missing_constrained_fact_cannot_match() {
        let mut meta = meta();
        meta.activation_purposes = Some(vec!["purchase".into()]);
        assert!(!gate_matches(&meta, &json!({"product": {}})));

        meta.activation_purposes = Some(vec![]);
        assert!(
            !gate_matches(&meta, &ctx()),
            "an empty allow-list matches nothing"
        );
    }
}
