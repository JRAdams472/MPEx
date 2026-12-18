//! Versioned product catalog read surface (MPE-450 phase 8).
//!
//! Products are immutable artifacts — this list resolves the same versioned
//! catalog evaluation uses, never a parallel mutable store. The default view
//! is the dev-lane working resolution: a draft working copy overlays its
//! published row exactly like the decisions/matrices lists, and each entry
//! carries lifecycle metadata (`status`, `hasPublished`) beside the spec
//! fields. `?asOf=<rfc3339>&env=<lane>` browses the published historic
//! resolution in any lane.

use axum::extract::{Query, State};
use axum::Json;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::api::AppState;
use crate::error::AppError;
use crate::rules::product::ProductSpec;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    /// Omitted = the dev-lane working resolution (draft overlay); RFC3339 =
    /// the published snapshot as of that timestamp.
    pub as_of: Option<String>,
    /// Lane the published (asOf) view resolves in; omitted = dev.
    pub env: Option<String>,
}

/// Serialize a resolved product spec plus lifecycle/investor metadata into
/// the catalog entry shape the web consumes. Field keying matches the
/// pre-versioning contract exactly so existing screens keep working.
pub(crate) fn product_json(
    code: &str,
    spec: &ProductSpec,
    lifecycle: Value,
    investor: Option<&(String, String, String)>,
) -> Value {
    let mut entry = serde_json::json!({
        "code": code,
        "name": spec.name,
        "loanType": spec.loan_type,
        "amortization": spec.amortization,
        "termMonths": spec.term_months,
        "description": spec.description,
        "active": spec.active,
        "mndLabel": spec.mnd_label,
        "baseProductCode": spec.base_product_code,
        "rateAdjustment": spec.rate_adjustment,
        "eligibilityBase": spec.eligibility_base,
        "agency": spec.agency,
        "margin": spec.margin,
        "exactTermMonths": spec.exact_term_months,
        "armInitialFixedMonths": spec.arm_initial_fixed_months,
        "executionPaths": spec.execution_paths,
        "productFamily": spec.product_family,
        "investor": spec.investor,
        "armIndex": spec.arm_index,
        "armMargin": spec.arm_margin,
        "armCapFamily": spec.arm_cap_family,
        "interestOnly": spec.interest_only,
        "catalogLane": spec.catalog_lane,
        "prevalidation": spec.prevalidation,
        "rateSheetKey": spec.rate_sheet_key,
        "effectiveRateSheetKey": spec.rate_sheet_key.clone().unwrap_or_else(|| code.to_string()),
        "investorKind": investor.map(|(kind, _, _)| kind),
        "investorContentClass": investor.map(|(_, class, _)| class),
        "investorOwner": investor.map(|(_, _, owner)| owner),
    });
    if let (Value::Object(entry_map), Value::Object(lifecycle_map)) = (&mut entry, lifecycle) {
        entry_map.extend(lifecycle_map);
    }
    entry
}

/// Investor metadata is unversioned catalog data — joined per request exactly
/// as it was before products versioned.
pub(crate) async fn investor_lookup(
    pool: &sqlx::PgPool,
) -> Result<std::collections::HashMap<String, (String, String, String)>, AppError> {
    let rows: Vec<(String, String, String, String)> =
        sqlx::query_as("SELECT code, kind, content_class, owner FROM investors")
            .fetch_all(pool)
            .await?;
    Ok(rows
        .into_iter()
        .map(|(code, kind, content_class, owner)| (code, (kind, content_class, owner)))
        .collect())
}

