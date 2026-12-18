//! One-shot, idempotent reconstruction of legacy importer sheets.
//!
//! MPE-137 imports wrote single-rate-at-par artifacts. MPEx is a sample
//! project, so MPE-408 deliberately rewrites those importer-owned rows into
//! the modern full ladder shape to make historical `asOf` pricing useful in
//! dev/test data. Products without a rate source remain manual and are not
//! candidates.

use std::collections::{BTreeSet, HashSet};

use serde::Serialize;
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit::{self, Actor};
use crate::error::AppError;
use crate::pricing::curve::generate_ladder;
use crate::pricing::settings as pricing_settings;
use crate::rules::rate_sheet::RateSheetSpec;

const ACTOR_SUB: &str = "rate-sheet-legacy-backfill";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackfillOutcome {
    /// Rows considered before checking their exact shape. Duplicates are
    /// possible because each product has many published revisions.
    pub candidate_rows: usize,
    pub updated_rows: usize,
    pub updated_keys: Vec<String>,
    pub skipped_rows: usize,
}

struct CandidateRow {
    id: Uuid,
    key: String,
    status: String,
    spec: Value,
    import_linked: bool,
    // Populated in memory from the dev working catalog — the rate source and
    // margin live in versioned product specs, not relational columns.
    mnd_label: Option<String>,
    base_product_code: Option<String>,
    rate_adjustment: f64,
    margin: Option<f64>,
}

/// The legacy importer shape is exactly one rate, the original 30-day lock
/// term, and one price at par. Anything malformed, sparse in another shape,
/// already full, or hand-priced away from par is not ours to rewrite.
fn legacy_anchor(spec: &Value) -> Option<f64> {
    const LEGACY_LOCK_TERM_DAYS: u32 = 30;

    let parsed = RateSheetSpec::parse(spec).ok()?;
    if parsed.rates.len() != 1
        || parsed.lock_terms != [LEGACY_LOCK_TERM_DAYS]
        || parsed.prices.len() != 1
    {
        return None;
    }
    let rate = parsed.rates[0];
    if parsed.price(rate, LEGACY_LOCK_TERM_DAYS) == Some(100.0) {
        Some(rate)
    } else {
        None
    }
}

