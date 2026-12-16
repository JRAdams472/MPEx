//! Conservative catalog prevalidation metadata (MPE-444).
//!
//! Prevalidation is not a heuristic credit-policy shortcut. It is structured
//! catalog evidence that can reject a candidate only when a caller-supplied or
//! derived fact is present and conclusively violates an owned constraint.
//! Missing, null, or type-incompatible facts always fall through to the normal
//! decision evaluation.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PREVALIDATION_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrevalidationSpec {
    /// Schema version. Version 1 is the conservative structured-comparison shape.
    pub version: u32,
    /// Source provenance copied onto generated reasons. The object shape is
    /// deliberately catalog-owned so agency, investor, and synthetic sources can
    /// carry their normal citation metadata without a parallel enum.
    pub source: Value,
    pub rules: Vec<PrevalidationRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PrevalidationRule {
    /// Stable public reason id. Catalog-prevalidation ids are namespaced with
    /// `catalog.` so they cannot masquerade as decision-emitted policy rows.
    pub id: String,
    /// Dot-separated canonical loan-context path, for example `loan.amount` or
    /// `property.occupancy`. Missing/null values never fail prevalidation.
    pub path: String,
    pub op: PrevalidationOperator,
    /// Numeric bound for `min`/`max` operators.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    /// Closed allowed set (`in`) or explicit impossible set (`notIn`) for
    /// categorical operators.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<Value>,
    /// Optional applicability guard over the same evaluation context. Guards are
    /// used only to narrow a constraint (for example occupancy exceptions on a
    /// streamline execution); compile/runtime failure is conservative and means
    /// the rule does not fire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// Decision reason mirrored by this catalog rule. When an attached overlay
    /// suppresses or relaxes that reason, prevalidation must stand down: the
    /// overlay may intentionally rescue the normal decision outcome.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mirrors_reason_id: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PrevalidationOperator {
    /// Fail when a present value is outside the closed `values` set.
    In,
    /// Fail only when a present value is explicitly in the impossible `values` set.
    NotIn,
    /// Fail when a present numeric value is below `value`.
    Min,
    /// Fail when a present numeric value is above `value`.
    Max,
}

#[derive(Debug, Clone)]
pub struct PrevalidationFailure {
    pub rule_id: String,
    pub owner: String,
    pub reason: Value,
}

impl PrevalidationSpec {
    pub fn parse(value: &Value, owner: &str) -> Result<Self, String> {
        let spec: Self = serde_json::from_value(value.clone())
            .map_err(|err| format!("invalid prevalidation spec for {owner}: {err}"))?;
        spec.validate(owner)?;
        Ok(spec)
    }

    pub fn validate(&self, owner: &str) -> Result<(), String> {
        if self.version != PREVALIDATION_VERSION {
            return Err(format!(
                "prevalidation version for {owner} must be {PREVALIDATION_VERSION}, got {}",
                self.version
            ));
        }
        if !self
            .source
            .as_object()
            .is_some_and(|source| !source.is_empty())
        {
            return Err(format!(
                "prevalidation source for {owner} must be a non-empty provenance object"
            ));
        }
        if !self
            .source
            .get("document")
            .or_else(|| self.source.get("type"))
            .and_then(Value::as_str)
            .is_some_and(|value| !value.trim().is_empty())
        {
            return Err(format!(
                "prevalidation source for {owner} must identify a document or source type"
            ));
        }
        if self.rules.is_empty() {
            return Err(format!("prevalidation rules for {owner} must be non-empty"));
        }
        let mut ids = Vec::new();
        for rule in &self.rules {
            validate_rule(rule, owner)?;
            ids.push(rule.id.as_str());
        }
        let mut unique = ids.clone();
        unique.sort();
        unique.dedup();
        if unique.len() != ids.len() {
            return Err(format!("prevalidation rule ids for {owner} must be unique"));
        }
        Ok(())
    }
}

