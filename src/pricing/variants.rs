//! Product/program variant expansion for product-search v2 (MPE-414).
//!
//! Expansion is deliberately bounded and deterministic. Optional
//! variant-producing programs enumerate compatible subsets; mandatory features
//! layer onto every subset when their attachment condition is true; legacy
//! always-applied overlays keep their manual/auto behavior. No rule outcome is
//! decided here — this module only constructs the execution variants whose
//! eligibility is then evaluated by the normal decision spine.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::pricing::overlays::{applies_to_product, attachment_source, eval_when, AttachedProgram};
use crate::rules::program::{VariantAttachment, VariantBehavior};
use crate::rules::snapshot::ProgramMeta;

/// Optional program combinations are useful for comparison, but unbounded
/// power-set expansion would make wide-open search unexplainable and costly.
/// The first compatibility layer is pairwise: singles plus compatible pairs.
pub const MAX_OPTIONAL_PROGRAMS_PER_VARIANT: usize = 2;
/// Includes the baseline row. Single-program variants sort before pairs, so
/// truncation never hides an optional program in favor of a combination.
pub const MAX_VARIANTS_PER_PRODUCT_PATH: usize = 8;

#[derive(Debug, Clone)]
pub struct VariantPlan {
    pub optional_programs: Vec<AttachedProgram>,
    pub mandatory_programs: Vec<AttachedProgram>,
    pub always_applied_programs: Vec<AttachedProgram>,
}

impl VariantPlan {
    pub fn program_set(&self) -> Vec<String> {
        let mut keys: Vec<String> = self
            .optional_programs
            .iter()
            .chain(&self.mandatory_programs)
            .chain(&self.always_applied_programs)
            .map(|p| p.key.clone())
            .collect();
        keys.sort();
        keys.dedup();
        keys
    }

    pub fn key_suffix(&self) -> String {
        let set = self.program_set();
        if set.is_empty() {
            String::new()
        } else {
            format!("@{}", set.join("+"))
        }
    }

    pub fn attached_programs(&self) -> Vec<AttachedProgram> {
        let mut attached: Vec<AttachedProgram> = self
            .optional_programs
            .iter()
            .chain(&self.mandatory_programs)
            .chain(&self.always_applied_programs)
            .cloned()
            .collect();
        attached.sort_by(|a, b| a.key.cmp(&b.key));
        attached
    }
}

#[derive(Debug, Clone)]
pub struct VariantExpansion {
    pub plans: Vec<VariantPlan>,
    pub truncated: bool,
    pub optional_program_count: usize,
    pub max_optional_programs_per_variant: usize,
    pub max_variants_per_product_path: usize,
}

