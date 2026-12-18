//! MND daily rate-index import (MPE-137): fetch the index page, parse the
//! six base rates, resolve each product's sheet (base via `mnd_label`,
//! derived via `base_product_code` + `rate_adjustment`), then write drafts
//! and stamp a rate-sheets-scoped publication — all in one transaction.
//! The same `import` backs the manual endpoint and the daily scheduler.

pub mod backfill;
pub mod parser;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use chrono::{DateTime, NaiveTime, Utc};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit::{self, Actor};
use crate::error::AppError;
use crate::pricing::curve::{generate_ladder, CurveConfig};
use crate::pricing::settings as pricing_settings;
use crate::rules::publish::{self, Publication};

/// Default index page — overridable via `RATE_INDEX_URL` (tests point it
/// at a stub server).
pub const DEFAULT_URL: &str = "https://www.mortgagenewsdaily.com/mortgage-rates/mnd";
/// Scheduled imports are attributed to this synthetic actor.
pub const SCHEDULER_SUB: &str = "rate-index-scheduler";
/// The index page is plain HTML but sits behind CDN bot filtering — a
/// browser UA is what the page expects.
const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) \
    AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

/// Sanity bound for an imported or derived rate.
const MAX_RESOLVED_RATE: f64 = 25.0;

/// Where the index lives and how long a fetch may take.
#[derive(Debug, Clone)]
pub struct IndexSettings {
    pub url: String,
    pub timeout: Duration,
}

/// One product's resolved sheet.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedSheet {
    pub product_code: String,
    /// Final note rate anchoring the sheet's ladder (the par rate).
    pub rate: f64,
    /// `index:<label>` for base products; `base:<code>` for derived ones.
    pub source: String,
    /// The adjustment applied for derived products (0 for base products).
    pub adjustment: f64,
    /// Effective lender margin in points subtracted from every generated
    /// cell — the product's override when set, else the global default.
    pub margin: f64,
}

/// What `resolve` made of the catalog for one fetched index.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveOutcome {
    pub sheets: Vec<ResolvedSheet>,
    /// Products with no rate source — their sheets stay manual.
    pub skipped: Vec<String>,
    /// Index labels no product maps to (informational).
    pub unmapped: Vec<String>,
}

/// Resolves the catalog against a fetched index. Base products take their
/// `mnd_label` rate directly; derived products take their base product's
/// rate + `rate_adjustment`. A derived product pointing at a non-index
/// base is a config error (the rate-config endpoint can't create one, but
/// direct SQL can) — it fails the resolve rather than silently skip.
pub async fn resolve(
    ex: &mut sqlx::PgConnection,
    rates: &BTreeMap<String, f64>,
) -> Result<ResolveOutcome, AppError> {
    // Versioned catalog (MPE-450): generation reads the dev-lane working
    // resolution inside the caller's transaction so it observes any writes
    // already in that transaction. Only active products generate sheets —
    // deactivation stops generation at the next publish exactly as it stops
    // evaluation.
    type RateSourceRow = (String, Option<String>, Option<String>, f64, Option<f64>);
    let products: Vec<RateSourceRow> = crate::rules::product::resolve_dev_specs(&mut *ex)
        .await?
        .into_iter()
        .filter(|(_, spec)| spec.active)
        .map(|(code, spec)| {
            (
                code,
                spec.mnd_label,
                spec.base_product_code,
                spec.rate_adjustment,
                spec.margin,
            )
        })
        .collect();
    let global_margin = pricing_settings::global_margin(&mut *ex).await?;
    let effective_margin = |override_margin: Option<f64>| override_margin.unwrap_or(global_margin);

    // Pass 1: base products anchor to their index label.
    let mut base_rates: HashMap<String, f64> = HashMap::new();
    let mut mapped: HashSet<String> = HashSet::new();
    for (code, mnd_label, _, _, _) in &products {
        if let Some(label) = mnd_label {
            let rate = *rates.get(label.as_str()).ok_or_else(|| {
                AppError::BadGateway(format!(
                    "product {code} maps to {label:?} but the index did not return it"
                ))
            })?;
            base_rates.insert(code.clone(), rate);
            mapped.insert(label.clone());
        }
    }

    // Pass 2: emit sheets — base first, derived off the base map, manual
    // skipped.
    let mut sheets = Vec::new();
    let mut skipped = Vec::new();
    for (code, mnd_label, base, adjustment, margin) in products {
        if let Some(label) = mnd_label {
            sheets.push(ResolvedSheet {
                rate: rates[label.as_str()],
                product_code: code,
                source: format!("index:{label}"),
                adjustment: 0.0,
                margin: effective_margin(margin),
            });
        } else if let Some(base) = base {
            let rate = base_rates.get(&base).copied().ok_or_else(|| {
                AppError::Conflict(format!(
                    "product {code} derives from {base}, which is not an index product"
                ))
            })? + adjustment;
            if !(0.0..MAX_RESOLVED_RATE).contains(&rate) {
                return Err(AppError::Conflict(format!(
                    "product {code} resolves to {rate} (base + {adjustment}) — out of range"
                )));
            }
            sheets.push(ResolvedSheet {
                product_code: code,
                rate,
                source: format!("base:{base}"),
                adjustment,
                margin: effective_margin(margin),
            });
        } else {
            skipped.push(code);
        }
    }

    let unmapped = parser::INDEX_LABELS
        .iter()
        .filter(|l| !mapped.contains(**l))
        .map(|l| (*l).to_string())
        .collect();
    Ok(ResolveOutcome {
        sheets,
        skipped,
        unmapped,
    })
}

