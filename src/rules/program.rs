use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Program/feature overlay spec — the stored authoring format (MPE-345).
/// Programs are structured configuration, not arbitrary logic: composition
/// (attachment, suppression, relaxation) happens in the Rust eval pipeline,
/// so the semantics are platform-level and uniform rather than baked into
/// per-product graphs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProgramSpec {
    /// Program code — must match the artifact key exactly so the waterfall
    /// provenance (`program:<code>`) and `scenario.programs` requests line up.
    pub code: String,
    pub name: String,
    /// program | feature — same mechanics, descriptive only.
    #[serde(default = "default_kind")]
    pub kind: String,
    /// Which loans/products the overlay may attach to. Absent = unrestricted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies_to: Option<AppliesTo>,
    pub attachment: Attachment,
    /// Variant composition semantics used by product-search v2. Defaults
    /// preserve the pre-variant single-lane overlay behavior for existing
    /// tenant/investor artifacts.
    #[serde(default)]
    pub variant: VariantSpec,
    /// Explicit program-combination compatibility metadata. Conflicts are
    /// symmetric at evaluation time even when declared on only one side.
    #[serde(default, skip_serializing_if = "Compatibility::is_empty")]
    pub compatibility: Compatibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub eligibility: Option<EligibilityDelta>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pricing: Option<PricingDelta>,
    /// Descriptive, non-evaluated program metadata (process-only effects
    /// such as appraisal/documentation requirements). Never interpreted by
    /// the pipeline; carried so catalog authors can keep fidelity notes with
    /// the artifact (MPE-364).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
}

fn default_kind() -> String {
    "program".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppliesTo {
    /// Loan types the overlay applies to (matched against loan.type).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loan_types: Option<Vec<String>>,
    /// Amortization kinds the overlay applies to (fixed | arm) — matched
    /// against the product's amortization, since the product IS the curve.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub amortization: Option<Vec<String>>,
    /// Agencies the overlay applies to — matched against the product's
    /// agency metadata (MPE-364).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agencies: Option<Vec<String>>,
    /// Investor/execution-owner codes the overlay applies to — matched
    /// against the product's investor metadata (MPE-424). This is an open
    /// catalog vocabulary, unlike the finite agency dimension.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub investors: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Attachment {
    /// manual = only via scenario.programs; auto = only via autoWhen;
    /// both = either path attaches.
    pub mode: String,
    /// Standard ZEN expression over the loan context (plus injected
    /// `limits.conforming`) — evaluated per request when mode is auto|both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_when: Option<String>,
}

/// Whether a program is an optional shopping choice or an unavoidable
/// feature when its attachment condition is true.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VariantAttachment {
    #[default]
    Optional,
    Mandatory,
}

