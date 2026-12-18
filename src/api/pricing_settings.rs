//! Admin endpoints for lender margin configuration (MPE-398):
//! GET/PUT `/api/admin/pricing-settings` for the global default and
//! PUT `/api/admin/products/{code}/margin` for per-product overrides.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::AppState;
use crate::audit;
use crate::error::AppError;
use crate::pricing::settings as pricing_settings;

/// GET /api/admin/pricing-settings — the global margin plus every raw
/// settings row (forward-compatible with the phase-3 curve config).
pub async fn get(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let rows: Vec<(String, Value)> =
        sqlx::query_as("SELECT key, value FROM pricing_settings ORDER BY key")
            .fetch_all(&state.pool)
            .await?;
    Ok(Json(json!({
        "lenderMargin": pricing_settings::global_margin(&state.pool).await?,
        "settings": rows.into_iter().collect::<serde_json::Map<String, Value>>(),
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PricingSettingsRequest {
    pub lender_margin: f64,
}

/// PUT /api/admin/pricing-settings — set the global lender margin.
/// Products with their own override are unaffected; audited.
pub async fn put(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Json(req): Json<PricingSettingsRequest>,
) -> Result<Json<Value>, AppError> {
    pricing_settings::validate_margin(req.lender_margin)?;

    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "INSERT INTO pricing_settings (key, value) VALUES ('lenderMargin', $1)
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = now()",
    )
    .bind(json!(req.lender_margin))
    .execute(&mut *tx)
    .await?;
    audit::record(
        &mut tx,
        &principal,
        audit::Event {
            action: audit::action::PRICING_SETTINGS_PUT,
            artifact_table: Some("pricing_settings"),
            artifact_key: Some("lenderMargin".into()),
            detail: json!({ "lenderMargin": req.lender_margin }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "lenderMargin": req.lender_margin })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductMarginRequest {
    /// Points override for this product; null clears back to inheriting
    /// the global default.
    pub margin: Option<f64>,
}

/// PUT /api/admin/products/{code}/margin — set or clear a product's
/// margin override. Full replace; audited.
pub async fn put_product_margin(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(code): Path<String>,
    Json(req): Json<ProductMarginRequest>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&code)?;
    if let Some(m) = req.margin {
        pricing_settings::validate_margin(m)?;
    }

    let mut tx = state.pool.begin().await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM products WHERE code = $1)")
        .bind(&code)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(AppError::NotFound(format!("product {code}")));
    }
    // Versioned lifecycle (MPE-450): margin is part of the product
    // definition, so the write patches the draft working copy. It takes
    // effect in evaluation when the draft publishes.
    let Some((spec_json, _source)) =
        crate::api::product_admin::effective_spec(&mut tx, &code).await?
    else {
        return Err(AppError::NotFound(format!("product {code}")));
    };
    let mut spec =
        crate::rules::product::ProductSpec::parse(&spec_json, &format!("product:{code}"))
            .map_err(AppError::BadRequest)?;
    spec.margin = req.margin;
    let spec_json = spec.to_spec_json();
    crate::api::product_admin::upsert_draft(&mut tx, &code, &spec_json).await?;
    audit::record(
        &mut tx,
        &principal,
        audit::Event {
            action: audit::action::PRODUCT_MARGIN_PUT,
            artifact_table: Some("products"),
            artifact_key: Some(code.clone()),
            detail: json!({ "margin": req.margin }),
        },
    )
    .await?;
    tx.commit().await?;

    let effective = pricing_settings::margin_for(&state.pool, &code).await?;
    Ok(Json(json!({
        "code": code,
        "margin": req.margin,
        "effectiveMargin": effective,
    })))
}
