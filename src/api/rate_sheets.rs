use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::api::AppState;
use crate::error::AppError;
use crate::rules::rate_sheet::{rate_key, RateSheetSpec};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    /// Omitted or "draft" = working drafts; RFC3339 = the published snapshot
    /// as of that timestamp.
    pub as_of: Option<String>,
    /// Lane the published (asOf) view resolves in; omitted = dev (MPE-153).
    pub env: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    let env = super::parse_env(q.env.as_deref())?;
    let sheets = match super::parse_admin_as_of(q.as_of.as_deref())? {
        None => {
            let rows = sqlx::query_as::<_, (String, DateTime<Utc>, bool)>(
                "SELECT s.key, s.updated_at,
                        EXISTS (SELECT 1 FROM rate_sheets p
                                WHERE p.key = s.key AND p.status = 'published'
                                  AND p.env = 'dev')
                 FROM rate_sheets s WHERE s.status = 'draft' ORDER BY s.key",
            )
            .fetch_all(&state.pool)
            .await?;
            rows.into_iter()
                .map(|(key, updated_at, has_published)| {
                    json!({
                        "key": key,
                        "status": "draft",
                        "updatedAt": updated_at,
                        "hasPublished": has_published,
                    })
                })
                .collect::<Vec<_>>()
        }
        Some(ts) => {
            let rows = sqlx::query_as::<_, (String, Option<DateTime<Utc>>, Option<Uuid>)>(
                "SELECT DISTINCT ON (key) key, published_at, publication_id
                 FROM rate_sheets
                 WHERE status = 'published' AND published_at <= $1 AND env = $2
                 ORDER BY key, published_at DESC",
            )
            .bind(ts)
            .bind(env.as_str())
            .fetch_all(&state.pool)
            .await?;
            rows.into_iter()
                .map(|(key, published_at, publication_id)| {
                    json!({
                        "key": key,
                        "status": "published",
                        "publishedAt": published_at,
                        "publicationId": publication_id,
                    })
                })
                .collect()
        }
    };
    Ok(Json(json!({ "rateSheets": sheets })))
}

type SheetRow = (
    Uuid,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<Uuid>,
    Value,
    DateTime<Utc>,
    DateTime<Utc>,
    Option<Value>,
);

const ROW_COLS: &str =
    "id, key, status, published_at, publication_id, spec, created_at, updated_at, generated_meta";

fn row_json(
    (id, key, status, published_at, publication_id, spec, created_at, updated_at, generated_meta): SheetRow,
) -> Value {
    json!({
        "id": id,
        "key": key,
        "status": status,
        "publishedAt": published_at,
        "publicationId": publication_id,
        "spec": spec,
        "createdAt": created_at,
        "updatedAt": updated_at,
        "generatedMeta": generated_meta,
    })
}

pub async fn get(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&key)?;
    let draft = sqlx::query_as::<_, SheetRow>(&format!(
        "SELECT {ROW_COLS} FROM rate_sheets WHERE key = $1 AND status = 'draft'"
    ))
    .bind(&key)
    .fetch_optional(&state.pool)
    .await?;
    let published = sqlx::query_as::<_, SheetRow>(&format!(
        "SELECT {ROW_COLS} FROM rate_sheets
             WHERE key = $1 AND status = 'published' AND env = 'dev'
             ORDER BY published_at DESC LIMIT 1"
    ))
    .bind(&key)
    .fetch_optional(&state.pool)
    .await?;
    if draft.is_none() && published.is_none() {
        return Err(AppError::NotFound(format!("rate sheet {key}")));
    }

    let history =
        sqlx::query_as::<_, (Option<DateTime<Utc>>, Option<Uuid>, Option<String>, String)>(
            "SELECT s.published_at, s.publication_id, p.label, s.env
         FROM rate_sheets s LEFT JOIN publications p ON p.id = s.publication_id
         WHERE s.key = $1 AND s.status = 'published'
         ORDER BY s.published_at DESC",
        )
        .bind(&key)
        .fetch_all(&state.pool)
        .await?
        .into_iter()
        .map(|(published_at, publication_id, label, env)| {
            json!({
                "publishedAt": published_at,
                "publicationId": publication_id,
                "publicationLabel": label,
                "env": env,
            })
        })
        .collect::<Vec<_>>();

    let mut conn = state.pool.acquire().await?;
    let overrides = crate::overrides::list_for_product(&mut conn, &key).await?;

    Ok(Json(json!({
        "key": key,
        "draft": draft.map(row_json),
        "published": published.map(row_json),
        "history": history,
        "overrides": overrides,
    })))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpsertSheet {
    /// The full grid spec (PUT fully replaces the draft).
    pub spec: Value,
}

