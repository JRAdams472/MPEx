//! Governed product catalog create/update (MPE-449 phase 7).
//!
//! Products are mutable catalog state, not immutable artifacts — edits land
//! directly on `products` rows rather than the draft/publish lane, so the
//! hash-chained audit trail is the governance record. Every write validates
//! referential integrity inside its own transaction before persisting:
//! invalid writes fail loudly with field-level errors and write nothing.
//!
//! Cache behavior: product rows are re-read from the catalog on every
//! search/evaluation request (artifact snapshots cache decisions/matrices/
//! sheets, never product rows), so edits apply to the next request with no
//! reseed, restart, or explicit invalidation.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};

use crate::api::AppState;
use crate::audit;
use crate::error::AppError;
use crate::rules::prevalidation::PrevalidationSpec;

const LOAN_TYPES: &[&str] = &["conventional", "fha", "va", "usda"];
const AMORTIZATIONS: &[&str] = &["fixed", "arm"];
const AGENCIES: &[&str] = &[
    "fnma",
    "fhlmc",
    "gnma-fha",
    "gnma-va",
    "gnma-usda",
    "non-agency",
];
const INTEREST_ONLY: &[&str] = &["none", "optional", "required"];
const CATALOG_LANES: &[&str] = &["live", "test"];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductCreateRequest {
    pub code: String,
    #[serde(flatten)]
    pub write: ProductWrite,
}

#[derive(Debug, Deserialize)]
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
}

/// Validate every field, including referential integrity against the
/// artifact/catalog tables. Returns field-level errors keyed by the
/// camelCase field name the caller supplied — nothing writes when any
/// error exists.
async fn validate_write(
    tx: &mut Transaction<'_, Postgres>,
    write: &ProductWrite,
) -> Result<(), AppError> {
    let mut errors: Vec<(String, String)> = Vec::new();
    let mut err = |field: &str, msg: String| errors.push((field.into(), msg));

    if write.name.trim().is_empty() {
        err("name", "must be non-empty".into());
    }
    if !LOAN_TYPES.contains(&write.loan_type.as_str()) {
        err(
            "loanType",
            format!("must be one of {LOAN_TYPES:?}, got {:?}", write.loan_type),
        );
    }
    if !AMORTIZATIONS.contains(&write.amortization.as_str()) {
        err(
            "amortization",
            format!(
                "must be one of {AMORTIZATIONS:?}, got {:?}",
                write.amortization
            ),
        );
    }
    if !(1..=600).contains(&write.term_months) {
        err(
            "termMonths",
            format!("must be 1-600, got {}", write.term_months),
        );
    }
    if let Some(exact) = write.exact_term_months {
        if !(1..=600).contains(&exact) {
            err("exactTermMonths", format!("must be 1-600, got {exact}"));
        }
    }
    if write.amortization == "arm" && write.arm_initial_fixed_months.is_none() {
        err(
            "armInitialFixedMonths",
            "is required when amortization is arm".into(),
        );
    }
    if let Some(fixed) = write.arm_initial_fixed_months {
        if fixed <= 0 {
            err(
                "armInitialFixedMonths",
                format!("must be positive, got {fixed}"),
            );
        }
    }
    if !INTEREST_ONLY.contains(&write.interest_only.as_str()) {
        err(
            "interestOnly",
            format!(
                "must be one of {INTEREST_ONLY:?}, got {:?}",
                write.interest_only
            ),
        );
    }
    if !AGENCIES.contains(&write.agency.as_str()) {
        err(
            "agency",
            format!("must be one of {AGENCIES:?}, got {:?}", write.agency),
        );
    }
    if write.product_family.trim().is_empty() {
        err("productFamily", "must be non-empty".into());
    }
    if !CATALOG_LANES.contains(&write.catalog_lane.as_str()) {
        err(
            "catalogLane",
            format!(
                "must be one of {CATALOG_LANES:?}, got {:?}",
                write.catalog_lane
            ),
        );
    }

    let mut seen_paths = std::collections::BTreeSet::new();
    for path in &write.execution_paths {
        let slug_ok = !path.is_empty()
            && path.len() <= 64
            && path
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if !slug_ok {
            err(
                "executionPaths",
                format!("path {path:?} must be a lowercase slug (a-z0-9-) of 1-64 chars"),
            );
            break;
        }
        if !seen_paths.insert(path.clone()) {
            err("executionPaths", format!("duplicate path {path:?}"));
            break;
        }
    }

    if let Some(investor) = &write.investor {
        if super::validate::validate_key(investor).is_err() {
            err("investor", format!("invalid investor code {investor:?}"));
        } else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM investors WHERE code = $1)")
                    .bind(investor)
                    .fetch_one(&mut **tx)
                    .await?;
            if !exists {
                err("investor", format!("unknown investor {investor:?}"));
            }
        }
    }

    if let Some(base) = &write.eligibility_base {
        if super::validate::validate_key(base).is_err() {
            err("eligibilityBase", format!("invalid decision key {base:?}"));
        } else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM decisions WHERE key = $1)")
                    .bind(base)
                    .fetch_one(&mut **tx)
                    .await?;
            if !exists {
                err(
                    "eligibilityBase",
                    format!("no decision artifact exists for key {base:?}"),
                );
            }
        }
    }

    if let Some(sheet) = &write.rate_sheet_key {
        if sheet.trim().is_empty() {
            err("rateSheetKey", "must be non-empty when set".into());
        } else {
            let exists: bool =
                sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rate_sheets WHERE key = $1)")
                    .bind(sheet)
                    .fetch_one(&mut **tx)
                    .await?;
            if !exists {
                err(
                    "rateSheetKey",
                    format!("no rate sheet exists for key {sheet:?}"),
                );
            }
        }
    }

    if let Some(spec) = &write.prevalidation {
        if let Err(msg) = PrevalidationSpec::parse(spec, "product:<write>") {
            err("prevalidation", msg);
        }
    }

    if let Some(index) = &write.arm_index {
        if index.trim().is_empty() {
            err("armIndex", "must be non-empty when set".into());
        }
    }
    if let Some(margin) = write.arm_margin {
        if !margin.is_finite() || !(0.0..20.0).contains(&margin) {
            err(
                "armMargin",
                format!("must be finite and within [0, 20), got {margin}"),
            );
        }
    }
    if let Some(caps) = &write.arm_cap_family {
        if caps.trim().is_empty() {
            err("armCapFamily", "must be non-empty when set".into());
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(AppError::ValidationFields(errors))
    }
}

