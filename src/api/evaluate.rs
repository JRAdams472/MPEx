use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use zen_engine::DecisionEngine;

use crate::api::AppState;
use crate::auth::Principal;
use crate::domain::loan::LoanScenario;
use crate::error::AppError;
use crate::pricing::eligibility::{evaluate_eligibility, EvalRevision};
use crate::pricing::pipeline::{evaluate_pricing, PricingParams};
use crate::pricing::search::{
    evaluate_product_search, ExecutionReduction, ProductSearchRequest, SearchResponseProfile,
};
use crate::rules::loader::{Env, Revision};

/// Resolve the request's `env` selector and enforce the principal's
/// permitted lanes (MPE-153). Omitted env = dev, the working lane; `Draft`
/// revisions always resolve dev (drafts exist nowhere else). Principals
/// with `permitted_envs` set get 403 outside their lanes.
fn resolve_env(
    env: Option<&str>,
    revision: Revision,
    principal: &Principal,
) -> Result<Env, AppError> {
    let env = if revision == Revision::Draft {
        Env::Dev
    } else {
        env.map(|e| Env::parse(e).ok_or_else(|| AppError::BadRequest(format!("unknown env {e:?}"))))
            .transpose()?
            .unwrap_or(Env::Dev)
    };
    if let Some(permitted) = &principal.permitted_envs {
        if !permitted.contains(env.as_str()) {
            return Err(AppError::Forbidden(format!(
                "environment '{}' is outside your permitted lanes",
                env.as_str()
            )));
        }
    }
    Ok(env)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateRequest {
    pub loan: Value,
    /// Revision selector: omitted = latest published (draft fallback),
    /// "draft", or an RFC3339 timestamp for historic evaluation.
    pub as_of: Option<String>,
    /// Environment lane: omitted = "dev" (the working lane). Only consulted
    /// for published-resolution revisions — "draft" is always the dev lane.
    pub env: Option<String>,
    #[serde(default)]
    pub trace: bool,
    /// Response shaping: omitted preserves the legacy behavior and includes
    /// the ineligible bucket; false returns only eligible products. When the
    /// bucket is included, each row carries every collected fail reason.
    pub include_ineligible: Option<bool>,
}

pub async fn eligibility(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<EvaluateRequest>,
) -> Result<Json<Value>, AppError> {
    // PII guard before the model parse: reject personal-data fields/values
    // outright — the loan model carries loan attributes only.
    crate::security::pii_guard::check_loan(&req.loan)?;
    LoanScenario::parse(&req.loan)
        .map_err(|e| AppError::BadRequest(format!("invalid loan model: {e}")))?;
    let revision = EvalRevision::parse(req.as_of.as_deref())?;
    let env = resolve_env(
        req.env.as_deref(),
        revision.to_loader_revision(),
        &principal,
    )?;

    // Resolve the full decision snapshot on the async runtime; evaluation
    // threads then run pure (no DB I/O inside the engine). Programs ride
    // the snapshot for overlay resolution (MPE-345).
    let snapshot = state
        .snapshots
        .snapshot_for(revision.to_loader_revision(), env)
        .await
        .map_err(AppError::Internal)?;
    let engine = DecisionEngine::default().with_loader(snapshot.loader.clone());

    let report = evaluate_eligibility(
        &state.pool,
        &snapshot,
        engine,
        &req.loan,
        revision,
        req.trace,
        req.include_ineligible.unwrap_or(true),
    )
    .await?;
    Ok(Json(serde_json::to_value(report).unwrap_or_default()))
}

/// Versioned multi-agency product search. Unlike legacy eligibility, product
/// dimensions and execution paths are candidate metadata injected per product;
/// commonFacts carry transaction facts only after selected-loan scalars are
/// lifted into constraints.
pub async fn product_search(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<ProductSearchRequest>,
) -> Result<Json<Value>, AppError> {
    let revision = EvalRevision::parse(req.as_of.as_deref())?;
    let env = resolve_env(
        req.env.as_deref(),
        revision.to_loader_revision(),
        &principal,
    )?;
    let snapshot = state
        .snapshots
        .snapshot_for(revision.to_loader_revision(), env)
        .await
        .map_err(AppError::Internal)?;
    let engine = DecisionEngine::default().with_loader(snapshot.loader.clone());
    let report = evaluate_product_search(&state.pool, &snapshot, engine, &req, revision).await?;
    Ok(Json(serde_json::to_value(report).unwrap_or_default()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductSearchRowRequest {
    /// Exact outcome key returned by product search, for example
    /// `FNMA30:du@homeReady`. The key is stable within one immutable revision.
    pub key: String,
    /// The original product-search request. The server forces audit shaping,
    /// includes ineligible evidence, disables response reduction, and narrows
    /// only catalog selection; facts, overrides, underwriting inputs, revision,
    /// and pricing inputs remain exactly caller-supplied.
    pub search: ProductSearchRequest,
    /// Recompute this row with decision/pricing traces. Trace is deliberately
    /// opt-in and confined to the drill-down path.
    #[serde(default)]
    pub trace: bool,
}

fn parse_outcome_key(key: &str) -> Result<(String, Option<String>), AppError> {
    let identity = key.split('@').next().unwrap_or(key);
    if identity.trim().is_empty() {
        return Err(AppError::BadRequest(
            "key must be a non-empty product-search outcome key".into(),
        ));
    }
    if let Some((product, path)) = identity.split_once(':') {
        if product.is_empty() || path.is_empty() {
            return Err(AppError::BadRequest(format!(
                "malformed product-search outcome key {key:?}"
            )));
        }
        Ok((product.to_string(), Some(path.to_string())))
    } else {
        Ok((identity.to_string(), None))
    }
}

/// Exact-row audit drill-down for compact shopping responses. The original
/// request is nested rather than reshaped by the client; narrowing product and
/// execution path is a catalog filter only and cannot alter the row's inputs.
pub async fn product_search_row(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<ProductSearchRowRequest>,
) -> Result<Json<Value>, AppError> {
    let (product_code, execution_path) = parse_outcome_key(&req.key)?;
    let mut search = req.search;
    search.constraints.products = vec![product_code.clone()];
    search.constraints.execution_paths = execution_path.clone().into_iter().collect();
    search.response_profile = SearchResponseProfile::Audit;
    search.execution_reduction = ExecutionReduction::None;
    search.include_ineligible = Some(true);
    search.trace = req.trace;

    let revision = EvalRevision::parse(search.as_of.as_deref())?;
    let env = resolve_env(
        search.env.as_deref(),
        revision.to_loader_revision(),
        &principal,
    )?;
    let snapshot = state
        .snapshots
        .snapshot_for(revision.to_loader_revision(), env)
        .await
        .map_err(AppError::Internal)?;
    let engine = DecisionEngine::default().with_loader(snapshot.loader.clone());
    let report = evaluate_product_search(&state.pool, &snapshot, engine, &search, revision).await?;
    let report_value = serde_json::to_value(&report).unwrap_or_default();
    let row = report_value
        .get("results")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("key") == Some(&json!(req.key)))
        })
        .cloned()
        .ok_or_else(|| {
            AppError::NotFound(format!(
                "product-search row {} was not produced by the supplied request",
                req.key
            ))
        })?;

    Ok(Json(json!({
        "key": req.key,
        "responseProfile": "audit",
        "revision": report_value.get("revision").cloned().unwrap_or(Value::Null),
        "mode": report_value.get("mode").cloned().unwrap_or(Value::Null),
        "trace": req.trace,
        "row": row,
        "searchSummary": report_value.get("summary").cloned().unwrap_or(Value::Null),
        "selection": {
            "product": product_code,
            "executionPath": execution_path,
        }
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PricingRequest {
    pub loan: Value,
    /// Product codes to price (eligibility is a prior, separate call).
    /// Unlisted products are never priced.
    #[serde(default)]
    pub products: Vec<String>,
    /// Pin pricing to one rate; omitted = a line per offered rate.
    pub rate: Option<f64>,
    /// Lock term in days; falls back to loan.scenario.lockTermDays, then the
    /// sheet's shortest term.
    pub lock_term_days: Option<u32>,
    pub as_of: Option<String>,
    /// Environment lane: omitted = "dev"; ignored for revision "draft".
    pub env: Option<String>,
    #[serde(default)]
    pub trace: bool,
}

/// Full pricing pass: rate-sheet base price, then applicable LLPA matrices.
/// Responses memoize on (snapshot fingerprint, loan, products, rate, term,
/// trace) — evaluation is a pure function of those, and a publish bumps the
/// fingerprint so stale entries never serve.
pub async fn pricing(
    State(state): State<AppState>,
    principal: Principal,
    Json(req): Json<PricingRequest>,
) -> Result<Json<Value>, AppError> {
    crate::security::pii_guard::check_loan(&req.loan)?;
    LoanScenario::parse(&req.loan)
        .map_err(|e| AppError::BadRequest(format!("invalid loan model: {e}")))?;
    let revision = EvalRevision::parse(req.as_of.as_deref())?;
    let env = resolve_env(
        req.env.as_deref(),
        revision.to_loader_revision(),
        &principal,
    )?;
    let snapshot = state
        .snapshots
        .snapshot_for(revision.to_loader_revision(), env)
        .await
        .map_err(AppError::Internal)?;

    let mut products = req.products.clone();
    products.sort();
    products.dedup();
    let memo_key = format!(
        "{}|{}|{}|{:?}|{:?}|{}",
        snapshot.fingerprint,
        req.loan,
        products.join(","),
        req.rate,
        req.lock_term_days,
        req.trace
    );
    if let Some(hit) = state.snapshots.memo_get(&memo_key) {
        return Ok(Json((*hit).clone()));
    }

    let engine = DecisionEngine::default().with_loader(snapshot.loader.clone());
    let params = PricingParams {
        products: &products,
        rate: req.rate,
        lock_term_days: req.lock_term_days,
        trace: req.trace,
    };
    let report =
        evaluate_pricing(&state.pool, &snapshot, engine, &req.loan, &params, revision).await?;
    let body = serde_json::to_value(report).unwrap_or_default();
    state.snapshots.memo_put(memo_key, body.clone());
    Ok(Json(body))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidateExpressionRequest {
    pub expression: String,
    /// "standard" (default) or "unary" (decision-table cell expressions like `> 80`)
    pub kind: Option<String>,
}

pub async fn validate_expression(
    Json(req): Json<ValidateExpressionRequest>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_expression_source(&req.expression)?;
    let result = match req.kind.as_deref() {
        Some("unary") => zen_expression::compile_unary_expression(&req.expression)
            .map(|_| ())
            .map_err(|e| e.to_string()),
        _ => zen_expression::compile_expression(&req.expression)
            .map(|_| ())
            .map_err(|e| e.to_string()),
    };
    Ok(match result {
        Ok(()) => Json(json!({ "ok": true })),
        Err(error) => Json(json!({ "ok": false, "error": error })),
    })
}