/// What one fetch produced, pre-parse.
pub struct Fetched {
    pub html: String,
    pub content_hash: String,
    pub fetched_at: DateTime<Utc>,
}

/// GETs the index page. Any transport/status failure is a 502 — the
/// upstream source misbehaving is not a client error.
pub async fn fetch_index(settings: &IndexSettings) -> Result<Fetched, AppError> {
    let client = reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(settings.timeout)
        .build()
        .map_err(|e| AppError::Internal(e.into()))?;
    let res = client
        .get(&settings.url)
        .send()
        .await
        .map_err(|e| AppError::BadGateway(format!("rate index fetch failed: {e}")))?;
    if !res.status().is_success() {
        return Err(AppError::BadGateway(format!(
            "rate index returned HTTP {}",
            res.status()
        )));
    }
    let html = res
        .text()
        .await
        .map_err(|e| AppError::BadGateway(format!("rate index body read failed: {e}")))?;
    let content_hash = Sha256::digest(html.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    Ok(Fetched {
        html,
        content_hash,
        fetched_at: Utc::now(),
    })
}

/// The sheet spec an import writes: a full market-anchored ladder off the
/// product's par rate with the lender margin subtracted from every cell.
/// Replaces the MPE-137 single-rate-at-par sheet (MPE-399).
pub fn sheet_ladder_spec(
    par_rate: f64,
    margin: f64,
    curve: &CurveConfig,
) -> Result<Value, AppError> {
    generate_ladder(par_rate, margin, curve).map_err(AppError::Conflict)
}

/// Compact summary of a generated ladder for the import preview — enough
/// to sanity-check the day''s sheets without shipping 100 cells per product.
pub fn ladder_summary(spec: &Value) -> Value {
    let rates = spec["rates"].as_array();
    let (min, max, count) = match rates {
        Some(rs) if !rs.is_empty() => (
            rs.first().cloned().unwrap_or(Value::Null),
            rs.last().cloned().unwrap_or(Value::Null),
            rs.len(),
        ),
        _ => (Value::Null, Value::Null, 0),
    };
    json!({
        "rateCount": count,
        "minRate": min,
        "maxRate": max,
        "lockTerms": spec["lockTerms"],
        "cellCount": spec["prices"].as_object().map(|p| p.len()).unwrap_or(0),
    })
}

/// The full import: fetch → parse → resolve → upsert drafts → scoped
/// publish → provenance + audit, atomic in one transaction. An unchanged
/// re-import still records `rate_index_imports` but stamps no publication.
#[tracing::instrument(
    name = "rate_index.import",
    skip(pool, actor, settings),
    fields(sheets = tracing::field::Empty, publication = tracing::field::Empty)
)]
pub async fn import(
    pool: &PgPool,
    actor: &Actor,
    settings: &IndexSettings,
) -> Result<PublicationOutcome, AppError> {
    let fetched = fetch_index(settings).await?;
    let rates = parser::parse_index(&fetched.html).map_err(AppError::BadGateway)?;

    let mut tx = pool.begin().await?;
    let outcome = resolve(&mut tx, &rates).await?;
    if outcome.sheets.is_empty() {
        return Err(AppError::Conflict(
            "no products resolve against the index — configure mnd_label or base_product_code"
                .into(),
        ));
    }

    let curve = pricing_settings::curve_config(&mut *tx).await?;
    let mut overrides_applied = 0usize;
    let mut overrides_dropped: Vec<serde_json::Value> = Vec::new();
    for sheet in &outcome.sheets {
        let generated = sheet_ladder_spec(sheet.rate, sheet.margin, &curve)?;
        // MPE-400: reapply hand-set cell deltas onto the fresh ladder so the
        // import preserves manual edits; overrides whose cells fell out of
        // the shifted ladder are dropped and reported in the audit detail.
        let mut spec = generated.clone();
        let applied =
            crate::overrides::apply_overrides(&mut tx, &sheet.product_code, &mut spec).await?;
        overrides_applied += applied.applied;
        overrides_dropped.extend(applied.dropped.iter().map(|d| {
            json!({
                "productCode": sheet.product_code,
                "rate": d.rate,
                "lockTermDays": d.lock_term_days,
                "delta": d.delta,
            })
        }));
        let baseline_lock_term = curve
            .lock_terms
            .iter()
            .find(|t| t.spread == 0.0)
            .map(|t| t.days)
            .unwrap_or(30);
        let generated_meta = json!({
            "parRate": sheet.rate,
            "margin": sheet.margin,
            "source": sheet.source,
            "adjustment": sheet.adjustment,
            "baselineLockTermDays": baseline_lock_term,
        });
        sqlx::query(
            "INSERT INTO rate_sheets (key, status, spec, generated_spec, generated_meta)
             VALUES ($1, 'draft', $2, $3, $4)
             ON CONFLICT (key) WHERE status = 'draft'
             DO UPDATE SET spec = EXCLUDED.spec,
                           generated_spec = EXCLUDED.generated_spec,
                           generated_meta = EXCLUDED.generated_meta,
                           updated_at = now()",
        )
        .bind(&sheet.product_code)
        .bind(&spec)
        .bind(&generated)
        .bind(&generated_meta)
        .execute(&mut *tx)
        .await?;
    }

    let label = format!("MND index {}", fetched.fetched_at.format("%Y-%m-%d"));
    let publication = publish::publish_rate_sheets(&mut tx, &label, actor.clone()).await?;
    let publication_id = publication.as_ref().map(|p| p.id);

    let import_id: Uuid = sqlx::query_scalar(
        "INSERT INTO rate_index_imports
             (fetched_at, source_url, content_hash, rates, imported_by, publication_id)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(fetched.fetched_at)
    .bind(&settings.url)
    .bind(&fetched.content_hash)
    .bind(serde_json::to_value(&rates).unwrap_or_default())
    .bind(&actor.sub)
    .bind(publication_id)
    .fetch_one(&mut *tx)
    .await?;

    audit::record(
        &mut tx,
        actor.clone(),
        audit::Event {
            action: audit::action::RATE_INDEX_IMPORT,
            artifact_table: Some("rate_index_imports"),
            artifact_key: Some(import_id.to_string()),
            detail: json!({
                "sourceUrl": settings.url,
                "contentHash": fetched.content_hash,
                "rates": rates,
                "sheets": outcome.sheets,
                "skipped": outcome.skipped,
                "publicationId": publication_id,
                "overridesApplied": overrides_applied,
                "overridesDropped": overrides_dropped,
            }),
        },
    )
    .await?;
    tx.commit().await?;

    tracing::Span::current()
        .record("sheets", outcome.sheets.len())
        .record(
            "publication",
            tracing::field::display(
                publication_id
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "none".into()),
            ),
        );
    Ok(PublicationOutcome {
        import_id,
        fetched_at: fetched.fetched_at,
        content_hash: fetched.content_hash,
        rates,
        outcome,
        publication,
    })
}