/// The catalog row shape both endpoints return — matches `GET /api/products`
/// entries so the web can consume either interchangeably.
async fn product_json(
    pool_tx: &mut Transaction<'_, Postgres>,
    code: &str,
) -> Result<Value, AppError> {
    let row: Option<crate::api::products::ProductRow> = sqlx::query_as(
        "SELECT p.code, p.name, p.loan_type, p.amortization, p.term_months, p.description, p.active,
                p.mnd_label, p.base_product_code, p.rate_adjustment, p.eligibility_base, p.agency,
                p.margin, p.exact_term_months, p.arm_initial_fixed_months, p.execution_paths,
                p.product_family, p.investor, p.arm_index, p.arm_margin, p.arm_cap_family, p.interest_only,
                p.catalog_lane, p.prevalidation, p.rate_sheet_key, i.kind AS investor_kind, i.content_class AS investor_content_class, i.owner AS investor_owner
         FROM products p LEFT JOIN investors i ON i.code = p.investor WHERE p.code = $1",
    )
    .bind(code)
    .fetch_optional(&mut **pool_tx)
    .await?;
    Ok(row.map(|r| r.to_json()).unwrap_or(Value::Null))
}

/// POST /api/admin/products — create a catalog product. 201 on success;
/// 409 when the code already exists; 400 with field-level errors when any
/// validation fails. Audited as `product.create`.
pub async fn create(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Json(req): Json<ProductCreateRequest>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    super::validate::validate_key(&req.code)?;

    let mut tx = state.pool.begin().await?;
    validate_write(&mut tx, &req.write).await?;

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

    insert_row(&mut tx, &req.code, &req.write).await?;
    audit::record(
        &mut tx,
        &principal,
        audit::Event {
            action: audit::action::PRODUCT_CREATE,
            artifact_table: Some("products"),
            artifact_key: Some(req.code.clone()),
            detail: audit_detail(None, &req.code, &req.write),
        },
    )
    .await?;
    let product = product_json(&mut tx, &req.code).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(json!({ "product": product }))))
}

/// PUT /api/admin/products/{code} — full catalog-field replace. `code`
/// itself is immutable; rate source (mndLabel/baseProductCode/rateAdjustment)
/// and margin stay on their dedicated endpoints. Active transitioning to
/// false audits as `product.deactivate` — no hard delete path exists.
pub async fn update(
    State(state): State<AppState>,
    principal: crate::auth::Principal,
    Path(code): Path<String>,
    Json(write): Json<ProductWrite>,
) -> Result<Json<Value>, AppError> {
    super::validate::validate_key(&code)?;

    let mut tx = state.pool.begin().await?;
    validate_write(&mut tx, &write).await?;

    let before = product_json(&mut tx, &code).await?;
    if before.is_null() {
        return Err(AppError::NotFound(format!("product {code}")));
    }

    sqlx::query(
        "UPDATE products SET
            name = $2, description = $3, loan_type = $4, amortization = $5,
            term_months = $6, exact_term_months = $7, arm_initial_fixed_months = $8,
            interest_only = $9, agency = $10, investor = $11, execution_paths = $12,
            product_family = $13, eligibility_base = $14, rate_sheet_key = $15,
            catalog_lane = $16, active = $17, prevalidation = $18,
            arm_index = $19, arm_margin = $20, arm_cap_family = $21,
            updated_at = now()
         WHERE code = $1",
    )
    .bind(&code)
    .bind(write.name.trim())
    .bind(&write.description)
    .bind(&write.loan_type)
    .bind(&write.amortization)
    .bind(write.term_months)
    .bind(write.exact_term_months)
    .bind(write.arm_initial_fixed_months)
    .bind(&write.interest_only)
    .bind(&write.agency)
    .bind(&write.investor)
    .bind(json!(write.execution_paths))
    .bind(write.product_family.trim())
    .bind(&write.eligibility_base)
    .bind(&write.rate_sheet_key)
    .bind(&write.catalog_lane)
    .bind(write.active)
    .bind(&write.prevalidation)
    .bind(&write.arm_index)
    .bind(write.arm_margin)
    .bind(&write.arm_cap_family)
    .execute(&mut *tx)
    .await?;

    let deactivating = before
        .get("active")
        .and_then(Value::as_bool)
        .unwrap_or(true)
        && !write.active;
    audit::record(
        &mut tx,
        &principal,
        audit::Event {
            action: if deactivating {
                audit::action::PRODUCT_DEACTIVATE
            } else {
                audit::action::PRODUCT_UPDATE
            },
            artifact_table: Some("products"),
            artifact_key: Some(code.clone()),
            detail: audit_detail(Some(&before), &code, &write),
        },
    )
    .await?;
    let product = product_json(&mut tx, &code).await?;
    tx.commit().await?;
    Ok(Json(json!({ "product": product })))
}