/// Upsert the mutable draft for `key` — normally the product code. Investor
/// catalogs may alternatively name a shared sheet through products.rate_sheet_key.
pub async fn put(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(key): Path<String>,
    Json(req): Json<UpsertSheet>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&key)?;
    super::validate::validate_spec_size(&req.spec, "spec")?;
    RateSheetSpec::parse(&req.spec).map_err(AppError::BadRequest)?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rate_sheet_keys WHERE key = $1)")
            .bind(&key)
            .fetch_one(&state.pool)
            .await?;
    if !exists {
        return Err(AppError::BadRequest(format!(
            "rate sheet key must be registered, got {key}"
        )));
    }

    let mut tx = state.pool.begin().await?;
    let row = sqlx::query_as::<_, SheetRow>(&format!(
        "INSERT INTO rate_sheets (key, status, spec)
             VALUES ($1, 'draft', $2)
             ON CONFLICT (key) WHERE status = 'draft'
             DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()
             RETURNING {ROW_COLS}"
    ))
    .bind(&key)
    .bind(&req.spec)
    .fetch_one(&mut *tx)
    .await?;

    // MPE-400: a user PUT rewrites prices by hand — capture the deltas off
    // the generated baseline so index reimports can preserve them.
    let generated: Option<Value> = sqlx::query_scalar(
        "SELECT generated_spec FROM rate_sheets WHERE key = $1 AND status = 'draft'",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    if generated.is_some() {
        let parsed = RateSheetSpec::parse(&req.spec).map_err(AppError::BadRequest)?;
        let cells: Vec<crate::overrides::CellWrite> = parsed
            .prices
            .iter()
            .filter_map(|(k, v)| {
                let (r, t) = k.split_once(':')?;
                Some(crate::overrides::CellWrite {
                    rate: r.parse().ok()?,
                    term: t.parse().ok()?,
                    price: v.as_f64(),
                })
            })
            .collect();
        crate::overrides::record_cell_writes(&mut tx, &key, generated.as_ref(), &cells).await?;
    }

    crate::audit::record(
        &mut tx,
        &principal,
        crate::audit::Event {
            action: crate::audit::action::ARTIFACT_PUT,
            artifact_table: Some("rate_sheets"),
            artifact_key: Some(key.clone()),
            detail: json!({
                "contentHash": crate::audit::content_hash(&req.spec),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(row_json(row)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PatchCells {
    /// Sparse price updates: `"<rate>:<lockTermDays>"` -> numeric price, or
    /// null to unoffer the combo (MPE-128). Rates/terms must already be
    /// listed — this endpoint never adds grid structure.
    pub cells: serde_json::Map<String, Value>,
}

/// Sparse cell updates against the current draft spec — the ops-friendly
/// alternative to full-spec PUT (MPE-128). 404 without a draft; never seeds
/// one from published.
pub async fn patch_cells(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(key): Path<String>,
    Json(req): Json<PatchCells>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&key)?;
    if req.cells.is_empty() {
        return Err(AppError::BadRequest("cells must be non-empty".into()));
    }

    let mut tx = state.pool.begin().await?;
    let row = sqlx::query_as::<_, SheetRow>(&format!(
        "SELECT {ROW_COLS} FROM rate_sheets WHERE key = $1 AND status = 'draft' FOR UPDATE"
    ))
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| AppError::NotFound(format!("draft rate sheet {key}")))?;

    let parsed =
        RateSheetSpec::parse(&row.5).map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;
    let mut spec_json = row.5.clone();
    let prices_json = spec_json
        .as_object_mut()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("draft spec is not an object")))?
        .entry("prices".to_string())
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("draft spec prices is not an object")))?;
    let mut patched: Vec<String> = Vec::with_capacity(req.cells.len());
    for (cell_id, value) in &req.cells {
        let (rate_s, term_s) = cell_id.split_once(':').ok_or_else(|| {
            AppError::BadRequest(format!(
                "cell id must be \"<rate>:<term>\", got {cell_id:?}"
            ))
        })?;
        // Normalize through the same rate_key rules as spec validation so
        // "6.50" and "6.5" collide identically here.
        let rate: f64 = rate_s.parse().map_err(|_| {
            AppError::BadRequest(format!("cell {cell_id:?} has a non-numeric rate"))
        })?;
        let term: u32 = term_s.parse().map_err(|_| {
            AppError::BadRequest(format!("cell {cell_id:?} has a non-integer term"))
        })?;
        if !parsed.rates.iter().any(|r| rate_key(*r) == rate_key(rate)) {
            return Err(AppError::BadRequest(format!(
                "cell {cell_id:?} references unlisted rate"
            )));
        }
        if !parsed.lock_terms.contains(&term) {
            return Err(AppError::BadRequest(format!(
                "cell {cell_id:?} references unlisted lock term"
            )));
        }
        // Store the normalized key — price() lookups use rate_key, so a raw
        // "6.50:30" insert would silently never match.
        let norm_id = format!("{}:{}", rate_key(rate), term);
        match value {
            Value::Null => {
                prices_json.remove(&norm_id);
            }
            Value::Number(n) if n.as_f64().is_some_and(f64::is_finite) => {
                prices_json.insert(norm_id.clone(), value.clone());
            }
            _ => {
                return Err(AppError::BadRequest(format!(
                    "cell {cell_id:?} value must be a finite number or null (remove)"
                )))
            }
        }
        patched.push(norm_id);
    }
    patched.sort_unstable();
    patched.dedup();

    // Re-check size and re-parse the patched spec so a PATCH'd draft is
    // identical to the equivalent full-spec PUT.
    super::validate::validate_spec_size(&spec_json, "spec")?;
    RateSheetSpec::parse(&spec_json).map_err(|e| AppError::Internal(anyhow::anyhow!(e)))?;

    let row = sqlx::query_as::<_, SheetRow>(&format!(
        "UPDATE rate_sheets SET spec = $2, updated_at = now()
         WHERE key = $1 AND status = 'draft' RETURNING {ROW_COLS}"
    ))
    .bind(&key)
    .bind(&spec_json)
    .fetch_one(&mut *tx)
    .await?;

    // MPE-400: capture the patched cells' deltas off the generated baseline
    // so index reimports preserve them (null patches clear the override).
    let generated: Option<Value> = sqlx::query_scalar(
        "SELECT generated_spec FROM rate_sheets WHERE key = $1 AND status = 'draft'",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    if generated.is_some() {
        let cells: Vec<crate::overrides::CellWrite> = req
            .cells
            .iter()
            .filter_map(|(cell_id, value)| {
                let (r, t) = cell_id.split_once(':')?;
                Some(crate::overrides::CellWrite {
                    rate: r.parse().ok()?,
                    term: t.parse().ok()?,
                    price: value.as_f64(),
                })
            })
            .collect();
        crate::overrides::record_cell_writes(&mut tx, &key, generated.as_ref(), &cells).await?;
    }

    crate::audit::record(
        &mut tx,
        &principal,
        crate::audit::Event {
            action: crate::audit::action::ARTIFACT_PUT,
            artifact_table: Some("rate_sheets"),
            artifact_key: Some(key.clone()),
            detail: json!({
                "patch": true,
                "cells": patched,
                "contentHash": crate::audit::content_hash(&spec_json),
            }),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(row_json(row)))
}

/// Deletes the draft only; published history is immutable and stays.
pub async fn delete(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(key): Path<String>,
) -> Result<StatusCode, AppError> {
    super::validate::validate_key(&key)?;
    let mut tx = state.pool.begin().await?;
    let n = sqlx::query("DELETE FROM rate_sheets WHERE key = $1 AND status = 'draft'")
        .bind(&key)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n == 0 {
        return Err(AppError::NotFound(format!("draft rate sheet {key}")));
    }
    crate::audit::record(
        &mut tx,
        &principal,
        crate::audit::Event {
            action: crate::audit::action::ARTIFACT_DELETE,
            artifact_table: Some("rate_sheets"),
            artifact_key: Some(key),
            detail: json!({}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
