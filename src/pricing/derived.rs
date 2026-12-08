//! Pre-evaluation derived economic facts (MPE-425).
//!
//! Derivations are deterministic, product-scoped input preparation. They run
//! before the pure rules engine, never overwrite caller-supplied facts, and do
//! not encode agency/investor underwriting policy.

use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DerivedFact {
    pub path: String,
    pub value: Value,
    pub source: String,
    pub formula: String,
}

fn get_path<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}

fn number(value: &Value, path: &str) -> Option<f64> {
    get_path(value, path)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
}

fn fact_missing(value: &Value, path: &str) -> bool {
    get_path(value, path).is_none_or(Value::is_null)
}

fn set_path(value: &mut Value, path: &str, new_value: Value) {
    let mut parts = path.split('.').peekable();
    let mut current = value;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            current[part] = new_value;
            return;
        }
        if !current.get(part).is_some_and(Value::is_object) {
            current[part] = json!({});
        }
        current = current.get_mut(part).expect("path object ensured");
    }
}

fn round_cents(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn round_ratio(value: f64) -> f64 {
    (value * 1000.0).round() / 1000.0
}

fn amortizing_payment(amount: f64, annual_rate_percent: f64, term_months: u32) -> f64 {
    let monthly_rate = annual_rate_percent / 1200.0;
    if monthly_rate == 0.0 {
        return amount / f64::from(term_months);
    }
    let factor = (1.0 + monthly_rate).powi(-(term_months as i32));
    amount * monthly_rate / (1.0 - factor)
}

#[allow(clippy::too_many_arguments)]
fn record(
    ctx: &mut Value,
    derived: &mut serde_json::Map<String, Value>,
    facts: &mut Vec<DerivedFact>,
    path: &str,
    derived_key: &str,
    value: f64,
    source: &str,
    formula: &str,
) {
    set_path(ctx, path, json!(value));
    derived.insert(derived_key.to_string(), json!(value));
    facts.push(DerivedFact {
        path: path.to_string(),
        value: json!(value),
        source: source.to_string(),
        formula: formula.to_string(),
    });
}

/// Applies generic economic derivations to one product candidate. Fixed-rate
/// payment uses `loan.qualifyingRate` when supplied, otherwise `loan.noteRate`.
/// ARM payment requires `loan.qualifyingRate`; interest-only products are not
/// derived because both are agency/investor policy boundaries. DTI derivation
/// requires explicit monthly debt/income plus `additionalMonthlyHousingCost` so
/// taxes, insurance, HOA, and recurring MI are never silently treated as zero.
pub fn apply_product_fact_derivations(
    ctx: &mut Value,
    exact_term_months: u32,
    amortization: &str,
    interest_only: &str,
) -> Vec<DerivedFact> {
    let mut facts = Vec::new();
    let mut derived = serde_json::Map::new();

    if fact_missing(ctx, "transaction.financedFees.total") {
        let components = [
            number(ctx, "transaction.financedFees.upfrontMip"),
            number(ctx, "transaction.financedFees.vaFundingFee"),
            number(ctx, "transaction.financedFees.usdaGuaranteeFee"),
        ];
        if components.iter().any(Option::is_some) {
            let total = components.iter().flatten().sum::<f64>();
            record(
                ctx,
                &mut derived,
                &mut facts,
                "transaction.financedFees.total",
                "financedFeesTotal",
                round_cents(total),
                "derived.financedFeesTotal",
                "sum(explicit transaction.financedFees component inputs)",
            );
        }
    }

    if fact_missing(ctx, "loan.amount") {
        if let (Some(base), Some(fees)) = (
            number(ctx, "loan.baseAmount").filter(|v| *v >= 0.0),
            number(ctx, "transaction.financedFees.total").filter(|v| *v >= 0.0),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "loan.amount",
                "grossLoanAmount",
                round_cents(base + fees),
                "derived.financedAmount",
                "loan.baseAmount + transaction.financedFees.total",
            );
        }
    }

    if fact_missing(ctx, "loan.principalInterestPayment") && interest_only == "none" {
        let rate = number(ctx, "loan.qualifyingRate").or_else(|| {
            (amortization == "fixed")
                .then(|| number(ctx, "loan.noteRate"))
                .flatten()
        });
        if let (Some(amount), Some(rate)) = (
            number(ctx, "loan.amount").filter(|v| *v > 0.0),
            rate.filter(|v| *v >= 0.0),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "loan.principalInterestPayment",
                "principalInterestPayment",
                round_cents(amortizing_payment(amount, rate, exact_term_months)),
                "derived.payment",
                "amortizingPayment(loan.amount, rate, product.exactTermMonths)",
            );
        }
    }

    if fact_missing(ctx, "loan.proposedHousingPayment") {
        if let (Some(pi), Some(additional)) = (
            number(ctx, "loan.principalInterestPayment").filter(|v| *v >= 0.0),
            number(ctx, "loan.additionalMonthlyHousingCost").filter(|v| *v >= 0.0),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "loan.proposedHousingPayment",
                "proposedHousingPayment",
                round_cents(pi + additional),
                "derived.housingPayment",
                "loan.principalInterestPayment + loan.additionalMonthlyHousingCost",
            );
        }
    }

    if fact_missing(ctx, "loan.housingExpenseRatio") {
        if let (Some(housing), Some(income)) = (
            number(ctx, "loan.proposedHousingPayment").filter(|v| *v >= 0.0),
            number(ctx, "borrower.monthlyIncome").filter(|v| *v > 0.0),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "loan.housingExpenseRatio",
                "housingExpenseRatio",
                round_ratio((housing / income) * 100.0),
                "derived.housingExpenseRatio",
                "loan.proposedHousingPayment / borrower.monthlyIncome * 100",
            );
        }
    }

    if fact_missing(ctx, "loan.totalDti") {
        if let Some(legacy_dti) = number(ctx, "loan.dti") {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "loan.totalDti",
                "totalDti",
                legacy_dti,
                "derived.legacyDtiAlias",
                "loan.dti",
            );
        } else if let (Some(housing), Some(debt), Some(income)) = (
            number(ctx, "loan.proposedHousingPayment").filter(|v| *v >= 0.0),
            number(ctx, "borrower.monthlyDebt").filter(|v| *v >= 0.0),
            number(ctx, "borrower.monthlyIncome").filter(|v| *v > 0.0),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "loan.totalDti",
                "totalDti",
                round_ratio(((housing + debt) / income) * 100.0),
                "derived.totalDti",
                "(loan.proposedHousingPayment + borrower.monthlyDebt) / borrower.monthlyIncome * 100",
            );
        }
    }

    if fact_missing(ctx, "transaction.refinanceBenefit.paymentReductionAmount") {
        if let (Some(current), Some(proposed)) = (
            number(ctx, "existingLoan.currentPayment"),
            number(ctx, "existingLoan.proposedPayment"),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "transaction.refinanceBenefit.paymentReductionAmount",
                "paymentReductionAmount",
                round_cents(current - proposed),
                "derived.paymentReduction",
                "existingLoan.currentPayment - existingLoan.proposedPayment",
            );
        }
    }

    if fact_missing(ctx, "transaction.refinanceBenefit.paymentReductionPercent") {
        if let (Some(reduction), Some(current)) = (
            number(ctx, "transaction.refinanceBenefit.paymentReductionAmount"),
            number(ctx, "existingLoan.currentPayment").filter(|v| *v != 0.0),
        ) {
            record(
                ctx,
                &mut derived,
                &mut facts,
                "transaction.refinanceBenefit.paymentReductionPercent",
                "paymentReductionPercent",
                round_ratio((reduction / current) * 100.0),
                "derived.paymentReduction",
                "transaction.refinanceBenefit.paymentReductionAmount / existingLoan.currentPayment * 100",
            );
        }
    }

    if !derived.is_empty() {
        ctx["derived"] = Value::Object(derived);
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_payment_and_dti_are_product_term_dependent() {
        let mut thirty = json!({
            "loan": {"amount": 300000.0, "noteRate": 6.5, "additionalMonthlyHousingCost": 400.0},
            "borrower": {"monthlyIncome": 6000.0, "monthlyDebt": 800.0}
        });
        let mut fifteen = thirty.clone();
        let thirty_facts = apply_product_fact_derivations(&mut thirty, 360, "fixed", "none");
        let fifteen_facts = apply_product_fact_derivations(&mut fifteen, 180, "fixed", "none");
        let thirty_payment = number(&thirty, "loan.principalInterestPayment").unwrap();
        let fifteen_payment = number(&fifteen, "loan.principalInterestPayment").unwrap();
        assert!(fifteen_payment > thirty_payment);
        assert!(
            number(&fifteen, "loan.totalDti").unwrap() > number(&thirty, "loan.totalDti").unwrap()
        );
        assert!(thirty_facts.iter().any(|fact| fact.path == "loan.totalDti"));
        assert!(fifteen_facts
            .iter()
            .any(|fact| fact.path == "loan.totalDti"));
    }

    #[test]
    fn financed_fee_ratio_and_refi_arithmetic_is_transparent() {
        let mut ctx = json!({
            "loan": {"baseAmount": 300000.0, "proposedHousingPayment": 2400.0},
            "borrower": {"monthlyIncome": 8000.0},
            "transaction": {"financedFees": {"upfrontMip": 3500.0, "vaFundingFee": 2150.0}},
            "existingLoan": {"currentPayment": 2600.0, "proposedPayment": 2400.0}
        });
        let facts = apply_product_fact_derivations(&mut ctx, 360, "fixed", "none");
        assert_eq!(number(&ctx, "transaction.financedFees.total"), Some(5650.0));
        assert_eq!(number(&ctx, "loan.amount"), Some(305650.0));
        assert_eq!(number(&ctx, "loan.housingExpenseRatio"), Some(30.0));
        assert_eq!(
            number(&ctx, "transaction.refinanceBenefit.paymentReductionAmount"),
            Some(200.0)
        );
        assert_eq!(
            number(&ctx, "transaction.refinanceBenefit.paymentReductionPercent"),
            Some(7.692)
        );
        for path in [
            "transaction.financedFees.total",
            "loan.amount",
            "loan.housingExpenseRatio",
            "transaction.refinanceBenefit.paymentReductionAmount",
            "transaction.refinanceBenefit.paymentReductionPercent",
        ] {
            assert!(facts.iter().any(|fact| fact.path == path), "{path}");
        }
    }

    #[test]
    fn supplied_facts_and_arm_policy_inputs_are_not_invented() {
        let mut supplied = json!({
            "loan": {"amount": 300000.0, "noteRate": 6.5, "principalInterestPayment": 2000.0, "totalDti": 44.0}
        });
        assert!(apply_product_fact_derivations(&mut supplied, 360, "fixed", "none").is_empty());
        assert_eq!(
            number(&supplied, "loan.principalInterestPayment"),
            Some(2000.0)
        );

        let mut legacy = json!({"loan": {"dti": 41.25}});
        let legacy_facts = apply_product_fact_derivations(&mut legacy, 360, "fixed", "none");
        assert_eq!(number(&legacy, "loan.totalDti"), Some(41.25));
        assert!(legacy_facts
            .iter()
            .any(|fact| fact.source == "derived.legacyDtiAlias"));

        let mut arm = json!({"loan": {"amount": 300000.0, "noteRate": 6.5}});
        assert!(apply_product_fact_derivations(&mut arm, 360, "arm", "none").is_empty());
        arm["loan"]["qualifyingRate"] = json!(7.5);
        assert!(apply_product_fact_derivations(&mut arm, 360, "arm", "none")
            .iter()
            .any(|fact| fact.path == "loan.principalInterestPayment"));
    }
}