/// Whether an optional program mutates the one product outcome in place
/// (legacy behavior) or produces explicit baseline-plus-program variants in
/// product-search v2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VariantBehavior {
    #[default]
    AlwaysApplied,
    ProducesVariants,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VariantSpec {
    #[serde(default)]
    pub attachment: VariantAttachment,
    #[serde(default)]
    pub behavior: VariantBehavior,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Compatibility {
    /// Program keys that may not appear in the same expanded variant.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conflicts_with: Vec<String>,
}

impl Compatibility {
    pub fn is_empty(&self) -> bool {
        self.conflicts_with.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EligibilityDelta {
    /// Base/product reason ids this program waives while attached.
    #[serde(default)]
    pub suppress_reasons: Vec<String>,
    /// Constraint relaxations: after suppression removes the base reason,
    /// `when` re-checks at the relaxed threshold — a true result emits the
    /// relaxed reason with source `program:<code>`, so provenance records a
    /// relaxation rather than a silent skip.
    #[serde(default)]
    pub relax: Vec<RelaxRule>,
    /// Overlay-specific fail conditions — true `when` emits the reason.
    #[serde(default)]
    pub additional_rules: Vec<AdditionalRule>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RelaxRule {
    /// Reason id this relaxation replaces (typically also in suppressReasons).
    pub reason_id: String,
    /// Standard ZEN expression — the relaxed fail condition.
    pub when: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdditionalRule {
    /// Standard ZEN expression — the overlay-specific fail condition.
    pub when: String,
    pub reason_id: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PricingDelta {
    /// Exclusion groups waived while the program is attached — matrices in
    /// these groups contribute 0 and are marked suppressed in the waterfall.
    #[serde(default)]
    pub suppress_groups: Vec<String>,
    /// Matrix keys active only while this program is attached (e.g. the
    /// HomeReady LLPA cap). They never apply unattached.
    #[serde(default)]
    pub matrices: Vec<String>,
}

const MODES: [&str; 3] = ["manual", "auto", "both"];
const KINDS: [&str; 2] = ["program", "feature"];

impl ProgramSpec {
    /// Parses and validates a spec against its artifact key: camelCase shape
    /// enforced by serde, code must match the key, mode/kind are known
    /// values, autoWhen is present exactly when the mode needs it, every ZEN
    /// expression compiles, and reason/group ids are non-empty.
    pub fn parse(spec: &Value, key: &str) -> Result<Self, String> {
        let parsed: Self = serde_json::from_value(spec.clone())
            .map_err(|e| format!("invalid program spec: {e}"))?;
        parsed.validate(key)?;
        Ok(parsed)
    }

    fn validate(&self, key: &str) -> Result<(), String> {
        if self.code != key {
            return Err(format!(
                "spec code {:?} must match the artifact key {key:?}",
                self.code
            ));
        }
        if self.name.trim().is_empty() {
            return Err("name must be non-empty".into());
        }
        if !KINDS.contains(&self.kind.as_str()) {
            return Err(format!(
                "kind must be one of {KINDS:?}, got {:?}",
                self.kind
            ));
        }
        if !MODES.contains(&self.attachment.mode.as_str()) {
            return Err(format!(
                "attachment.mode must be one of {MODES:?}, got {:?}",
                self.attachment.mode
            ));
        }
        match &self.attachment.auto_when {
            Some(expr) => {
                if self.attachment.mode == "manual" {
                    return Err("attachment.autoWhen is meaningless when mode is manual".into());
                }
                zen_expression::compile_expression(expr)
                    .map_err(|e| format!("attachment.autoWhen invalid: {e}"))?;
            }
            None => {
                if self.attachment.mode != "manual" {
                    return Err(format!(
                        "attachment.autoWhen is required when mode is {:?}",
                        self.attachment.mode
                    ));
                }
            }
        }
        if self.variant.attachment == VariantAttachment::Mandatory {
            if self.attachment.mode != "auto" {
                return Err(
                    "mandatory variant programs must use attachment.mode 'auto'; manual requests cannot prove an unavoidable feature"
                        .into(),
                );
            }
            if self.variant.behavior == VariantBehavior::ProducesVariants {
                return Err(
                    "mandatory programs apply to every affected variant and cannot be variant-producing"
                        .into(),
                );
            }
        }
        for conflict in &self.compatibility.conflicts_with {
            if conflict.trim().is_empty() {
                return Err("compatibility.conflictsWith entries must be non-empty keys".into());
            }
            if conflict == &self.code {
                return Err(
                    "compatibility.conflictsWith may not contain the program itself".into(),
                );
            }
        }
        let mut unique = self.compatibility.conflicts_with.clone();
        unique.sort();
        unique.dedup();
        if unique.len() != self.compatibility.conflicts_with.len() {
            return Err("compatibility.conflictsWith entries must be unique".into());
        }
        if let Some(applies) = &self.applies_to {
            for list in [
                applies.loan_types.as_ref(),
                applies.amortization.as_ref(),
                applies.agencies.as_ref(),
                applies.investors.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                if list.is_empty() {
                    return Err("appliesTo lists must be non-empty when present".into());
                }
            }
            if let Some(amort) = &applies.amortization {
                for a in amort {
                    if a != "fixed" && a != "arm" {
                        return Err(format!(
                            "appliesTo.amortization entries must be fixed|arm, got {a:?}"
                        ));
                    }
                }
            }
            const AGENCIES: [&str; 6] = [
                "fnma",
                "fhlmc",
                "gnma-fha",
                "gnma-va",
                "gnma-usda",
                "non-agency",
            ];
            if let Some(agencies) = &applies.agencies {
                for agency in agencies {
                    if !AGENCIES.contains(&agency.as_str()) {
                        return Err(format!(
                            "appliesTo.agencies entries must be one of {AGENCIES:?}, got {agency:?}"
                        ));
                    }
                }
            }
        }
        if let Some(elig) = &self.eligibility {
            for id in &elig.suppress_reasons {
                validate_reason_id(id)?;
            }
            for rule in &elig.relax {
                validate_reason_id(&rule.reason_id)?;
                if rule.message.trim().is_empty() {
                    return Err(format!(
                        "relax {:?}: message must be non-empty",
                        rule.reason_id
                    ));
                }
                zen_expression::compile_expression(&rule.when).map_err(|e| {
                    format!("relax {:?} when-expression invalid: {e}", rule.reason_id)
                })?;
                if !elig.suppress_reasons.contains(&rule.reason_id) {
                    return Err(format!(
                        "relax {:?} re-checks a reason the program never suppresses — \
                         add it to eligibility.suppressReasons",
                        rule.reason_id
                    ));
                }
            }
            for rule in &elig.additional_rules {
                validate_reason_id(&rule.reason_id)?;
                if rule.message.trim().is_empty() {
                    return Err(format!(
                        "additionalRules {:?}: message must be non-empty",
                        rule.reason_id
                    ));
                }
                zen_expression::compile_expression(&rule.when).map_err(|e| {
                    format!(
                        "additionalRules {:?} when-expression invalid: {e}",
                        rule.reason_id
                    )
                })?;
            }
        }
        if let Some(pricing) = &self.pricing {
            for group in &pricing.suppress_groups {
                let valid = !group.is_empty()
                    && group.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                    && group.chars().all(|c| c.is_ascii_alphanumeric());
                if !valid {
                    return Err(format!(
                        "pricing.suppressGroups entries must be camelCase alphanumeric, got {group:?}"
                    ));
                }
            }
            for key in &pricing.matrices {
                if key.trim().is_empty() {
                    return Err("pricing.matrices entries must be non-empty keys".into());
                }
            }
        }
        Ok(())
    }
}

fn validate_reason_id(id: &str) -> Result<(), String> {
    // Reason ids are dot-namespaced lowercase identifiers (ltv.max, ami.max)
    // — the same shape phase 1 seeded into the decision tables.
    let valid = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.');
    if !valid {
        return Err(format!(
            "reason ids must be lowercase dot-namespaced (e.g. \"ltv.max\"), got {id:?}"
        ));
    }
    Ok(())
}

/// True when this program may attach to a loan/product pair — loan types
/// match the loan, amortization matches the product (the product is the
/// curve, so amortization is its attribute).
pub fn applies_to(
    spec: &ProgramSpec,
    loan_type: Option<&str>,
    product_amortization: &str,
    product_agency: &str,
    product_investor: Option<&str>,
) -> bool {
    let Some(applies) = &spec.applies_to else {
        return true;
    };
    if let Some(types) = &applies.loan_types {
        match loan_type {
            Some(t) if types.iter().any(|x| x == t) => {}
            _ => return false,
        }
    }
    if let Some(amort) = &applies.amortization {
        if !amort.iter().any(|a| a == product_amortization) {
            return false;
        }
    }
    if let Some(agencies) = &applies.agencies {
        if !agencies.iter().any(|a| a == product_agency) {
            return false;
        }
    }
    if let Some(investors) = &applies.investors {
        match product_investor {
            Some(investor) if investors.iter().any(|i| i == investor) => {}
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn valid_spec() -> Value {
        json!({
            "code": "homeReady",
            "name": "Fannie Mae HomeReady",
            "kind": "program",
            "appliesTo": {"loanTypes": ["conventional"], "amortization": ["fixed"]},
            "attachment": {
                "mode": "both",
                "autoWhen": "borrower.amiRatio <= 80 and loan.purpose == 'purchase'"
            },
            "eligibility": {
                "suppressReasons": ["ltv.max"],
                "relax": [
                    {"reasonId": "ltv.max", "when": "loan.ltv > 97", "message": "ltv exceeds 97% (HomeReady)"}
                ],
                "additionalRules": [
                    {"when": "borrower.amiRatio > 80", "reasonId": "ami.max", "message": "HomeReady requires AMI ≤ 80%"}
                ]
            },
            "pricing": {
                "suppressGroups": ["ficoLtv"],
                "matrices": ["llpa.homeReady.cap"]
            }
        })
    }

    #[test]
    fn valid_spec_parses() {
        let spec = ProgramSpec::parse(&valid_spec(), "homeReady").expect("valid");
        assert_eq!(spec.code, "homeReady");
        assert_eq!(spec.attachment.mode, "both");
        assert_eq!(spec.pricing.unwrap().suppress_groups, vec!["ficoLtv"]);
    }

    #[test]
    fn code_must_match_key() {
        let err = ProgramSpec::parse(&valid_spec(), "other").unwrap_err();
        assert!(err.contains("must match the artifact key"), "{err}");
    }

    #[test]
    fn auto_mode_requires_auto_when() {
        let mut spec = valid_spec();
        spec["attachment"] = json!({"mode": "auto"});
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("autoWhen is required"), "{err}");
    }

    #[test]
    fn manual_mode_rejects_auto_when() {
        let mut spec = valid_spec();
        spec["attachment"] = json!({"mode": "manual", "autoWhen": "true"});
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("meaningless"), "{err}");
    }

    #[test]
    fn invalid_expression_rejected() {
        let mut spec = valid_spec();
        spec["attachment"]["autoWhen"] = json!("borrower.amiRatio <=");
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("autoWhen invalid"), "{err}");
    }

    #[test]
    fn relax_must_be_suppressed() {
        let mut spec = valid_spec();
        spec["eligibility"]["suppressReasons"] = json!([]);
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("never suppresses"), "{err}");
    }

    #[test]
    fn unknown_fields_rejected() {
        let mut spec = valid_spec();
        spec["surprise"] = json!(true);
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("invalid program spec"), "{err}");
    }

    #[test]
    fn applies_to_matches_loan_type_and_amortization() {
        let spec = ProgramSpec::parse(&valid_spec(), "homeReady").unwrap();
        assert!(applies_to(
            &spec,
            Some("conventional"),
            "fixed",
            "fnma",
            None
        ));
        assert!(!applies_to(&spec, Some("fha"), "fixed", "fnma", None));
        assert!(!applies_to(
            &spec,
            Some("conventional"),
            "arm",
            "fnma",
            None
        ));
        assert!(!applies_to(&spec, None, "fixed", "fnma", None));
    }

    #[test]
    fn applies_to_requires_a_matching_product_investor_when_scoped() {
        let mut spec = valid_spec();
        spec["appliesTo"] = json!({"investors": ["harborview-financial"]});
        let spec = ProgramSpec::parse(&spec, "homeReady").unwrap();
        assert!(applies_to(
            &spec,
            Some("jumbo"),
            "fixed",
            "non-agency",
            Some("harborview-financial")
        ));
        assert!(!applies_to(
            &spec,
            Some("jumbo"),
            "fixed",
            "non-agency",
            Some("other-investor")
        ));
        assert!(!applies_to(
            &spec,
            Some("jumbo"),
            "fixed",
            "non-agency",
            None
        ));
    }

    #[test]
    fn mandatory_variant_requires_auto_attachment() {
        let mut spec = valid_spec();
        spec["variant"] = json!({"attachment": "mandatory", "behavior": "alwaysApplied"});
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("mandatory variant programs"), "{err}");

        spec["attachment"] = json!({"mode": "auto", "autoWhen": "loan.amount > limits.conforming"});
        ProgramSpec::parse(&spec, "homeReady").expect("auto mandatory spec");
    }

    #[test]
    fn conflicting_program_keys_are_validated() {
        let mut spec = valid_spec();
        spec["compatibility"] = json!({"conflictsWith": ["homeReady"]});
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("may not contain the program itself"), "{err}");

        spec["compatibility"] = json!({"conflictsWith": ["other", "other"]});
        let err = ProgramSpec::parse(&spec, "homeReady").unwrap_err();
        assert!(err.contains("must be unique"), "{err}");
    }
}