fn validate_rule(rule: &PrevalidationRule, owner: &str) -> Result<(), String> {
    let valid_id = rule.id.starts_with("catalog.")
        && rule.id.len() > "catalog.".len()
        && rule.id.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-' | '_')
        });
    if !valid_id {
        return Err(format!(
            "prevalidation rule id for {owner} must be a lowercase catalog.* identifier, got {:?}",
            rule.id
        ));
    }
    if rule.path.trim().is_empty()
        || rule
            .path
            .split('.')
            .any(|segment| segment.trim().is_empty())
        || rule.path.chars().any(char::is_whitespace)
    {
        return Err(format!(
            "prevalidation rule {:?} for {owner} has invalid path {:?}",
            rule.id, rule.path
        ));
    }
    if rule.message.trim().is_empty() {
        return Err(format!(
            "prevalidation rule {:?} for {owner} must have a non-empty message",
            rule.id
        ));
    }
    match rule.op {
        PrevalidationOperator::In | PrevalidationOperator::NotIn => {
            if rule.values.is_empty() {
                return Err(format!(
                    "prevalidation rule {:?} for {owner} requires non-empty values",
                    rule.id
                ));
            }
            if rule.value.is_some() {
                return Err(format!(
                    "prevalidation rule {:?} for {owner} cannot combine values with value",
                    rule.id
                ));
            }
            if rule.values.iter().any(Value::is_null) {
                return Err(format!(
                    "prevalidation rule {:?} for {owner} cannot use null as a categorical value; missing facts never prevalidate",
                    rule.id
                ));
            }
        }
        PrevalidationOperator::Min | PrevalidationOperator::Max => {
            if !rule.value.is_some_and(f64::is_finite) {
                return Err(format!(
                    "prevalidation rule {:?} for {owner} requires a finite numeric value",
                    rule.id
                ));
            }
            if !rule.values.is_empty() {
                return Err(format!(
                    "prevalidation rule {:?} for {owner} cannot combine value with values",
                    rule.id
                ));
            }
        }
    }
    if let Some(when) = &rule.when {
        if when.trim().is_empty() {
            return Err(format!(
                "prevalidation rule {:?} for {owner} has an empty when guard",
                rule.id
            ));
        }
        zen_expression::compile_expression(when).map_err(|err| {
            format!(
                "prevalidation rule {:?} for {owner} has invalid when guard: {err}",
                rule.id
            )
        })?;
    }
    if let Some(mirrored) = &rule.mirrors_reason_id {
        let valid = !mirrored.trim().is_empty()
            && mirrored.chars().all(|ch| {
                ch.is_ascii_lowercase() || ch.is_ascii_digit() || matches!(ch, '.' | '-' | '_')
            });
        if !valid {
            return Err(format!(
                "prevalidation rule {:?} for {owner} has invalid mirrorsReasonId {:?}",
                rule.id, mirrored
            ));
        }
    }
    Ok(())
}

/// Evaluates prevalidation specs in the caller-provided deterministic order.
/// The first conclusive failure wins because one hard catalog exclusion is
/// enough to skip the expensive decision pass. Absent/null/type-incompatible
/// facts never fail.
pub fn evaluate_prevalidation<'a>(
    context: &Value,
    specs: impl IntoIterator<Item = (&'a str, &'a PrevalidationSpec)>,
) -> Option<PrevalidationFailure> {
    evaluate_prevalidation_with_rescinded(context, specs, &std::collections::BTreeSet::new())
}

/// Variant used by product search when exact overlay attachments are known.
/// `rescinded_reason_ids` is the union of overlay suppress/relax ids. A rule
/// whose mirrored decision reason is in that set cannot be treated as a hard
/// catalog exclusion for that exact row.
pub fn evaluate_prevalidation_with_rescinded<'a>(
    context: &Value,
    specs: impl IntoIterator<Item = (&'a str, &'a PrevalidationSpec)>,
    rescinded_reason_ids: &std::collections::BTreeSet<String>,
) -> Option<PrevalidationFailure> {
    for (owner, spec) in specs {
        for rule in &spec.rules {
            if rule
                .mirrors_reason_id
                .as_ref()
                .is_some_and(|reason_id| rescinded_reason_ids.contains(reason_id))
            {
                continue;
            }
            let Some(actual) = value_at_path(context, &rule.path) else {
                continue;
            };
            if actual.is_null() || !violates(rule, actual) {
                continue;
            }
            // Evaluate applicability guards only after a present fact violates
            // the comparison. This keeps the common no-failure path cheap while
            // preserving conservative semantics: false/error guards never fire.
            if rule
                .when
                .as_deref()
                .is_some_and(|when| !eval_guard(when, context))
            {
                continue;
            }
            let mut detail = json!({
                "owner": owner,
                "path": rule.path,
                "operator": rule.op,
                "actual": actual,
                "source": spec.source,
            });
            match rule.op {
                PrevalidationOperator::In | PrevalidationOperator::NotIn => {
                    detail["values"] = json!(rule.values);
                }
                PrevalidationOperator::Min | PrevalidationOperator::Max => {
                    detail["value"] = json!(rule.value);
                }
            }
            if let Some(when) = &rule.when {
                detail["when"] = json!(when);
            }
            if let Some(mirrored) = &rule.mirrors_reason_id {
                detail["mirrorsReasonId"] = json!(mirrored);
            }
            return Some(PrevalidationFailure {
                rule_id: rule.id.clone(),
                owner: owner.to_string(),
                reason: json!({
                    "id": rule.id,
                    "message": rule.message,
                    "source": "catalogPrevalidation",
                    "catalogPrevalidation": detail,
                }),
            });
        }
    }
    None
}

