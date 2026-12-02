//! MPE-400: delta-shift preservation of manual rate-sheet cell edits.
//!
//! Index imports regenerate sheets from the pricing curve, which would
//! clobber hand-set prices — so user writes through the sheet endpoints are
//! captured as deltas off the generated curve baseline (`generated_spec`)
//! and reapplied onto each new ladder at import time. Overrides keyed to
//! cells whose absolute (rate, term) no longer exists in the shifted ladder
//! are dropped and reported in the import audit detail.

use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;

use crate::error::AppError;
use crate::rules::rate_sheet::{rate_key, RateSheetSpec};

/// Prices are 3-decimal; deltas rounding below half a milli-point mean the
/// user reverted to the curve exactly.
const REVERT_EPSILON: f64 = 0.0005;

pub fn round3(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn spec_price(spec: &Value, rate: f64, term: u32) -> Option<f64> {
    spec["prices"]
        .get(format!("{}:{}", rate_key(rate), term))
        .and_then(Value::as_f64)
}

fn set_spec_price(spec: &mut Value, rate: f64, term: u32, price: f64) {
    if let Some(prices) = spec["prices"].as_object_mut() {
        prices.insert(format!("{}:{}", rate_key(rate), term), Value::from(price));
    }
}

/// One user-written cell: `price` is `None` when the write unoffered the
/// combo (a null patch).
pub struct CellWrite {
    pub rate: f64,
    pub term: u32,
    pub price: Option<f64>,
}

/// Records override deltas for user-written cells against the draft's
/// generated baseline. Manual sheets have no baseline (`generated` = None)
/// and are never tracked. A null write always clears the override; a priced
/// write matching the baseline clears it too (the user reverted to the
/// curve). Cells with no baseline counterpart — structurally added rows —
/// can't be delta'd and are left untracked.
pub async fn record_cell_writes(
    ex: &mut PgConnection,
    product_code: &str,
    generated: Option<&Value>,
    cells: &[CellWrite],
) -> Result<(), AppError> {
    for cell in cells {
        let delta = match (cell.price, generated) {
            (Some(p), Some(gen)) => {
                spec_price(gen, cell.rate, cell.term).map(|b| round3(p) - round3(b))
            }
            _ => None,
        };
        match delta {
            Some(d) if d.abs() >= REVERT_EPSILON => {
                sqlx::query(
                    "INSERT INTO rate_sheet_cell_overrides
                         (product_code, rate, lock_term_days, delta)
                     VALUES ($1, $2, $3, $4)
                     ON CONFLICT (product_code, rate, lock_term_days)
                     DO UPDATE SET delta = EXCLUDED.delta, updated_at = now()",
                )
                .bind(product_code)
                .bind(cell.rate)
                .bind(cell.term as i32)
                .bind(d)
                .execute(&mut *ex)
                .await?;
            }
            _ => {
                sqlx::query(
                    "DELETE FROM rate_sheet_cell_overrides
                     WHERE product_code = $1 AND rate = $2 AND lock_term_days = $3",
                )
                .bind(product_code)
                .bind(cell.rate)
                .bind(cell.term as i32)
                .execute(&mut *ex)
                .await?;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DroppedOverride {
    pub rate: f64,
    pub lock_term_days: u32,
    pub delta: f64,
}

#[derive(Debug, Default)]
pub struct ApplyOutcome {
    pub applied: usize,
    pub dropped: Vec<DroppedOverride>,
}

/// Reapplies a product's stored deltas onto a freshly generated ladder
/// (mutating `spec`), dropping overrides whose absolute cells fell out of
/// the shifted ladder. Runs inside the import transaction, so a failed
/// import never loses override state.
pub async fn apply_overrides(
    ex: &mut PgConnection,
    product_code: &str,
    spec: &mut Value,
) -> Result<ApplyOutcome, AppError> {
    let rows = sqlx::query_as::<_, (f64, i32, f64)>(
        "SELECT rate, lock_term_days, delta FROM rate_sheet_cell_overrides
         WHERE product_code = $1 ORDER BY rate, lock_term_days",
    )
    .bind(product_code)
    .fetch_all(&mut *ex)
    .await?;
    if rows.is_empty() {
        return Ok(ApplyOutcome::default());
    }

    let parsed = RateSheetSpec::parse(spec).map_err(|e| {
        AppError::Internal(anyhow::anyhow!("generated ladder failed to re-parse: {e}"))
    })?;
    let mut outcome = ApplyOutcome::default();
    for (rate, term, delta) in rows {
        let term = term as u32;
        let in_ladder = parsed.rates.iter().any(|r| rate_key(*r) == rate_key(rate))
            && parsed.lock_terms.contains(&term);
        match in_ladder.then(|| spec_price(spec, rate, term)).flatten() {
            Some(baseline) => {
                set_spec_price(spec, rate, term, round3(baseline + delta));
                outcome.applied += 1;
            }
            None => {
                sqlx::query(
                    "DELETE FROM rate_sheet_cell_overrides
                     WHERE product_code = $1 AND rate = $2 AND lock_term_days = $3",
                )
                .bind(product_code)
                .bind(rate)
                .bind(term as i32)
                .execute(&mut *ex)
                .await?;
                outcome.dropped.push(DroppedOverride {
                    rate,
                    lock_term_days: term,
                    delta,
                });
            }
        }
    }
    Ok(outcome)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverrideRow {
    pub rate: f64,
    pub lock_term_days: u32,
    pub delta: f64,
}

/// The product's stored overrides, for the sheet detail endpoint (the grid
/// editor marks these cells).
pub async fn list_for_product(
    ex: &mut PgConnection,
    product_code: &str,
) -> Result<Vec<OverrideRow>, AppError> {
    let rows = sqlx::query_as::<_, (f64, i32, f64)>(
        "SELECT rate, lock_term_days, delta FROM rate_sheet_cell_overrides
         WHERE product_code = $1 ORDER BY rate, lock_term_days",
    )
    .bind(product_code)
    .fetch_all(&mut *ex)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(rate, term, delta)| OverrideRow {
            rate,
            lock_term_days: term as u32,
            delta,
        })
        .collect())
}