/// Expands the variant-producing programs applicable to one product/path
/// execution context. `loan_ctx` must already have product dimensions and the
/// execution path injected because autoWhen and appliesTo may depend on them.
pub fn expand_product_variants(
    loan_ctx: &Value,
    programs: &[ProgramMeta],
    product_amortization: &str,
    product_agency: &str,
    product_investor: Option<&str>,
) -> VariantExpansion {
    let mut optional: Vec<ProgramMeta> = Vec::new();
    let mut mandatory_programs: Vec<AttachedProgram> = Vec::new();
    let mut always_applied_programs: Vec<AttachedProgram> = Vec::new();

    for meta in programs {
        // Investor execution overlays are exact-execution deltas, not shopping
        // programs. They resolve after variant construction and never multiply
        // or name a variant program set.
        if crate::pricing::overlays::is_investor_overlay(&meta.spec) {
            continue;
        }
        if !applies_to_product(
            &meta.spec,
            loan_ctx,
            product_amortization,
            product_agency,
            product_investor,
        ) {
            continue;
        }
        match (meta.spec.variant.attachment, meta.spec.variant.behavior) {
            (VariantAttachment::Optional, VariantBehavior::ProducesVariants) => {
                optional.push(meta.clone());
            }
            (VariantAttachment::Mandatory, VariantBehavior::AlwaysApplied) => {
                // Validation requires mandatory programs to be auto-attached.
                // Their trigger proves that the feature is unavoidable; when it
                // is true, the mandatory layer applies to every expanded variant.
                if meta
                    .spec
                    .attachment
                    .auto_when
                    .as_deref()
                    .is_some_and(|expr| eval_when(expr, loan_ctx))
                {
                    mandatory_programs.push(AttachedProgram {
                        key: meta.key.clone(),
                        spec: meta.spec.clone(),
                        source: "mandatory",
                    });
                }
            }
            // Backward-compatible overlay behavior: manual/auto attachments
            // mutate the outcome in place and do not create shopping variants.
            _ => {
                if let Some(source) = attachment_source(&meta.key, &meta.spec, loan_ctx) {
                    always_applied_programs.push(AttachedProgram {
                        key: meta.key.clone(),
                        spec: meta.spec.clone(),
                        source,
                    });
                }
            }
        }
    }

    optional.sort_by(|a, b| a.key.cmp(&b.key));
    mandatory_programs.sort_by(|a, b| a.key.cmp(&b.key));
    always_applied_programs.sort_by(|a, b| a.key.cmp(&b.key));

    let mut plans = Vec::new();
    let mut seen_sets = BTreeSet::new();
    let max_size = MAX_OPTIONAL_PROGRAMS_PER_VARIANT.min(optional.len());

    'sizes: for size in 0..=max_size {
        for indexes in combinations(optional.len(), size) {
            let subset: Vec<ProgramMeta> = indexes.iter().map(|i| optional[*i].clone()).collect();
            if !compatible(&subset) {
                continue;
            }
            let optional_programs: Vec<AttachedProgram> = subset
                .into_iter()
                .map(|meta| AttachedProgram {
                    key: meta.key.clone(),
                    spec: meta.spec.clone(),
                    source: "variant",
                })
                .collect();
            let plan = VariantPlan {
                optional_programs,
                mandatory_programs: mandatory_programs.clone(),
                always_applied_programs: always_applied_programs.clone(),
            };
            // Full-program-set deduplication is defensive but important: an
            // operator may layer the same conceptual overlay through legacy
            // and variant-producing artifacts while migrating catalog content.
            if !seen_sets.insert(plan.program_set()) {
                continue;
            }
            plans.push(plan);
            if plans.len() >= MAX_VARIANTS_PER_PRODUCT_PATH {
                break 'sizes;
            }
        }
    }
    let truncated = count_compatible_variants(&optional, max_size) > MAX_VARIANTS_PER_PRODUCT_PATH;

    VariantExpansion {
        plans,
        truncated,
        optional_program_count: optional.len(),
        max_optional_programs_per_variant: MAX_OPTIONAL_PROGRAMS_PER_VARIANT,
        max_variants_per_product_path: MAX_VARIANTS_PER_PRODUCT_PATH,
    }
}

fn compatible(subset: &[ProgramMeta]) -> bool {
    for (i, left) in subset.iter().enumerate() {
        for right in subset.iter().skip(i + 1) {
            if left
                .spec
                .compatibility
                .conflicts_with
                .iter()
                .any(|key| key == &right.key)
                || right
                    .spec
                    .compatibility
                    .conflicts_with
                    .iter()
                    .any(|key| key == &left.key)
            {
                return false;
            }
        }
    }
    true
}

/// Counts compatible optional subsets within the configured size bound. The
/// combination count is bounded by `max_size`, so this never falls back to
/// unbounded power-set enumeration.
fn count_compatible_variants(optional: &[ProgramMeta], max_size: usize) -> usize {
    let mut count = 0;
    for size in 0..=max_size {
        for indexes in combinations(optional.len(), size) {
            let subset: Vec<ProgramMeta> = indexes.iter().map(|i| optional[*i].clone()).collect();
            if compatible(&subset) {
                count += 1;
            }
        }
    }
    count
}