/// Expand every importer-owned legacy single-cell sheet using the current
/// curve and the product's current effective margin. The function is safe
/// to run at every boot: rows receive `generated_spec`, so a second scan no
/// longer selects them.
///
/// This intentionally updates published rows. That violates normal artifact
/// immutability and is appropriate only because MPEx is sample/test data and
/// the user explicitly opted into synthetic historical ladders (MPE-408).
pub async fn backfill_legacy_ladders(pool: &PgPool) -> Result<BackfillOutcome, AppError> {
    let mut tx = pool.begin().await?;
    // Versioned catalog (MPE-450): rate source and margin live in the
    // versioned product spec. Join in memory against the dev working
    // resolution — the sheet rows are still relational, the catalog is not.
    let catalog: std::collections::HashMap<String, crate::rules::product::ProductSpec> =
        crate::rules::product::resolve_dev_specs(&mut *tx)
            .await?
            .into_iter()
            .collect();
    let rows: Vec<CandidateRow> = sqlx::query_as::<_, (Uuid, String, String, Value, bool)>(
        "SELECT s.id, s.key, s.status, s.spec,
                EXISTS(
                    SELECT 1 FROM rate_index_imports i
                    WHERE i.publication_id = s.publication_id
                ) AS import_linked
         FROM rate_sheets s
         WHERE s.generated_spec IS NULL
           AND jsonb_array_length(s.spec->'rates') = 1
           AND jsonb_array_length(s.spec->'lockTerms') = 1
         ORDER BY s.key, s.published_at NULLS LAST, s.created_at
         FOR UPDATE OF s",
    )
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|(id, key, status, spec, import_linked)| CandidateRow {
        id,
        key,
        status,
        spec,
        import_linked,
        mnd_label: None,
        base_product_code: None,
        rate_adjustment: 0.0,
        margin: None,
    })
    .collect();
    let rows: Vec<CandidateRow> = rows
        .into_iter()
        .filter_map(|mut row| {
            let spec = catalog.get(&row.key)?;
            if spec.mnd_label.is_none() && spec.base_product_code.is_none() {
                return None;
            }
            row.mnd_label = spec.mnd_label.clone();
            row.base_product_code = spec.base_product_code.clone();
            row.rate_adjustment = spec.rate_adjustment;
            row.margin = spec.margin;
            Some(row)
        })
        .collect();

    let curve = pricing_settings::curve_config(&mut *tx).await?;
    let global_margin = pricing_settings::global_margin(&mut *tx).await?;
    let baseline_lock_term = curve
        .lock_terms
        .iter()
        .find(|t| t.spread == 0.0)
        .map(|t| t.days)
        .unwrap_or(30);

    let mut updated_rows = 0usize;
    let mut updated_keys = BTreeSet::new();
    let mut skipped_rows = 0usize;

    // Published provenance is exact: an import row points at the publication
    // that stamped the sheet. Rows without that link (the mutable draft left
    // behind, or a later publication/promotion copy) are accepted only when
    // their key+anchor matches an import-linked legacy row. That inherits the
    // imported rate's provenance without touching same-shaped manual test
    // artifacts whose anchors did not come from an import.
    let prior_anchors = sqlx::query_as::<_, (String, f64)>(
        "SELECT s.key, (s.generated_meta->>'parRate')::double precision
         FROM rate_sheets s
         WHERE s.generated_meta->>'backfilled' = 'true'
           AND EXISTS(
               SELECT 1 FROM rate_index_imports i
               WHERE i.publication_id = s.publication_id
           )",
    )
    .fetch_all(&mut *tx)
    .await?;
    let mut import_anchors: HashSet<(String, u64)> = prior_anchors
        .into_iter()
        .map(|(key, rate)| (key, rate.to_bits()))
        .collect();
    for row in &rows {
        if row.import_linked {
            if let Some(rate) = legacy_anchor(&row.spec) {
                import_anchors.insert((row.key.clone(), rate.to_bits()));
            }
        }
    }

    for row in &rows {
        let Some(par_rate) = legacy_anchor(&row.spec) else {
            skipped_rows += 1;
            continue;
        };
        let import_derived = import_anchors.contains(&(row.key.clone(), par_rate.to_bits()));
        if !row.import_linked && !import_derived {
            skipped_rows += 1;
            continue;
        }
        let (source, adjustment) = if let Some(label) = &row.mnd_label {
            (format!("index:{label}"), 0.0)
        } else if let Some(base) = &row.base_product_code {
            (format!("base:{base}"), row.rate_adjustment)
        } else {
            skipped_rows += 1;
            continue;
        };
        let margin = row.margin.unwrap_or(global_margin);
        let ladder = generate_ladder(par_rate, margin, &curve).map_err(AppError::Conflict)?;
        let generated_meta = json!({
            "parRate": par_rate,
            "margin": margin,
            "source": source,
            "adjustment": adjustment,
            "baselineLockTermDays": baseline_lock_term,
            "importLinked": row.import_linked,
            "provenance": if row.import_linked {
                "rate-index-import"
            } else if row.status == "draft" {
                "rate-index-draft"
            } else {
                "rate-index-copy"
            },
            "backfilled": true,
            "backfill": "MPE-408 legacy-single-rate",
        });
        sqlx::query(
            "UPDATE rate_sheets
             SET spec = $2, generated_spec = $3, generated_meta = $4, updated_at = now()
             WHERE id = $1",
        )
        .bind(row.id)
        .bind(&ladder)
        .bind(&ladder)
        .bind(&generated_meta)
        .execute(&mut *tx)
        .await?;
        updated_rows += 1;
        updated_keys.insert(row.key.clone());
    }

    let updated_keys: Vec<String> = updated_keys.into_iter().collect();
    let outcome = BackfillOutcome {
        candidate_rows: rows.len(),
        updated_rows,
        updated_keys,
        skipped_rows,
    };

    if outcome.updated_rows > 0 {
        audit::record(
            &mut tx,
            Actor {
                sub: ACTOR_SUB.into(),
                email: None,
            },
            audit::Event {
                action: audit::action::RATE_SHEET_LEGACY_BACKFILL,
                artifact_table: Some("rate_sheets"),
                artifact_key: None,
                detail: json!({
                    "reason": "MPE-408 sample-project historical pricing backfill",
                    "candidateRows": outcome.candidate_rows,
                    "updatedRows": outcome.updated_rows,
                    "updatedKeys": outcome.updated_keys,
                    "skippedRows": outcome.skipped_rows,
                }),
            },
        )
        .await?;
    }

    tx.commit().await?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pricing::curve::CurveConfig;

    #[test]
    fn detects_only_exact_legacy_single_cell_shape() {
        let legacy = json!({
            "rates": [7.29],
            "lockTerms": [30],
            "prices": {"7.29:30": 100.0}
        });
        assert_eq!(legacy_anchor(&legacy), Some(7.29));

        let mut two_prices = legacy.clone();
        two_prices["prices"]["7.29:45"] = json!(99.75);
        assert_eq!(legacy_anchor(&two_prices), None);

        let mut wrong_term = legacy.clone();
        wrong_term["lockTerms"] = json!([45]);
        wrong_term["prices"] = json!({"7.29:45": 100.0});
        assert_eq!(legacy_anchor(&wrong_term), None);

        let mut hand_priced = legacy.clone();
        hand_priced["prices"]["7.29:30"] = json!(99.875);
        assert_eq!(legacy_anchor(&hand_priced), None);

        let full = generate_ladder(7.29, 1.0, &CurveConfig::default()).unwrap();
        assert_eq!(legacy_anchor(&full), None);
    }
}
