use axum::extract::State;
use axum::Json;
use serde_json::Value;

use crate::api::AppState;
use crate::error::AppError;

type ProductRow = (
    String,
    String,
    String,
    String,
    i32,
    String,
    bool,
    Option<String>,
    Option<String>,
    f64,
    Option<String>,
    String,
    Option<f64>,
    Option<i32>,
    Option<i32>,
    serde_json::Value,
);

pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let rows = sqlx::query_as::<_, ProductRow>(
        "SELECT code, name, loan_type, amortization, term_months, description, active,
                mnd_label, base_product_code, rate_adjustment, eligibility_base, agency,
                margin, exact_term_months, arm_initial_fixed_months, execution_paths
         FROM products ORDER BY code",
    )
    .fetch_all(&state.pool)
    .await?;

    let products: Vec<Value> = rows
        .into_iter()
        .map(
            |(
                code,
                name,
                loan_type,
                amortization,
                term_months,
                description,
                active,
                mnd_label,
                base_product_code,
                rate_adjustment,
                eligibility_base,
                agency,
                margin,
                exact_term_months,
                arm_initial_fixed_months,
                execution_paths,
            )| {
                serde_json::json!({
                    "code": code,
                    "name": name,
                    "loanType": loan_type,
                    "amortization": amortization,
                    "termMonths": term_months,
                    "description": description,
                    "active": active,
                    "mndLabel": mnd_label,
                    "baseProductCode": base_product_code,
                    "rateAdjustment": rate_adjustment,
                    "eligibilityBase": eligibility_base,
                    "agency": agency,
                    "margin": margin,
                    "exactTermMonths": exact_term_months,
                    "armInitialFixedMonths": arm_initial_fixed_months,
                    "executionPaths": execution_paths,
                })
            },
        )
        .collect();
    Ok(Json(serde_json::json!({ "products": products })))
}
