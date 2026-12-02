//! Lender margin configuration (MPE-398): the uniform points spread
//! between market-anchored par pricing and offered pricing, subtracted
//! from every generated rate sheet cell at generation time.
//!
//! Resolution order: `products.margin` when set, else the
//! `pricing_settings.lenderMargin` row, else [`DEFAULT_MARGIN`]. Tenancy
//! is not a platform primitive, so margins are global + per-product only.

use sqlx::PgPool;

use crate::error::AppError;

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
pub async fn global_margin(pool: &PgPool) -> Result<f64, AppError> {
    let value: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT value FROM pricing_settings WHERE key = 'lenderMargin'")
            .fetch_optional(pool)
            .await?;
    Ok(value
        .and_then(|v| v.as_f64())
        .filter(|v| v.is_finite())
        .unwrap_or(DEFAULT_MARGIN))
}

/// The effective margin for one product: its override when set, else the
/// global default.
pub async fn margin_for(pool: &PgPool, product_code: &str) -> Result<f64, AppError> {
    let override_margin: Option<f64> =
        sqlx::query_scalar("SELECT margin FROM products WHERE code = $1")
            .bind(product_code)
            .fetch_optional(pool)
            .await?
            .flatten();
    match override_margin {
        Some(m) => Ok(m),
        None => global_margin(pool).await,
    }
}