/// Lexicographic index combinations without materializing the power set.
fn combinations(n: usize, size: usize) -> Vec<Vec<usize>> {
    fn walk(
        n: usize,
        size: usize,
        start: usize,
        current: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if current.len() == size {
            out.push(current.clone());
            return;
        }
        let remaining = size - current.len();
        for index in start..=n.saturating_sub(remaining) {
            current.push(index);
            walk(n, size, index + 1, current, out);
            current.pop();
        }
    }
    if size > n {
        return Vec::new();
    }
    let mut out = Vec::new();
    walk(n, size, 0, &mut Vec::new(), &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    use crate::rules::program::ProgramSpec;

    fn program(key: &str, behavior: VariantBehavior, conflicts: &[&str]) -> ProgramMeta {
        let spec = json!({
            "code": key,
            "name": key,
            "attachment": {"mode": "manual"},
            "variant": {
                "attachment": "optional",
                "behavior": match behavior {
                    VariantBehavior::AlwaysApplied => "alwaysApplied",
                    VariantBehavior::ProducesVariants => "producesVariants",
                }
            },
            "compatibility": {"conflictsWith": conflicts}
        });
        ProgramMeta {
            key: key.into(),
            spec: ProgramSpec::parse(&spec, key).unwrap(),
        }
    }

    #[test]
    fn combinations_are_lexicographic_and_bounded() {
        assert_eq!(combinations(3, 0), vec![Vec::<usize>::new()]);
        assert_eq!(combinations(3, 1), vec![vec![0], vec![1], vec![2]]);
        assert_eq!(combinations(3, 2), vec![vec![0, 1], vec![0, 2], vec![1, 2]]);
    }

    #[test]
    fn optional_programs_expand_baseline_before_singles_before_pairs() {
        let programs = vec![
            program("alpha", VariantBehavior::ProducesVariants, &[]),
            program("beta", VariantBehavior::ProducesVariants, &[]),
        ];
        let expansion =
            expand_product_variants(&json!({"loan": {}}), &programs, "fixed", "fnma", None);
        let sets: Vec<Vec<String>> = expansion
            .plans
            .iter()
            .map(VariantPlan::program_set)
            .collect();
        let expected: Vec<Vec<String>> = vec![
            vec![],
            vec!["alpha".into()],
            vec!["beta".into()],
            vec!["alpha".into(), "beta".into()],
        ];
        assert_eq!(sets, expected);
    }

    #[test]
    fn symmetric_conflicts_remove_impossible_pairs_but_not_singles() {
        let programs = vec![
            program("alpha", VariantBehavior::ProducesVariants, &["beta"]),
            program("beta", VariantBehavior::ProducesVariants, &[]),
        ];
        let expansion =
            expand_product_variants(&json!({"loan": {}}), &programs, "fixed", "fnma", None);
        let sets: Vec<Vec<String>> = expansion
            .plans
            .iter()
            .map(VariantPlan::program_set)
            .collect();
        assert_eq!(sets.len(), 3);
        assert!(!sets
            .iter()
            .any(|set| set == &vec!["alpha".to_string(), "beta".to_string()]));
    }

    #[test]
    fn expansion_cap_keeps_baseline_and_all_singles_before_pairs() {
        let programs = vec![
            program("alpha", VariantBehavior::ProducesVariants, &[]),
            program("beta", VariantBehavior::ProducesVariants, &[]),
            program("gamma", VariantBehavior::ProducesVariants, &[]),
            program("delta", VariantBehavior::ProducesVariants, &[]),
            program("epsilon", VariantBehavior::ProducesVariants, &[]),
            program("zeta", VariantBehavior::ProducesVariants, &[]),
            program("eta", VariantBehavior::ProducesVariants, &[]),
        ];
        let expansion =
            expand_product_variants(&json!({"loan": {}}), &programs, "fixed", "fnma", None);
        assert_eq!(expansion.plans.len(), MAX_VARIANTS_PER_PRODUCT_PATH);
        assert!(expansion.truncated);
        assert_eq!(expansion.plans[0].program_set(), Vec::<String>::new());
        for key in ["alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta"] {
            assert!(expansion
                .plans
                .iter()
                .any(|plan| plan.program_set() == vec![key.to_string()]));
        }
    }

    #[test]
    fn mandatory_auto_feature_layers_onto_every_variant() {
        let mut meta = program("optionalA", VariantBehavior::ProducesVariants, &[]);
        meta.key = "optionalA".into();
        let mandatory_spec = json!({
            "code": "mandatoryHighBalance",
            "name": "Mandatory High Balance",
            "attachment": {"mode": "auto", "autoWhen": "loan.amount > 100"},
            "variant": {"attachment": "mandatory", "behavior": "alwaysApplied"}
        });
        let mandatory = ProgramMeta {
            key: "mandatoryHighBalance".into(),
            spec: ProgramSpec::parse(&mandatory_spec, "mandatoryHighBalance").unwrap(),
        };
        let expansion = expand_product_variants(
            &json!({"loan": {"amount": 200}}),
            &[meta, mandatory],
            "fixed",
            "fnma",
            None,
        );
        assert!(expansion.plans.iter().all(|plan| plan
            .program_set()
            .contains(&"mandatoryHighBalance".to_string())));
    }
}