pub async fn list(
    State(state): State<AppState>,
    Query(q): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    let investors = investor_lookup(&state.pool).await?;
    let investor_of = |spec: &ProductSpec| {
        spec.investor
            .as_deref()
            .and_then(|code| investors.get(code))
    };

    let products: Vec<Value> = match super::parse_admin_as_of(q.as_of.as_deref())? {
        None => {
            // Dev-lane working resolution: latest published per key overlaid
            // with draft working copies. A draft (when present) is the
            // editable truth — same overlay semantics as decisions/matrices.
            let rows = sqlx::query_as::<
                _,
                (
                    String,
                    Option<Value>,
                    Option<DateTime<Utc>>,
                    Option<Value>,
                    Option<DateTime<Utc>>,
                ),
            >(
                "WITH pub AS (
                   SELECT DISTINCT ON (key) key, spec, published_at
                   FROM product_versions
                   WHERE status = 'published' AND env = 'dev'
                   ORDER BY key, published_at DESC
                 ), drf AS (
                   SELECT key, spec, updated_at FROM product_versions
                   WHERE status = 'draft' AND env = 'dev'
                 )
                 SELECT COALESCE(d.key, p.key) AS key,
                        d.spec AS draft_spec, d.updated_at,
                        p.spec AS pub_spec, p.published_at
                 FROM drf d FULL OUTER JOIN pub p ON p.key = d.key
                 ORDER BY key",
            )
            .fetch_all(&state.pool)
            .await?;
            let mut out = Vec::new();
            for (key, draft_spec, updated_at, pub_spec, published_at) in rows {
                let (spec_json, lifecycle) = match (draft_spec, pub_spec) {
                    (Some(draft), published) => {
                        let lifecycle = json!({
                            "status": "draft",
                            "updatedAt": updated_at,
                            "hasPublished": published.is_some(),
                            "publishedAt": published_at,
                        });
                        (draft, lifecycle)
                    }
                    (None, Some(published)) => {
                        let lifecycle = json!({
                            "status": "published",
                            "hasPublished": true,
                            "publishedAt": published_at,
                        });
                        (published, lifecycle)
                    }
                    (None, None) => continue,
                };
                let Ok(spec) = ProductSpec::parse(&spec_json, &format!("product:{key}")) else {
                    // Structurally invalid drafts never resolve into
                    // evaluation — but the list still surfaces them so admins
                    // can see and repair the working copy.
                    out.push(json!({
                        "code": key,
                        "invalid": true,
                        "status": if updated_at.is_some() { "draft" } else { "published" },
                        "hasPublished": published_at.is_some(),
                    }));
                    continue;
                };
                out.push(product_json(&key, &spec, lifecycle, investor_of(&spec)));
            }
            out
        }
        Some(ts) => {
            let env = super::parse_env(q.env.as_deref())?;
            let rows =
                sqlx::query_as::<_, (String, Value, Option<DateTime<Utc>>, Option<uuid::Uuid>)>(
                    "SELECT DISTINCT ON (key) key, spec, published_at, publication_id
                 FROM product_versions
                 WHERE status = 'published' AND published_at <= $1 AND env = $2
                 ORDER BY key, published_at DESC",
                )
                .bind(ts)
                .bind(env.as_str())
                .fetch_all(&state.pool)
                .await?;
            rows.into_iter()
                .filter_map(|(key, spec_json, published_at, publication_id)| {
                    let spec = ProductSpec::parse(&spec_json, &format!("product:{key}")).ok()?;
                    let lifecycle = json!({
                        "status": "published",
                        "hasPublished": true,
                        "publishedAt": published_at,
                        "publicationId": publication_id,
                    });
                    Some(product_json(&key, &spec, lifecycle, investor_of(&spec)))
                })
                .collect()
        }
    };
    Ok(Json(json!({ "products": products })))
}

/// GET /api/products/{code}/versions — the lifecycle history of one product:
/// every versioned row (draft working copy plus each published stamp) newest
/// first, with the publication label when one stamped it. Shared read surface
/// like the list — lifecycle visibility is not admin-only information.
pub async fn versions(
    State(state): State<AppState>,
    axum::extract::Path(code): axum::extract::Path<String>,
) -> Result<Json<Value>, AppError> {
    let rows = sqlx::query_as::<
        _,
        (
            String,
            String,
            Option<DateTime<Utc>>,
            Option<uuid::Uuid>,
            Option<String>,
            DateTime<Utc>,
        ),
    >(
        "SELECT v.status, v.env, v.published_at, v.publication_id, p.label, v.updated_at
         FROM product_versions v
         LEFT JOIN publications p ON p.id = v.publication_id
         WHERE v.key = $1
         ORDER BY v.published_at DESC NULLS FIRST, v.updated_at DESC",
    )
    .bind(&code)
    .fetch_all(&state.pool)
    .await?;
    if rows.is_empty() {
        return Err(AppError::NotFound(format!("product {code}")));
    }
    let versions: Vec<Value> = rows
        .into_iter()
        .map(
            |(status, env, published_at, publication_id, label, updated_at)| {
                json!({
                    "status": status,
                    "env": env,
                    "publishedAt": published_at,
                    "publicationId": publication_id,
                    "publicationLabel": label,
                    "updatedAt": updated_at,
                })
            },
        )
        .collect();
    Ok(Json(json!({ "code": code, "versions": versions })))
}