async fn insert_row(
    tx: &mut Transaction<'_, Postgres>,
    code: &str,
    write: &ProductWrite,
) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO products (
            code, name, description, loan_type, amortization,
            term_months, exact_term_months, arm_initial_fixed_months,
            interest_only, agency, investor, execution_paths,
            product_family, eligibility_base, rate_sheet_key,
            catalog_lane, active, prevalidation,
            arm_index, arm_margin, arm_cap_family
         ) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)",
    )
    .bind(code)
    .bind(write.name.trim())
    .bind(&write.description)
    .bind(&write.loan_type)
    .bind(&write.amortization)
    .bind(write.term_months)
    .bind(write.exact_term_months)
    .bind(write.arm_initial_fixed_months)
    .bind(&write.interest_only)
    .bind(&write.agency)
    .bind(&write.investor)
    .bind(json!(write.execution_paths))
    .bind(write.product_family.trim())
    .bind(&write.eligibility_base)
    .bind(&write.rate_sheet_key)
    .bind(&write.catalog_lane)
    .bind(write.active)
    .bind(&write.prevalidation)
    .bind(&write.arm_index)
    .bind(write.arm_margin)
    .bind(&write.arm_cap_family)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Audit detail — scalar-safe per the hash-chain canonicalization contract:
/// no raw floats or nested JSONB. `before` is the read-model JSON of the
/// pre-write row for updates; each changed field records `before -> after`
/// as strings. Creates carry the full after-state.
fn audit_detail(before: Option<&Value>, code: &str, write: &ProductWrite) -> Value {
    let scalar = |v: &Value| -> String {
        match v {
            Value::Null => "null".into(),
            Value::Bool(b) => b.to_string(),
            Value::Number(n) => n.to_string(),
            Value::String(s) => s.clone(),
            other => serde_json::to_string(other).unwrap_or_default(),
        }
    };
    let after = json!({
        "name": write.name.trim(),
        "description": write.description,
        "loanType": write.loan_type,
        "amortization": write.amortization,
        "termMonths": write.term_months,
        "exactTermMonths": write.exact_term_months,
        "armInitialFixedMonths": write.arm_initial_fixed_months,
        "interestOnly": write.interest_only,
        "agency": write.agency,
        "investor": write.investor,
        "executionPaths": write.execution_paths,
        "productFamily": write.product_family.trim(),
        "eligibilityBase": write.eligibility_base,
        "rateSheetKey": write.rate_sheet_key,
        "catalogLane": write.catalog_lane,
        "active": write.active,
        "armIndex": write.arm_index,
        "armCapFamily": write.arm_cap_family,
        // Floats are stringified: serde_json and JSONB disagree on float
        // formatting, which would false-flag chain verification.
        "armMargin": write.arm_margin.map(|m| m.to_string()),
        "prevalidation": write.prevalidation.as_ref().map(|_| "present"),
    });

    let mut detail = serde_json::Map::new();
    detail.insert("code".into(), Value::from(code));
    match before {
        None => {
            detail.insert("created".into(), after);
        }
        Some(before) => {
            let mut changes = serde_json::Map::new();
            if let Value::Object(after_map) = &after {
                for (field, after_v) in after_map {
                    // The read model carries DB-null prevalidation as null;
                    // normalize absent-vs-null to the same comparison.
                    let before_v = before.get(field).cloned().unwrap_or(Value::Null);
                    if before_v != *after_v {
                        changes.insert(
                            field.clone(),
                            json!({
                                "before": scalar(&before_v),
                                "after": scalar(after_v),
                            }),
                        );
                    }
                }
            }
            detail.insert("changes".into(), Value::Object(changes));
        }
    }
    Value::Object(detail)
}
