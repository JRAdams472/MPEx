//! Governed product catalog draft writes (MPE-450 phase 8).
//!
//! Products are immutable versioned artifacts — every mutation here writes a
//! DRAFT working copy in the dev lane, never published state directly:
//!
//! - create inserts the registry identity row plus a draft version;
//! - update replaces the draft working copy wholesale (seeding it from the
//!   latest published version when no draft exists yet, so partial-edit
//!   clients never drop fields they didn't touch);
//! - deactivate is the same draft write with `active` flipped false.
//!
//! Nothing here is resolvable outside the dev lane until a publication stamps
//! it — publish-time validation owns referential integrity, and the hash-
//! chained audit events record who authored each draft change. Write-time
//! validation is structural only: drafts may carry dangling references, but
//! they can never be published while those references dangle.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};

use crate::api::AppState;
use crate::audit;
use crate::error::AppError;
use crate::rules::product::ProductSpec;

/// Write payload: the full product definition. `code` is supplied on create
/// only; it is immutable afterward.
#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductCreateRequest {
    pub code: String,
    #[serde(flatten)]
    pub write: ProductWrite,
}

#[derive(Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductWrite {
    pub name: String,
    pub description: String,
    pub loan_type: String,
    pub amortization: String,
    pub term_months: i32,
    pub exact_term_months: Option<i32>,
    pub arm_initial_fixed_months: Option<i32>,
    pub interest_only: String,
    pub agency: String,
    pub investor: Option<String>,
    pub execution_paths: Vec<String>,
    pub product_family: String,
    pub eligibility_base: Option<String>,
    pub rate_sheet_key: Option<String>,
    pub catalog_lane: String,
    pub active: bool,
    pub prevalidation: Option<Value>,
    pub arm_index: Option<String>,
    pub arm_margin: Option<f64>,
    pub arm_cap_family: Option<String>,
    #[serde(default)]
    pub mnd_label: Option<String>,
    #[serde(default)]
    pub base_product_code: Option<String>,
    #[serde(default)]
    pub rate_adjustment: f64,
    #[serde(default)]
    pub margin: Option<f64>,
}

impl ProductWrite {
    fn into_spec(self) -> ProductSpec {
        ProductSpec {
            name: self.name,
            description: self.description,
            loan_type: self.loan_type,
            amortization: self.amortization,
            term_months: self.term_months,
            exact_term_months: self.exact_term_months,
            arm_initial_fixed_months: self.arm_initial_fixed_months,
            interest_only: self.interest_only,
            agency: self.agency,
            investor: self.investor,
            execution_paths: self.execution_paths,
            product_family: self.product_family,
            eligibility_base: self.eligibility_base,
            rate_sheet_key: self.rate_sheet_key,
            catalog_lane: self.catalog_lane,
            active: self.active,
            prevalidation: self.prevalidation,
            arm_index: self.arm_index,
            arm_margin: self.arm_margin,
            arm_cap_family: self.arm_cap_family,
            mnd_label: self.mnd_label,
            base_product_code: self.base_product_code,
            rate_adjustment: self.rate_adjustment,
            margin: self.margin,
        }
    }
}

/// The effective working-copy spec: the draft when one exists, otherwise the
/// latest published dev version. This is exactly what the dev-lane resolution
/// sees, so edits always start from what evaluation would use.
pub(crate) async fn effective_spec(
    tx: &mut Transaction<'_, Postgres>,
    code: &str,
) -> Result<Option<(Value, &'static str)>, AppError> {
    let draft: Option<Value> = sqlx::query_scalar(
        "SELECT spec FROM product_versions WHERE key = $1 AND status = 'draft' AND env = 'dev'",
    )
    .bind(code)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some(spec) = draft {
        return Ok(Some((spec, "draft")));
    }
    let published: Option<Value> = sqlx::query_scalar(
        "SELECT spec FROM product_versions
         WHERE key = $1 AND status = 'published' AND env = 'dev'
         ORDER BY published_at DESC LIMIT 1",
    )
    .bind(code)
    .fetch_optional(&mut **tx)
    .await?;
    Ok(published.map(|spec| (spec, "published")))
}

