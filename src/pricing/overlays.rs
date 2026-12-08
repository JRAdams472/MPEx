//! Program/feature overlay resolution (MPE-345) — pure functions of the
//! snapshot plus the loan. No DB I/O, no clock, no randomness: attachment is
//! part of the eval context exactly like decisions and matrices.

use serde_json::Value;

use crate::rules::program::{applies_to, ProgramSpec};
use crate::rules::snapshot::ProgramMeta;

/// A program attached to the loan being evaluated, with provenance.
#[derive(Debug, Clone)]
pub struct AttachedProgram {
    pub key: String,
    pub spec: ProgramSpec,
    /// manual = requested in scenario.programs; auto = autoWhen matched.
    pub source: &'static str,
}

/// Injects the resolved conforming-limit context into a loan clone so
/// overlay expressions (`autoWhen`, relax/additional rules) can reference
/// `limits.conforming`. The limit itself is resolved once per request by
/// evaluating the `limits.conforming` matrix — data, not a constant.
pub fn inject_limits(loan: &Value, conforming: Option<f64>) -> Value {
    let mut ctx = loan.clone();
    if let Some(limit) = conforming {
        ctx["limits"]["conforming"] = Value::from(limit);
    }
    ctx
}

/// Evaluates a standard ZEN expression against the loan context. Errors and
/// non-boolean results are false — a broken overlay rule never attaches or
/// fires (write-time validation owns correctness; eval-time failure means
/// the rule can't prove its condition).
pub fn eval_when(expr: &str, ctx: &Value) -> bool {
    zen_expression::evaluate_expression(expr, ctx.clone().into())
        .ok()
        .and_then(|v| serde_json::to_value(v).ok())
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

/// Resolves which programs attach to this loan at the loan level (manual
/// requests + auto-attach), before per-product `appliesTo` filtering.
/// Deterministic: programs iterate in snapshot order (sorted by key) and a
/// program attaching both ways reports manual — the explicit request wins.
pub fn attachment_source(key: &str, spec: &ProgramSpec, loan_ctx: &Value) -> Option<&'static str> {
    let requested: Vec<&str> = loan_ctx
        .get("scenario")
        .and_then(|s| s.get("programs"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mode = spec.attachment.mode.as_str();
    let manual = mode != "auto" && requested.contains(&key);
    let auto = mode != "manual"
        && spec
            .attachment
            .auto_when
            .as_deref()
            .is_some_and(|expr| eval_when(expr, loan_ctx));
    if manual {
        Some("manual")
    } else if auto {
        Some("auto")
    } else {
        None
    }
}

pub fn resolve_attachments(loan_ctx: &Value, programs: &[ProgramMeta]) -> Vec<AttachedProgram> {
    let mut attached = Vec::new();
    for meta in programs {
        if let Some(source) = attachment_source(&meta.key, &meta.spec, loan_ctx) {
            attached.push(AttachedProgram {
                key: meta.key.clone(),
                spec: meta.spec.clone(),
                source,
            });
        }
    }
    attached
}

/// True when a program artifact may apply to the product execution context.
pub fn applies_to_product(
    spec: &ProgramSpec,
    loan_ctx: &Value,
    product_amortization: &str,
    product_agency: &str,
    product_investor: Option<&str>,
) -> bool {
    let loan_type = loan_ctx
        .get("loan")
        .and_then(|l| l.get("type"))
        .and_then(Value::as_str);
    applies_to(
        spec,
        loan_type,
        product_amortization,
        product_agency,
        product_investor,
    )
}

/// Per-product attachment filter — `appliesTo` matches loan type and the
/// product's amortization (the product IS the curve).
pub fn for_product(
    attached: &[AttachedProgram],
    loan_ctx: &Value,
    product_amortization: &str,
    product_agency: &str,
    product_investor: Option<&str>,
) -> Vec<AttachedProgram> {
    attached
        .iter()
        .filter(|p| {
            applies_to_product(
                &p.spec,
                loan_ctx,
                product_amortization,
                product_agency,
                product_investor,
            )
        })
        .cloned()
        .collect()
}

/// Applies the eligibility deltas of the attached programs to a merged
/// base+product verdict (MPE-345). Returns the final reasons list — the
/// verdict derives from it (`eligible = reasons.is_empty()`), exactly the
/// contract the decisions themselves use.
///
/// Order of operations (deterministic by construction):
/// 1. Suppressions for ALL attached programs first — they target base and
///    product reasons only, never reasons other programs emit.
/// 2. Relax re-checks and additional rules per program in key order —
///    a relaxed rule that still fails emits with `program:<code>` source,
///    so provenance records a relaxation rather than a silent skip.
pub fn apply_eligibility_deltas(
    reasons: Vec<Value>,
    attached: &[AttachedProgram],
    loan_ctx: &Value,
) -> Vec<Value> {
    if attached.is_empty() {
        return reasons;
    }
    // 1. Suppression pass — union across programs (a reason any attached
    //    program waives is waived).
    let suppressed: Vec<&str> = attached
        .iter()
        .filter_map(|p| p.spec.eligibility.as_ref())
        .flat_map(|e| e.suppress_reasons.iter().map(String::as_str))
        .collect();
    let mut out: Vec<Value> = if suppressed.is_empty() {
        reasons
    } else {
        reasons
            .into_iter()
            .filter(|r| {
                r.get("id")
                    .and_then(Value::as_str)
                    .is_none_or(|id| !suppressed.contains(&id))
            })
            .collect()
    };
    // 2. Relax + additional rules, per program in key order.
    let mut rule_ctx = loan_ctx.clone();
    if !rule_ctx.get("variant").is_some_and(Value::is_object) {
        let program_set: Vec<Value> = attached
            .iter()
            .map(|program| Value::String(program.key.clone()))
            .collect();
        rule_ctx["variant"] = serde_json::json!({"programSet": program_set});
    }
    for program in attached {
        let Some(delta) = &program.spec.eligibility else {
            continue;
        };
        let source = format!("program:{}", program.key);
        for relax in &delta.relax {
            if eval_when(&relax.when, &rule_ctx) {
                out.push(serde_json::json!({
                    "id": relax.reason_id,
                    "message": relax.message,
                    "source": source,
                }));
            }
        }
        for rule in &delta.additional_rules {
            if eval_when(&rule.when, &rule_ctx) {
                out.push(serde_json::json!({
                    "id": rule.reason_id,
                    "message": rule.message,
                    "source": source,
                }));
            }
        }
    }
    out
}

/// Exclusion groups suppressed by any of the attached programs — returns
/// the group mapped to the first suppressing program (key order), so the
/// waterfall's `suppressedBy` is deterministic when several programs waive
/// the same group.
pub fn suppressed_groups(attached: &[AttachedProgram]) -> Vec<(String, String)> {
    let mut groups: Vec<(String, String)> = Vec::new();
    for program in attached {
        let Some(pricing) = &program.spec.pricing else {
            continue;
        };
        for group in &pricing.suppress_groups {
            if !groups.iter().any(|(g, _)| g == group) {
                groups.push((group.clone(), format!("program:{}", program.key)));
            }
        }
    }
    groups
}

/// Matrix keys any program in the snapshot declares as overlay-scoped —
/// they never apply unless their program is attached.
pub fn overlay_matrix_keys(programs: &[ProgramMeta]) -> Vec<String> {
    let mut keys: Vec<String> = programs
        .iter()
        .filter_map(|p| p.spec.pricing.as_ref())
        .flat_map(|pr| pr.matrices.iter().cloned())
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn program(key: &str, mode: &str, auto_when: Option<&str>) -> ProgramMeta {
        let spec = json!({
            "code": key,
            "name": key,
            "attachment": match auto_when {
                Some(expr) => json!({"mode": mode, "autoWhen": expr}),
                None => json!({"mode": mode}),
            },
            "eligibility": {
                "suppressReasons": ["ltv.max"],
                "relax": [{"reasonId": "ltv.max", "when": "loan.ltv > 97", "message": "relaxed"}],
                "additionalRules": [{"when": "borrower.amiRatio > 80", "reasonId": "ami.max", "message": "ami cap"}]
            },
            "pricing": {"suppressGroups": ["ficoLtv"], "matrices": ["llpa.x"]}
        });
        ProgramMeta {
            key: key.into(),
            spec: ProgramSpec::parse(&spec, key).unwrap(),
        }
    }

    #[test]
    fn manual_request_attaches_when_mode_allows() {
        let programs = vec![
            program("homeReady", "both", Some("false")),
            program("autoOnly", "auto", Some("false")),
        ];
        let loan = json!({"scenario": {"programs": ["homeReady", "autoOnly"]}});
        let attached = resolve_attachments(&loan, &programs);
        assert_eq!(attached.len(), 1);
        assert_eq!(attached[0].key, "homeReady");
        assert_eq!(attached[0].source, "manual");
    }

    #[test]
    fn auto_attach_evaluates_expression() {
        let programs = vec![program("highBalance", "auto", Some("loan.amount > 766550"))];
        let big = json!({"loan": {"amount": 800000}});
        let small = json!({"loan": {"amount": 700000}});
        assert_eq!(resolve_attachments(&big, &programs).len(), 1);
        assert!(resolve_attachments(&small, &programs).is_empty());
        assert_eq!(resolve_attachments(&big, &programs)[0].source, "auto");
    }

    #[test]
    fn suppression_then_relax_ordering() {
        let programs = vec![program("homeReady", "manual", None)];
        let loan = json!({"scenario": {"programs": ["homeReady"]}, "loan": {"ltv": 96.0}, "borrower": {"amiRatio": 75}});
        let attached = resolve_attachments(&loan, &programs);
        let reasons = vec![
            json!({"id": "ltv.max", "message": "ltv exceeds 95%", "source": "base"}),
            json!({"id": "fico.min", "message": "fico", "source": "base"}),
        ];
        let out = apply_eligibility_deltas(reasons, &attached, &loan);
        // ltv.max suppressed (96 <= 97 so relax does not re-fire); fico stays.
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], "fico.min");
    }

    #[test]
    fn relax_refires_with_program_provenance() {
        let programs = vec![program("homeReady", "manual", None)];
        let loan = json!({"scenario": {"programs": ["homeReady"]}, "loan": {"ltv": 98.0}, "borrower": {"amiRatio": 75}});
        let attached = resolve_attachments(&loan, &programs);
        let reasons =
            vec![json!({"id": "ltv.max", "message": "ltv exceeds 95%", "source": "base"})];
        let out = apply_eligibility_deltas(reasons, &attached, &loan);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], "ltv.max");
        assert_eq!(out[0]["source"], "program:homeReady");
        assert_eq!(out[0]["message"], "relaxed");
    }

    #[test]
    fn additional_rules_fire() {
        let programs = vec![program("homeReady", "manual", None)];
        let loan = json!({"scenario": {"programs": ["homeReady"]}, "loan": {"ltv": 90.0}, "borrower": {"amiRatio": 85}});
        let attached = resolve_attachments(&loan, &programs);
        let out = apply_eligibility_deltas(vec![], &attached, &loan);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], "ami.max");
        assert_eq!(out[0]["source"], "program:homeReady");
    }

    #[test]
    fn legacy_overlay_rules_see_attached_program_set() {
        let spec = json!({
            "code": "interaction",
            "name": "interaction",
            "attachment": {"mode": "manual"},
            "eligibility": {
                "additionalRules": [{
                    "when": "contains(variant.programSet ?? [], 'choiceHome') == false",
                    "reasonId": "interaction.required",
                    "message": "interaction required"
                }]
            }
        });
        let choice_spec = json!({
            "code": "choiceHome",
            "name": "choiceHome",
            "attachment": {"mode": "manual"}
        });
        let programs = vec![
            ProgramMeta {
                key: "interaction".into(),
                spec: ProgramSpec::parse(&spec, "interaction").unwrap(),
            },
            ProgramMeta {
                key: "choiceHome".into(),
                spec: ProgramSpec::parse(&choice_spec, "choiceHome").unwrap(),
            },
        ];
        let loan = json!({"scenario": {"programs": ["interaction", "choiceHome"]}});
        let attached = resolve_attachments(&loan, &programs);
        let out = apply_eligibility_deltas(vec![], &attached, &loan);
        assert_eq!(out, Vec::<Value>::new());
        let attached = attached
            .into_iter()
            .filter(|program| program.key == "interaction")
            .collect::<Vec<_>>();
        let out = apply_eligibility_deltas(vec![], &attached, &loan);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0]["id"], "interaction.required");
    }

    #[test]
    fn suppressed_groups_first_program_wins() {
        let programs = vec![
            program("aFirst", "manual", None),
            program("bSecond", "manual", None),
        ];
        let loan = json!({"scenario": {"programs": ["aFirst", "bSecond"]}});
        let attached = resolve_attachments(&loan, &programs);
        let groups = suppressed_groups(&attached);
        assert_eq!(
            groups,
            vec![("ficoLtv".to_string(), "program:aFirst".to_string())]
        );
    }

    #[test]
    fn inject_limits_adds_context() {
        let loan = json!({"loan": {"amount": 800000}});
        let ctx = inject_limits(&loan, Some(766550.0));
        assert_eq!(ctx["limits"]["conforming"], json!(766550.0));
        assert!(eval_when("loan.amount > limits.conforming", &ctx));
    }
}
