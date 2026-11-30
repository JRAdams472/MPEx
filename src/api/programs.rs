use axum::extract::{Path, Query, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use uuid::Uuid;

use crate::api::AppState;
use crate::error::AppError;
use crate::rules::program::ProgramSpec;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    /// Omitted or "draft" = working drafts; RFC3339 = the published snapshot
    /// as of that timestamp.
    pub as_of: Option<String>,
    /// Lane the published (asOf) view resolves in; omitted = dev.
    pub env: Option<String>,
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    let env = super::parse_env(q.env.as_deref())?;
    let programs = match super::parse_admin_as_of(q.as_of.as_deref())? {
        None => {
            let rows = sqlx::query_as::<_, (String, DateTime<Utc>, bool)>(
                "SELECT p.key, p.updated_at,
                        EXISTS (SELECT 1 FROM programs pub
                                WHERE pub.key = p.key AND pub.status = 'published'
                                  AND pub.env = 'dev')
                 FROM programs p WHERE p.status = 'draft' ORDER BY p.key",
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
                 FROM programs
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
    Ok(Json(json!({ "programs": programs })))
}

type ProgramRow = (
    Uuid,
    String,
    String,
    Option<DateTime<Utc>>,
    Option<Uuid>,
    Value,
    DateTime<Utc>,
    DateTime<Utc>,
);

const ROW_COLS: &str =
    "id, key, status, published_at, publication_id, spec, created_at, updated_at";

fn row_json(
    (id, key, status, published_at, publication_id, spec, created_at, updated_at): ProgramRow,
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
    })
}

pub async fn get(
    State(state): State<AppState>,
    Path(key): Path<String>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&key)?;
    // The draft is the working document; fall back to the latest published
    // row so a never-drafted published program is still viewable.
    let row = sqlx::query_as::<_, ProgramRow>(&format!(
        "SELECT {ROW_COLS} FROM programs
         WHERE key = $1 AND (status = 'draft' OR status = 'published')
         ORDER BY CASE status WHEN 'draft' THEN 0 ELSE 1 END,
                  published_at DESC NULLS LAST
         LIMIT 1"
    ))
    .bind(&key)
    .fetch_optional(&state.pool)
    .await?;
    match row {
        Some(row) => Ok(Json(row_json(row))),
        None => Err(AppError::NotFound(format!("program {key} not found"))),
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpsertProgram {
    pub spec: Value,
}

pub async fn put(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(key): Path<String>,
    Json(req): Json<UpsertProgram>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&key)?;
    super::validate::validate_spec_size(&req.spec, "spec")?;
    // Write-time validation owns correctness: the spec parses, its code
    // matches the key, every ZEN expression compiles (MPE-345).
    ProgramSpec::parse(&req.spec, &key).map_err(AppError::BadRequest)?;

    let mut tx = state.pool.begin().await?;
    let row = sqlx::query_as::<_, ProgramRow>(&format!(
        "INSERT INTO programs (key, status, spec)
             VALUES ($1, 'draft', $2)
             ON CONFLICT (key) WHERE status = 'draft'
             DO UPDATE SET spec = EXCLUDED.spec,
                           updated_at = now()
             RETURNING {ROW_COLS}"
    ))
    .bind(&key)
    .bind(&req.spec)
    .fetch_one(&mut *tx)
    .await?;
    crate::audit::record(
        &mut tx,
        &principal,
        crate::audit::Event {
            action: crate::audit::action::ARTIFACT_PUT,
            artifact_table: Some("programs"),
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

pub async fn delete(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(key): Path<String>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&key)?;
    // Drafts are the working set and may be deleted; published rows are
    // immutable history and never touched (append-only artifact invariant).
    let mut tx = state.pool.begin().await?;
    let deleted = sqlx::query_scalar::<_, i64>(
        "WITH del AS (DELETE FROM programs WHERE key = $1 AND status = 'draft' RETURNING 1)
         SELECT count(*) FROM del",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    if deleted == 0 {
        return Err(AppError::NotFound(format!("no draft program {key}")));
    }
    crate::audit::record(
        &mut tx,
        &principal,
        crate::audit::Event {
            action: crate::audit::action::ARTIFACT_DELETE,
            artifact_table: Some("programs"),
            artifact_key: Some(key.clone()),
            detail: json!({}),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(json!({ "deleted": key })))
}