/// Insert or replace the dev-lane draft working copy. The partial unique
/// index `uniq_product_versions_draft` makes the upsert race-safe.
pub(crate) async fn upsert_draft(
    tx: &mut Transaction<'_, Postgres>,
    code: &str,
    spec_json: &Value,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', $2)
         ON CONFLICT (key) WHERE status = 'draft'
         DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(code)
    .bind(spec_json)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Read-model response for one product — same shape as the list entries.
async fn draft_product_json(
    tx: &mut Transaction<'_, Postgres>,
    code: &str,
) -> Result<Value, AppError> {
    let Some((spec_json, source)) = effective_spec(tx, code).await? else {
        return Ok(Value::Null);
    };
    let Ok(spec) = ProductSpec::parse(&spec_json, &format!("product:{code}")) else {
        return Ok(json!({ "code": code, "invalid": true, "status": source }));
    };
    let has_published: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM product_versions WHERE key = $1 AND status = 'published')",
    )
    .bind(code)
    .fetch_one(&mut **tx)
    .await?;
    let lifecycle = json!({
        "status": source,
        "hasPublished": has_published,
    });
    Ok(crate::api::products::product_json(
        code, &spec, lifecycle, None,
    ))
}

/// POST /api/admin/products — create a product as a draft working copy. 201
/// on success; 409 when the code already exists; 422 with field-level errors
/// when structural validation fails. Audited as `product.create`.
pub async fn create(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Json(req): Json<ProductCreateRequest>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    super::validate::validate_key(&req.code)?;
    let spec = req.write.into_spec();
    let errors = spec.structural_errors();
    if !errors.is_empty() {
        return Err(AppError::ValidationFields(errors));
    }

    let mut tx = state.pool.begin().await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM products WHERE code = $1)")
        .bind(&req.code)
        .fetch_one(&mut *tx)
        .await?;
    if exists {
        return Err(AppError::Conflict(format!(
            "product {} already exists",
            req.code
        )));
    }

    sqlx::query("INSERT INTO products (code) VALUES ($1)")
        .bind(&req.code)
        .execute(&mut *tx)
        .await?;
    let spec_json = spec.to_spec_json();
    upsert_draft(&mut tx, &req.code, &spec_json).await?;
    audit::record(
        &mut tx,
        &principal,
        audit::Event {
            action: audit::action::PRODUCT_CREATE,
            artifact_table: Some("product_versions"),
            artifact_key: Some(req.code.clone()),
            detail: json!({
                "code": req.code,
                "lane": "dev",
                "disposition": "draft",
                "created": spec_json,
            }),
        },
    )
    .await?;
    let product = draft_product_json(&mut tx, &req.code).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "product": product }))))
}

/// PUT /api/admin/products/{code} — replace the draft working copy. `code`
/// itself is immutable. Active transitioning to false audits as
/// `product.deactivate` — no hard delete path exists.
pub async fn update(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(code): Path<String>,
    Json(write): Json<ProductWrite>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&code)?;
    let spec = write.into_spec();
    let errors = spec.structural_errors();
    if !errors.is_empty() {
        return Err(AppError::ValidationFields(errors));
    }

    let mut tx = state.pool.begin().await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM products WHERE code = $1)")
        .bind(&code)
        .fetch_one(&mut *tx)
        .await?;
    if !exists {
        return Err(AppError::NotFound(format!("product {code}")));
    }

    let before = draft_product_json(&mut tx, &code).await?;
    let before_spec: Option<Value> = sqlx::query_scalar(
        "SELECT spec FROM product_versions WHERE key = $1 AND status = 'draft' AND env = 'dev'",
    )
    .bind(&code)
    .fetch_optional(&mut *tx)
    .await?;
    let deactivating = before
        .get("active")
        .and_then(Value::as_bool)
        .unwrap_or(true)
        && !spec.active;
    let spec_json = spec.to_spec_json();
    let mut changes = serde_json::Map::new();
    if let Some(before_spec) = &before_spec {
        let keys: std::collections::BTreeSet<&String> = before_spec
            .as_object()
            .into_iter()
            .flatten()
            .map(|(k, _)| k)
            .chain(spec_json.as_object().into_iter().flatten().map(|(k, _)| k))
            .collect();
        for key in keys {
            let b = before_spec.get(key).cloned().unwrap_or(Value::Null);
            let a = spec_json.get(key).cloned().unwrap_or(Value::Null);
            if b != a {
                changes.insert(key.clone(), json!({ "before": b, "after": a }));
            }
        }
    }
    upsert_draft(&mut tx, &code, &spec_json).await?;
    audit::record(
        &mut tx,
        &principal,
        audit::Event {
            action: if deactivating {
                audit::action::PRODUCT_DEACTIVATE
            } else {
                audit::action::PRODUCT_UPDATE
            },
            artifact_table: Some("product_versions"),
            artifact_key: Some(code.clone()),
            detail: json!({
                "code": code,
                "lane": "dev",
                "disposition": "draft",
                "active": spec.active,
                "changes": Value::Object(changes),
            }),
        },
    )
    .await?;
    let product = draft_product_json(&mut tx, &code).await?;
    tx.commit().await?;
    Ok(Json(json!({ "product": product })))
}
