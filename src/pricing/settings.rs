//! Lender margin configuration (MPE-398): the uniform points spread
//! between market-anchored par pricing and offered pricing, subtracted
//! from every generated rate sheet cell at generation time.
//!
//! Resolution order: `products.margin` when set, else the
//! `pricing_settings.lenderMargin` row, else [`DEFAULT_MARGIN`]. Tenancy
//! is not a platform primitive, so margins are global + per-product only.

use sqlx::{Executor, PgPool, Postgres};

use crate::error::AppError;
use crate::pricing::curve::CurveConfig;

/// Fallback when no settings row exists (fresh databases before
/// migration-seeded rows, or a deleted key).
pub const DEFAULT_MARGIN: f64 = 1.0;

/// Bounds shared by the admin endpoints: finite, within ±5 points —
/// mirrors the rate_adjustment sanity bound.
pub fn validate_margin(margin: f64) -> Result<(), AppError> {
    if !margin.is_finite() || margin.abs() > 5.0 {
        return Err(AppError::BadRequest(
            "margin must be finite and within +/-5 points".into(),
        ));
    }
    Ok(())
}

/// The global default margin from `pricing_settings.lenderMargin`,
/// falling back to [`DEFAULT_MARGIN`] when the row is missing or
/// malformed (never fails the eval path over config drift).
pub async fn global_margin<'e, E>(ex: E) -> Result<f64, AppError>
where
    E: Executor<'e, Database = Postgres>,
{
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM pricing_settings WHERE key = 'lenderMargin'")
            .fetch_optional(ex)
            .await?;
    Ok(value
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or(DEFAULT_MARGIN))
}

/// The effective margin for one product: its versioned spec override when
/// set, else the global default. Resolves through the dev-lane working
/// catalog (MPE-450) — margin is part of the immutable product definition,
/// so a margin edit takes effect at publish like every other product change.
pub async fn margin_for(pool: &PgPool, product_code: &str) -> Result<f64, AppError> {
    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as(crate::rules::product::DEV_RESOLUTION_SQL)
            .fetch_all(pool)
            .await?;
    let override_margin = rows
        .into_iter()
        .find(|(key, _)| key == product_code)
        .and_then(|(key, spec)| {
            crate::rules::product::ProductSpec::parse(&spec, &format!("product:{key}"))
                .ok()
                .and_then(|parsed| parsed.margin)
        });
    match override_margin {
        Some(m) => Ok(m),
        None => global_margin(pool).await,
    }
}

/// The curve configuration from `pricing_settings.curveConfig`, falling
/// back to the compiled-in default when the row is missing, malformed, or
/// fails validation — a bad settings write must never break generation.
pub async fn curve_config<'e, E>(ex: E) -> Result<CurveConfig, AppError>
where
    E: Executor<'e, Database = Postgres>,
{
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM pricing_settings WHERE key = 'curveConfig'")
            .fetch_optional(ex)
            .await?;
    let Some(v) = value else {
        return Ok(CurveConfig::default());
    };
    match serde_json::from_value::<CurveConfig>(v) {
        Ok(c) if c.validate().is_ok() => Ok(c),
        _ => Ok(CurveConfig::default()),
    }
}
