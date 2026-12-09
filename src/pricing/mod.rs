pub mod curve;
pub mod derived;
pub mod eligibility;
pub mod overlays;
pub mod pipeline;
pub mod search;
pub mod settings;
pub mod variants;

/// Injects the product being evaluated into the rule context (MPE-346).
/// `products.term_months` is the product's term-bucket anchor, so shared base
/// decisions and matrices can express per-bucket rules without duplicating
/// product-code constants. This is additive context: the submitted loan JSON
/// is otherwise unchanged.
pub struct ProductContext<'a> {
    pub code: &'a str,
    pub loan_type: &'a str,
    pub amortization: &'a str,
    pub term_months: i32,
    pub agency: &'a str,
    pub investor: Option<&'a str>,
    /// Explicit shared-sheet association when present; the product code is
    /// the compatibility fallback.
    pub rate_sheet_key: Option<&'a str>,
    pub interest_only: &'a str,
}

pub fn inject_product(loan: &serde_json::Value, product: ProductContext<'_>) -> serde_json::Value {
    let mut ctx = loan.clone();
    ctx["product"] = serde_json::json!({
        "code": product.code,
        "loanType": product.loan_type,
        "amortization": product.amortization,
        "termMonths": product.term_months,
        "agency": product.agency,
        "investor": product.investor,
        "interestOnly": product.interest_only,
        "rateSheetKey": product.rate_sheet_key.unwrap_or(product.code),
    });
    ctx
}