/// What an import produced — rendered by the endpoint, logged by the
/// scheduler.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicationOutcome {
    pub import_id: Uuid,
    pub fetched_at: DateTime<Utc>,
    pub content_hash: String,
    pub rates: BTreeMap<String, f64>,
    #[serde(flatten)]
    pub outcome: ResolveOutcome,
    pub publication: Option<Publication>,
}

/// Parses `RATE_INDEX_DAILY_AT` ("HH:MM", UTC).
pub fn parse_daily_at(s: &str) -> Result<NaiveTime, AppError> {
    NaiveTime::parse_from_str(s.trim(), "%H:%M")
        .map_err(|_| AppError::BadRequest(format!("RATE_INDEX_DAILY_AT must be HH:MM, got {s:?}")))
}

/// Seconds from `now` until the next `at` (UTC) — always positive.
pub fn secs_until_daily(now: DateTime<Utc>, at: NaiveTime) -> u64 {
    let today = now.date_naive().and_time(at);
    let next = if today > now.naive_utc() {
        today
    } else {
        today + chrono::Duration::days(1)
    };
    (next - now.naive_utc()).num_seconds().max(1) as u64
}

/// The daily loop: sleep until the next UTC wall-clock time, run the same
/// import the endpoint runs, log and continue on failure — a bad fetch or
/// a changed page must never take the API down.
pub async fn run_daily(pool: PgPool, settings: IndexSettings, at: NaiveTime) {
    let actor = Actor {
        sub: SCHEDULER_SUB.into(),
        email: None,
    };
    loop {
        let wait = secs_until_daily(Utc::now(), at);
        tracing::info!(at = %at, wait_secs = wait, "rate-index scheduler: next import");
        tokio::time::sleep(Duration::from_secs(wait)).await;
        match import(&pool, &actor, &settings).await {
            Ok(out) => tracing::info!(
                sheets = out.outcome.sheets.len(),
                publication = ?out.publication.as_ref().map(|p| p.id),
                "scheduled rate-index import complete"
            ),
            Err(e) => tracing::error!(error = %e, "scheduled rate-index import failed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sheet_ladder_spec_is_valid_grid_off_index_par() {
        let spec = sheet_ladder_spec(7.29, 1.0, &CurveConfig::default()).unwrap();
        let parsed = crate::rules::rate_sheet::RateSheetSpec::parse(&spec).unwrap();
        assert!(parsed.rates.len() >= 23, "full eighths ladder");
        assert_eq!(parsed.lock_terms, vec![15, 30, 45, 60]);
        // Off-grid par 7.29: 7.25 sits 0.04 below par — 0.32 of the first
        // buydown step (0.40), so 100 - 0.128 - margin(1.0).
        let price = parsed.price(7.25, 30).unwrap();
        assert!((price - (100.0 - 0.32 * 0.40 - 1.0)).abs() < 0.001);
    }

    #[test]
    fn daily_at_parses_and_rejects() {
        assert_eq!(
            parse_daily_at("14:30").unwrap(),
            NaiveTime::from_hms_opt(14, 30, 0).unwrap()
        );
        assert!(parse_daily_at("25:00").is_err());
        assert!(parse_daily_at("2pm").is_err());
    }

    #[test]
    fn secs_until_daily_wraps_midnight() {
        let at = NaiveTime::from_hms_opt(14, 0, 0).unwrap();
        let before = DateTime::parse_from_rfc3339("2026-01-01T13:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(secs_until_daily(before, at), 3600);
        let after = DateTime::parse_from_rfc3339("2026-01-01T14:00:01Z")
            .unwrap()
            .with_timezone(&Utc);
        assert_eq!(secs_until_daily(after, at), 86399);
    }
}