fn eval_guard(expression: &str, context: &Value) -> bool {
    zen_expression::evaluate_expression(expression, context.clone().into())
        .ok()
        .and_then(|value| serde_json::to_value(value).ok())
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

fn value_at_path<'a>(context: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = context;
    for segment in path.split('.') {
        current = current.get(segment)?;
    }
    Some(current)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum JsonNumber {
    PosInt(u64),
    NegInt(i64),
    Float(f64),
}

fn classify_json_number(number: &serde_json::Number) -> JsonNumber {
    if let Some(value) = number.as_u64() {
        JsonNumber::PosInt(value)
    } else if let Some(value) = number.as_i64() {
        JsonNumber::NegInt(value)
    } else {
        JsonNumber::Float(number.as_f64().expect("JSON number as f64"))
    }
}

/// Exact numeric equality across integer/float JSON representations. The
/// integer casts are guarded to the exactly representable half-open integer
/// range, so large distinct integers cannot collapse through f64 rounding.
fn json_numbers_equal(left: &serde_json::Number, right: &serde_json::Number) -> bool {
    match (classify_json_number(left), classify_json_number(right)) {
        (JsonNumber::PosInt(left), JsonNumber::PosInt(right)) => left == right,
        (JsonNumber::NegInt(left), JsonNumber::NegInt(right)) => left == right,
        (JsonNumber::Float(left), JsonNumber::Float(right)) => left == right,
        (JsonNumber::PosInt(int), JsonNumber::Float(float))
        | (JsonNumber::Float(float), JsonNumber::PosInt(int)) => float_equals_u64(float, int),
        (JsonNumber::NegInt(int), JsonNumber::Float(float))
        | (JsonNumber::Float(float), JsonNumber::NegInt(int)) => float_equals_i64(float, int),
        _ => false,
    }
}

fn float_equals_u64(float: f64, int: u64) -> bool {
    float.is_finite()
        && float.fract() == 0.0
        && (0.0..18_446_744_073_709_551_616.0).contains(&float)
        && float as u64 == int
}

fn float_equals_i64(float: f64, int: i64) -> bool {
    float.is_finite()
        && float.fract() == 0.0
        && (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&float)
        && float as i64 == int
}

/// JSON numbers are one logical numeric type in the loan contract even
/// though serde_json preserves integer/float representations. Rule outcomes
/// compare numerically, so catalog prevalidation must do the same; otherwise
/// `1.0` would be treated as outside an allowed `[1]` set. Compound values
/// compare recursively for completeness, though seeded v1 rules use scalars.
fn json_semantically_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(left), Value::Number(right)) => json_numbers_equal(left, right),
        (Value::Array(left), Value::Array(right)) => {
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| json_semantically_equal(left, right))
        }
        (Value::Object(left), Value::Object(right)) => {
            left.len() == right.len()
                && left.iter().all(|(key, left_value)| {
                    right
                        .get(key)
                        .is_some_and(|right_value| json_semantically_equal(left_value, right_value))
                })
        }
        _ => left == right,
    }
}

fn same_json_type(left: &Value, right: &Value) -> bool {
    matches!(
        (left, right),
        (Value::Bool(_), Value::Bool(_))
            | (Value::Number(_), Value::Number(_))
            | (Value::String(_), Value::String(_))
            | (Value::Array(_), Value::Array(_))
            | (Value::Object(_), Value::Object(_))
    )
}

