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
}

pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let rows = sqlx::query_as::<_, ProductRow>(
        "SELECT code, name, loan_type, amortization, term_months, description, active,
                mnd_label, base_product_code, rate_adjustment, eligibility_base, agency,
                margin, exact_term_months, arm_initial_fixed_months, execution_paths,
                product_family, investor, arm_index, arm_margin, arm_cap_family, interest_only,
                catalog_lane
         FROM products ORDER BY code",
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
            })
        })
        .collect();
    Ok(Json(serde_json::json!({ "products": products })))
}
