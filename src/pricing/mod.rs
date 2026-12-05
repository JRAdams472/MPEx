pub mod curve;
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
pub fn inject_product(
    loan: &serde_json::Value,
    code: &str,
    loan_type: &str,
    amortization: &str,
    term_months: i32,
    agency: &str,
) -> serde_json::Value {
    let mut ctx = loan.clone();
    ctx["product"] = serde_json::json!({
        "code": code,
        "loanType": loan_type,
        "amortization": amortization,
        "termMonths": term_months,
        "agency": agency,
    });
    ctx
}