fn violates(rule: &PrevalidationRule, actual: &Value) -> bool {
    match rule.op {
        // Closed-set membership is meaningful only within a compatible JSON
        // type. A numeric occupancy or string-valued units field is malformed
        // input for the normal decision layer to handle, not affirmative
        // evidence that the catalog constraint was violated.
        PrevalidationOperator::In => {
            rule.values
                .iter()
                .any(|allowed| same_json_type(allowed, actual))
                && !rule
                    .values
                    .iter()
                    .any(|allowed| json_semantically_equal(allowed, actual))
        }
        PrevalidationOperator::NotIn => rule
            .values
            .iter()
            .any(|rejected| json_semantically_equal(rejected, actual)),
        PrevalidationOperator::Min => actual
            .as_f64()
            .zip(rule.value)
            .is_some_and(|(actual, minimum)| actual < minimum),
        PrevalidationOperator::Max => actual
            .as_f64()
            .zip(rule.value)
            .is_some_and(|(actual, maximum)| actual > maximum),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> PrevalidationSpec {
        PrevalidationSpec::parse(
            &json!({
                "version": 1,
                "source": {"type": "test", "document": "fixture"},
                "rules": [
                    {
                        "id": "catalog.test.occupancy",
                        "path": "property.occupancy",
                        "op": "in",
                        "values": ["primary"],
                        "message": "primary occupancy required"
                    },
                    {
                        "id": "catalog.test.amount",
                        "path": "loan.amount",
                        "op": "max",
                        "value": 500000,
                        "message": "amount too high"
                    }
                ]
            }),
            "product:TEST",
        )
        .expect("valid spec")
    }

    #[test]
    fn present_violating_facts_fail() {
        let failure = evaluate_prevalidation(
            &json!({"property": {"occupancy": "investment"}}),
            [("product:TEST", &spec())],
        )
        .expect("occupancy failure");
        assert_eq!(failure.rule_id, "catalog.test.occupancy");
        assert_eq!(failure.reason["source"], "catalogPrevalidation");
    }

    #[test]
    fn missing_and_type_incompatible_facts_do_not_fail() {
        assert!(evaluate_prevalidation(&json!({}), [("product:TEST", &spec())]).is_none());
        assert!(evaluate_prevalidation(
            &json!({"loan": {"amount": "600000"}}),
            [("product:TEST", &spec())]
        )
        .is_none());
        assert!(evaluate_prevalidation(
            &json!({"property": {"occupancy": 7}}),
            [("product:TEST", &spec())]
        )
        .is_none());
    }

    #[test]
    fn not_in_rejects_only_explicit_impossible_values() {
        let spec = PrevalidationSpec::parse(
            &json!({
                "version": 1,
                "source": {"type": "test"},
                "rules": [{
                    "id": "catalog.test.coe",
                    "path": "borrower.va.coeStatus",
                    "op": "notIn",
                    "values": ["notConfirmed"],
                    "message": "COE not confirmed"
                }]
            }),
            "product:VA",
        )
        .unwrap();
        assert!(evaluate_prevalidation(
            &json!({"borrower": {"va": {"coeStatus": "notConfirmed"}}}),
            [("product:VA", &spec)]
        )
        .is_some());
        assert!(evaluate_prevalidation(
            &json!({"borrower": {"va": {"coeStatus": "futureStatus"}}}),
            [("product:VA", &spec)]
        )
        .is_none());
    }

    #[test]
    fn mirrored_reason_stands_down_when_overlay_rescinds_it() {
        let spec = PrevalidationSpec::parse(
            &json!({
                "version": 1,
                "source": {"type": "test"},
                "rules": [{
                    "id": "catalog.test.occupancy",
                    "path": "property.occupancy",
                    "op": "in",
                    "values": ["primary"],
                    "mirrorsReasonId": "occupancy.primary",
                    "message": "primary occupancy required"
                }]
            }),
            "product:TEST",
        )
        .unwrap();
        let context = json!({"property": {"occupancy": "investment"}});
        assert!(evaluate_prevalidation(&context, [("product:TEST", &spec)]).is_some());
        let rescinded = std::collections::BTreeSet::from(["occupancy.primary".to_string()]);
        assert!(evaluate_prevalidation_with_rescinded(
            &context,
            [("product:TEST", &spec)],
            &rescinded
        )
        .is_none());
    }

    #[test]
    fn numeric_representation_does_not_change_membership() {
        let spec = PrevalidationSpec::parse(
            &json!({
                "version": 1,
                "source": {"type": "test"},
                "rules": [{
                    "id": "catalog.test.units",
                    "path": "loan.units",
                    "op": "in",
                    "values": [1],
                    "message": "one unit required"
                }]
            }),
            "product:TEST",
        )
        .unwrap();
        assert!(evaluate_prevalidation(
            &json!({"loan": {"units": 1.0}}),
            [("product:TEST", &spec)]
        )
        .is_none());
        assert!(evaluate_prevalidation(
            &json!({"loan": {"units": 2.0}}),
            [("product:TEST", &spec)]
        )
        .is_some());

        let large = 9_007_199_254_740_993_u64;
        assert!(crate::rules::prevalidation::json_numbers_equal(
            &serde_json::Number::from(large),
            &serde_json::Number::from(large),
        ));
        assert!(!crate::rules::prevalidation::json_numbers_equal(
            &serde_json::Number::from(large),
            &serde_json::Number::from_f64(9_007_199_254_740_992.0).unwrap(),
        ));
    }

    #[test]
    fn invalid_shape_is_rejected() {
        let err = PrevalidationSpec::parse(
            &json!({
                "version": 1,
                "source": {"type": "test"},
                "rules": [{
                    "id": "test.bad",
                    "path": "loan.amount",
                    "op": "max",
                    "value": 1,
                    "message": "bad id"
                }]
            }),
            "product:TEST",
        )
        .unwrap_err();
        assert!(err.contains("catalog.*"), "{err}");
    }
}
