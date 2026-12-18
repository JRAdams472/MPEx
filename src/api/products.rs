use axum::extract::State;
use axum::Json;
use serde_json::Value;
use sqlx::FromRow;

use crate::api::AppState;
use crate::error::AppError;

#[derive(FromRow)]
pub(crate) struct ProductRow {
    pub(crate) code: String,
    pub(crate) name: String,
    pub(crate) loan_type: String,
    pub(crate) amortization: String,
    pub(crate) term_months: i32,
    pub(crate) description: String,
    pub(crate) active: bool,
    pub(crate) mnd_label: Option<String>,
    pub(crate) base_product_code: Option<String>,
    pub(crate) rate_adjustment: f64,
    pub(crate) eligibility_base: Option<String>,
    pub(crate) agency: String,
    pub(crate) margin: Option<f64>,
    pub(crate) exact_term_months: Option<i32>,
    pub(crate) arm_initial_fixed_months: Option<i32>,
    pub(crate) execution_paths: Value,
    pub(crate) product_family: String,
    pub(crate) investor: Option<String>,
    pub(crate) arm_index: Option<String>,
    pub(crate) arm_margin: Option<f64>,
    pub(crate) arm_cap_family: Option<String>,
    pub(crate) interest_only: String,
    pub(crate) catalog_lane: String,
    pub(crate) prevalidation: Option<Value>,
    pub(crate) rate_sheet_key: Option<String>,
    pub(crate) investor_kind: Option<String>,
    pub(crate) investor_content_class: Option<String>,
    pub(crate) investor_owner: Option<String>,
}

impl ProductRow {
    pub(crate) fn to_json(&self) -> Value {
        serde_json::json!({
            "code": self.code,
            "name": self.name,
            "loanType": self.loan_type,
            "amortization": self.amortization,
            "termMonths": self.term_months,
            "description": self.description,
            "active": self.active,
            "mndLabel": self.mnd_label,
            "baseProductCode": self.base_product_code,
            "rateAdjustment": self.rate_adjustment,
            "eligibilityBase": self.eligibility_base,
            "agency": self.agency,
            "margin": self.margin,
            "exactTermMonths": self.exact_term_months,
            "armInitialFixedMonths": self.arm_initial_fixed_months,
            "executionPaths": self.execution_paths,
            "productFamily": self.product_family,
            "investor": self.investor,
            "armIndex": self.arm_index,
            "armMargin": self.arm_margin,
            "armCapFamily": self.arm_cap_family,
            "interestOnly": self.interest_only,
            "catalogLane": self.catalog_lane,
            "prevalidation": self.prevalidation,
            "rateSheetKey": self.rate_sheet_key,
            "effectiveRateSheetKey": self.rate_sheet_key.clone().unwrap_or_else(|| self.code.clone()),
            "investorKind": self.investor_kind,
            "investorContentClass": self.investor_content_class,
            "investorOwner": self.investor_owner,
        })
    }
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

    let products: Vec<Value> = rows.into_iter().map(|row| row.to_json()).collect();
    Ok(Json(serde_json::json!({ "products": products })))
}
