use axum::extract::State;
use axum::Json;
use serde_json::Value;
use sqlx::FromRow;

use crate::api::AppState;
use crate::error::AppError;

#[derive(FromRow)]
struct ProductRow {
    code: String,
    name: String,
    loan_type: String,
    amortization: String,
    term_months: i32,
    description: String,
    active: bool,
    mnd_label: Option<String>,
    base_product_code: Option<String>,
    rate_adjustment: f64,
    eligibility_base: Option<String>,
    agency: String,
    margin: Option<f64>,
    exact_term_months: Option<i32>,
    arm_initial_fixed_months: Option<i32>,
    execution_paths: Value,
    product_family: String,
    investor: Option<String>,
    arm_index: Option<String>,
    arm_margin: Option<f64>,
    arm_cap_family: Option<String>,
    interest_only: String,
    catalog_lane: String,
    prevalidation: Option<Value>,
    rate_sheet_key: Option<String>,
    investor_kind: Option<String>,
    investor_content_class: Option<String>,
    investor_owner: Option<String>,
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let rows = sqlx::query_as::<_, ProductRow>(
        "SELECT p.code, p.name, p.loan_type, p.amortization, p.term_months, p.description, p.active,
                p.mnd_label, p.base_product_code, p.rate_adjustment, p.eligibility_base, p.agency,
                p.margin, p.exact_term_months, p.arm_initial_fixed_months, p.execution_paths,
                p.product_family, p.investor, p.arm_index, p.arm_margin, p.arm_cap_family, p.interest_only,
                p.catalog_lane, p.prevalidation, p.rate_sheet_key, i.kind AS investor_kind, i.content_class AS investor_content_class, i.owner AS investor_owner
         FROM products p LEFT JOIN investors i ON i.code = p.investor ORDER BY p.code",
    )
    .fetch_all(&state.pool)
    .await?;

    let products: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            serde_json::json!({
                "code": row.code,
                "name": row.name,
                "loanType": row.loan_type,
                "amortization": row.amortization,
                "termMonths": row.term_months,
                "description": row.description,
                "active": row.active,
                "mndLabel": row.mnd_label,
                "baseProductCode": row.base_product_code,
                "rateAdjustment": row.rate_adjustment,
                "eligibilityBase": row.eligibility_base,
                "agency": row.agency,
                "margin": row.margin,
                "exactTermMonths": row.exact_term_months,
                "armInitialFixedMonths": row.arm_initial_fixed_months,
                "executionPaths": row.execution_paths,
                "productFamily": row.product_family,
                "investor": row.investor,
                "armIndex": row.arm_index,
                "armMargin": row.arm_margin,
                "armCapFamily": row.arm_cap_family,
                "interestOnly": row.interest_only,
                "catalogLane": row.catalog_lane,
                "prevalidation": row.prevalidation,
                "rateSheetKey": row.rate_sheet_key,
                "effectiveRateSheetKey": row.rate_sheet_key.clone().unwrap_or_else(|| row.code.clone()),
                "investorKind": row.investor_kind,
                "investorContentClass": row.investor_content_class,
                "investorOwner": row.investor_owner,
            })
        })
        .collect();
    Ok(Json(serde_json::json!({ "products": products })))
}
