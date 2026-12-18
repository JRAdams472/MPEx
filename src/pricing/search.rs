//! Multi-agency product-search evaluation (MPE-413).
//!
//! The search path deliberately separates common transaction facts, caller
//! constraints, catalog product dimensions, and underwriting assumptions.
//! Every candidate is evaluated against a product-derived context on the same
//! pure, snapshot-scoped decision spine as legacy eligibility.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sqlx::{FromRow, PgPool};
use zen_engine::{DecisionEngine, EvaluationSerializedOptions};

use crate::error::AppError;
use crate::pricing::eligibility::{
    decision_share_key, evaluate_product_decisions, json_reason, normalize_reason, EvalRevision,
    ProductDecisionEval, ProductRef,
};
use crate::rules::prevalidation::{
    evaluate_prevalidation_with_rescinded, PrevalidationFailure, PrevalidationSpec,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SearchMode {
    // Missing facts fail closed unless the caller explicitly opts into
    // shopping/conditional interpretation.
    #[default]
    Strict,
    Conditional,
}

/// Response-shape contract. `audit` preserves the complete row evidence shape;
/// `shopping` returns compact high-volume rows and omits list-level traces.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SearchResponseProfile {
    #[default]
    Audit,
    Shopping,
}

/// Optional shopping-result reduction. `bestExecution` chooses one winning
/// investor/execution row per comparable product-shape/program-set group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionReduction {
    #[default]
    None,
    BestExecution,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchConstraints {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub products: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub agencies: Vec<String>,
    /// Investor/execution-owner catalog filter. Open vocabulary: agency rows
    /// use their execution owner (for example fannie-mae/freddie-mac/gnma);
    /// non-agency products use their configured investor code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub investors: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loan_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amortizations: Vec<String>,
    /// Exact candidate terms in months. This is intentionally not the legacy
    /// term-bucket anchor stored in products.term_months.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub term_months: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_term_months: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_term_months: Option<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arm_initial_fixed_months: Vec<u32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub execution_paths: Vec<String>,
    /// Catalog lane selector. Omitted/`live` scans the realistic catalog;
    /// `test` is additive and includes regression-fixture products as well.
    /// Explicit `constraints.products` requests may name a test product in
    /// either mode because the caller has already selected it deliberately.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_lane: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchUnderwriting {
    /// Per-execution-path normalized results or assumptions. Keys are paths
    /// such as du/lpa/manual/streamline/gus; values merge into the candidate's
    /// `underwriting` object before its `path` is set.
    #[serde(default)]
    pub by_path: BTreeMap<String, Value>,
}

/// Explicit fact overrides for dimensions that cannot be represented as one
/// catalog-wide scalar. Product overrides apply before derivation. Program
/// overrides apply only to rows whose evaluated variant/attachment contains
/// the named program; they cannot influence whether that program attaches.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchFactOverrides {
    #[serde(default)]
    pub by_product: BTreeMap<String, Value>,
    #[serde(default)]
    pub by_program: BTreeMap<String, Value>,
}

/// Optional inline pricing orchestration for the exact rows returned by
/// eligibility. Presence of this object prices eligible rows (and conditional
/// rows unless disabled) without requiring the caller to reshape product,
/// program-variant, execution-path, derived-fact, or reference-data context.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SearchPricingOptions {
    /// Pin pricing to one offered rate; omitted evaluates every offered rate.
    pub rate: Option<f64>,
    /// Lock term in days; falls back to the request scenario, then the sheet.
    pub lock_term_days: Option<u32>,
    #[serde(default = "default_include_conditional_pricing")]
    pub include_conditional: bool,
}

fn default_include_conditional_pricing() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FactOverrideApplication {
    pub scope: String,
    pub key: String,
    pub source: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProductSearchRequest {
    /// Contract version. v1 is the single-lane compatibility shape; v2 is
    /// the explicit variant-expansion shape.
    pub version: u32,
    /// PII-free common transaction facts in the existing LoanScenario shape.
    /// Product dimensions in this object are lifted out and treated as
    /// selected-loan constraints rather than catalog-wide facts.
    pub common_facts: Value,
    #[serde(default)]
    pub constraints: SearchConstraints,
    #[serde(default)]
    pub underwriting: SearchUnderwriting,
    #[serde(default)]
    pub fact_overrides: SearchFactOverrides,
    #[serde(default)]
    pub pricing: Option<SearchPricingOptions>,
    #[serde(default)]
    pub mode: SearchMode,
    pub as_of: Option<String>,
    pub env: Option<String>,
    #[serde(default)]
    pub trace: bool,
    pub include_ineligible: Option<bool>,
    /// Additive response-shape selector. Omitted preserves the full audit shape.
    #[serde(default)]
    pub response_profile: SearchResponseProfile,
    /// Optional shopping reduction. Omitted/`none` returns every shopping row;
    /// `bestExecution` is valid only with the shopping profile and pinned-rate
    /// inline pricing so economic comparison is well-defined.
    #[serde(default)]
    pub execution_reduction: ExecutionReduction,
}

#[derive(Debug, Clone, FromRow)]
struct SearchProductRow {
    code: String,
    name: String,
    eligibility_base: Option<String>,
    amortization: String,
    loan_type: String,
    /// Term-bucket anchor preserved in `product.termMonths` for existing rules.
    term_months: i32,
    exact_term_months: Option<i32>,
    arm_initial_fixed_months: Option<i32>,
    agency: String,
    execution_paths: Vec<String>,
    product_family: String,
    investor: Option<String>,
    arm_index: Option<String>,
    arm_margin: Option<f64>,
    arm_cap_family: Option<String>,
    interest_only: String,
    catalog_lane: String,
    prevalidation: Option<Value>,
    rate_sheet_key: Option<String>,
    investor_kind: Option<String>,
    investor_content_class: Option<String>,
    investor_owner: Option<String>,
}

impl SearchProductRow {
    fn exact_term(&self) -> i32 {
        self.exact_term_months.unwrap_or(self.term_months)
    }

    fn paths(&self) -> Vec<String> {
        let mut paths = self.execution_paths.clone();
        paths.dedup();
        paths
    }

    fn from_meta(
        meta: &crate::rules::snapshot::ProductMeta,
        investor: Option<&(String, String, String)>,
    ) -> Self {
        let spec = &meta.spec;
        Self {
            code: meta.key.clone(),
            name: spec.name.clone(),
            eligibility_base: spec.eligibility_base.clone(),
            amortization: spec.amortization.clone(),
            loan_type: spec.loan_type.clone(),
            term_months: spec.term_months,
            exact_term_months: spec.exact_term_months,
            arm_initial_fixed_months: spec.arm_initial_fixed_months,
            agency: spec.agency.clone(),
            execution_paths: spec.execution_paths.clone(),
            product_family: spec.product_family.clone(),
            investor: spec.investor.clone(),
            arm_index: spec.arm_index.clone(),
            arm_margin: spec.arm_margin,
            arm_cap_family: spec.arm_cap_family.clone(),
            interest_only: spec.interest_only.clone(),
            catalog_lane: spec.catalog_lane.clone(),
            prevalidation: spec.prevalidation.clone(),
            rate_sheet_key: spec.rate_sheet_key.clone(),
            investor_kind: investor.map(|(kind, _, _)| kind.clone()),
            investor_content_class: investor.map(|(_, class, _)| class.clone()),
            investor_owner: investor.map(|(_, _, owner)| owner.clone()),
        }
    }
}

#[derive(Debug, Default)]
struct ImplicitConstraints {
    loan_type: Option<String>,
    amortization: Option<String>,
    term_months: Option<u32>,
    arm_initial_fixed_months: Option<u32>,
    execution_path: Option<String>,
}

impl ImplicitConstraints {
    fn as_json(&self) -> Value {
        let mut out = Map::new();
        if let Some(v) = &self.loan_type {
            out.insert("loanType".into(), json!(v));
        }
        if let Some(v) = &self.amortization {
            out.insert("amortization".into(), json!(v));
        }
        if let Some(v) = self.term_months {
            out.insert("termMonths".into(), json!(v));
        }
        if let Some(v) = self.arm_initial_fixed_months {
            out.insert("armInitialFixedMonths".into(), json!(v));
        }
        if let Some(v) = &self.execution_path {
            out.insert("executionPath".into(), json!(v));
        }
        Value::Object(out)
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    product: SearchProductRow,
    execution_path: Option<String>,
    key: String,
    variant: Option<VariantInfo>,
}

struct EvalMeta {
    candidate: Candidate,
    assumptions: Vec<SearchAssumption>,
    derived_facts: Vec<crate::pricing::derived::DerivedFact>,
    fact_overrides: Vec<FactOverrideApplication>,
    /// Catalog-rejected rows keep their exact context/attachments for audit
    /// evidence but never enter the expensive decision-evaluation spine.
    prevalidated: Option<(
        PrevalidationFailure,
        Vec<crate::pricing::overlays::AttachedProgram>,
        Value,
    )>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchOutcomeStatus {
    Eligible,
    Conditional,
    Ineligible,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductDimensions {
    pub agency: String,
    pub loan_type: String,
    pub amortization: String,
    /// Exact candidate term in months.
    pub term_months: i32,
    /// Legacy rule/pricing bucket anchor.
    pub term_bucket_months: i32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arm_initial_fixed_months: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_path: Option<String>,
    pub product_family: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub investor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arm_index: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arm_margin: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arm_cap_family: Option<String>,
    pub interest_only: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rate_sheet_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub investor_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub investor_content_class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub investor_owner: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchAssumption {
    pub path: String,
    pub value: Value,
    pub source: String,
}

/// Complete program-set identity for a v2 execution variant. `programSet` is
/// canonical sorted order and is exactly the set encoded after `@` in the
/// outcome key; the role-specific arrays explain how each program entered the
/// variant.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantInfo {
    pub program_set: Vec<String>,
    pub optional_programs: Vec<String>,
    pub mandatory_programs: Vec<String>,
    pub always_applied_programs: Vec<String>,
    pub optional_program_count: usize,
    pub expansion_truncated: bool,
}

/// Compact evidence pointer retained on shopping rows when bulky values are
/// omitted. Paths and provenance remain visible without serializing every
/// assumption/derived-fact value in the high-volume list response.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactEvidenceItem {
    pub path: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompactEvidence {
    pub assumptions: Vec<CompactEvidenceItem>,
    pub derived_facts: Vec<CompactEvidenceItem>,
    pub fact_overrides: Vec<FactOverrideApplication>,
    /// Composition provenance in deterministic layer order. Entries use
    /// `base`, `product`, `program:<code>`, and `investor:<code>`.
    pub overlay_sources: Vec<String>,
}

/// Stable exact-row selector for the audit drill-down endpoint. The client
/// supplies this key together with the original search request; no manual
/// reconstruction of product/path/variant identity is required.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DrilldownRef {
    pub key: String,
    pub product: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub execution_path: Option<String>,
    pub program_set: Vec<String>,
}

/// Product-path expansion bounds and truncation locations. Limits are platform
/// constants in v2 so the caller can explain the shape of the result set
/// without tuning implementation internals.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VariantExpansionReport {
    pub max_optional_programs_per_variant: usize,
    pub max_variants_per_product_path: usize,
    pub truncated_product_paths: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchOutcome {
    pub key: String,
    pub product: ProductRef,
    pub dimensions: ProductDimensions,
    pub status: SearchOutcomeStatus,
    pub reasons: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub required_inputs: Vec<Value>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub assumptions: Vec<SearchAssumption>,
    /// Product-scoped facts derived before evaluation. These are distinct from
    /// caller-supplied facts and underwriting assumptions.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub derived_facts: Vec<crate::pricing::derived::DerivedFact>,
    /// Explicit caller-supplied product/program fact overrides applied to this row.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub fact_overrides: Vec<FactOverrideApplication>,
    /// Compact evidence/provenance retained when shopping rows omit bulky
    /// assumption and derived-fact values. Omitted on audit rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<CompactEvidence>,
    /// Stable exact-row audit drill-down selector. Omitted on audit rows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drilldown: Option<DrilldownRef>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub programs: Vec<Value>,
    /// Investor execution overlays resolved for this exact product execution.
    /// They compose after shopper programs but are not shopping variants.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub investor_overlays: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<VariantInfo>,
    pub execution_context: Value,
    /// Inline eligibility-then-pricing outcome for this exact variant when
    /// the request carries `pricing`; omitted when pricing was not requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<Value>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchGroups {
    pub by_product: BTreeMap<String, Vec<String>>,
    pub by_agency: BTreeMap<String, Vec<String>>,
    pub by_investor: BTreeMap<String, Vec<String>>,
    pub by_loan_type: BTreeMap<String, Vec<String>>,
    pub by_product_family: BTreeMap<String, Vec<String>>,
    pub by_amortization: BTreeMap<String, Vec<String>>,
    pub by_term: BTreeMap<String, Vec<String>>,
    pub by_program: BTreeMap<String, Vec<String>>,
    pub by_execution_path: BTreeMap<String, Vec<String>>,
    pub by_strictness: BTreeMap<String, Vec<String>>,
    pub by_status: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSummary {
    pub products_scanned: usize,
    pub products_excluded: usize,
    pub candidates_evaluated: usize,
    /// Composed base+product eligibility evaluations actually executed after
    /// conservative pre-overlay sharing. This is the scaling counterpart to
    /// `candidates_evaluated`, which remains the expanded-row count.
    pub main_eval_invocations: usize,
    /// Additional expanded rows served by an already-evaluated shareable input.
    pub sharing_hits: usize,
    /// First evaluations of distinct shareable inputs.
    pub sharing_misses: usize,
    /// Rows evaluated without reuse because tracing was requested or static
    /// dependency analysis could not prove outcome sharing safe.
    pub unshared_rows: usize,
    /// Expanded rows conclusively rejected by owned catalog prevalidation
    /// before any main/product decision invocation.
    pub catalog_prevalidated_rows: usize,
    /// Expanded rows that reached the decision-evaluation spine. This is the
    /// row-count input to sharing; `main_eval_invocations` is the distinct-work count.
    pub engine_candidates: usize,
    /// Individual base/product artifact evaluations performed inside the
    /// composed main invocations. Catalog prevalidated rows contribute zero.
    pub decision_eval_invocations: usize,
    /// Product decision evaluations skipped after a base decision already
    /// proved the row ineligible in eligible-only strict mode.
    pub fast_fail_product_skips: usize,
    /// Blocking workers spawned for the decision-evaluation spine. Bounded by
    /// host parallelism, never by expanded row count.
    pub eval_workers: usize,
    /// Current-thread async runtimes created for the decision-evaluation
    /// spine — exactly one per worker. Before batching this scaled linearly
    /// with expanded row count.
    pub eval_runtimes: usize,
    pub eligible: usize,
    pub conditional: usize,
    pub ineligible: usize,
    /// Rows surviving status filtering before optional best-execution
    /// reduction. This makes reduction cost/visibility explicit even though
    /// eligibility outcome counts remain evaluation facts.
    pub rows_before_execution_reduction: usize,
    /// Rows omitted by deterministic best-execution reduction.
    pub execution_reduction_drops: usize,
    pub returned: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPricingSummary {
    pub candidates: usize,
    pub priced: usize,
    pub unpriced: usize,
    pub elapsed_ms: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductSearchReport {
    pub version: u32,
    pub revision: String,
    pub mode: SearchMode,
    pub response_profile: SearchResponseProfile,
    pub execution_reduction: ExecutionReduction,
    pub applied_constraints: Value,
    pub summary: SearchSummary,
    pub results: Vec<SearchOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub groups: Option<SearchGroups>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant_expansion: Option<VariantExpansionReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pricing_summary: Option<SearchPricingSummary>,
}

/// Validate and evaluate a version-1 product-search request.
#[tracing::instrument(
    name = "eval.product_search",
    skip(pool, snapshot, engine, req),
    fields(revision = ?revision, mode = ?req.mode, candidates = tracing::field::Empty)
)]
pub async fn evaluate_product_search(
    pool: &PgPool,
    snapshot: &crate::rules::snapshot::Snapshot,
    engine: DecisionEngine,
    req: &ProductSearchRequest,
    revision: EvalRevision,
) -> Result<ProductSearchReport, AppError> {
    if !(1..=2).contains(&req.version) {
        return Err(AppError::BadRequest(format!(
            "unsupported product-search version {}; expected 1 or 2",
            req.version
        )));
    }
    let response_profile = req.response_profile;
    let execution_reduction = req.execution_reduction;
    if response_profile == SearchResponseProfile::Shopping && req.trace {
        return Err(AppError::BadRequest(
            "trace is audit evidence; use responseProfile 'audit' or exact-row drill-down instead of shopping".into(),
        ));
    }
    if execution_reduction == ExecutionReduction::BestExecution {
        if response_profile != SearchResponseProfile::Shopping {
            return Err(AppError::BadRequest(
                "executionReduction 'bestExecution' requires responseProfile 'shopping'".into(),
            ));
        }
        if req.pricing.and_then(|options| options.rate).is_none() {
            return Err(AppError::BadRequest(
                "executionReduction 'bestExecution' requires inline pricing with a pinned pricing.rate".into(),
            ));
        }
    }
    // Shopping defaults to useful shopping rows only; audit preserves the
    // legacy full ineligible bucket. An explicit includeIneligible value wins
    // in either profile.
    let include_ineligible = req
        .include_ineligible
        .unwrap_or(response_profile == SearchResponseProfile::Audit);
    // List-level traces are audit evidence. Shopping intentionally omits them
    // so trace collection cannot disable outcome sharing on the high-volume path;
    // exact-row audit drill-down is the trace-bearing contract.
    let collect_traces = req.trace && response_profile == SearchResponseProfile::Audit;
    validate_underwriting(&req.underwriting)?;
    validate_fact_overrides(&req.fact_overrides)?;
    if req.constraints.min_term_months.is_some()
        && req.constraints.max_term_months.is_some()
        && req.constraints.min_term_months > req.constraints.max_term_months
    {
        return Err(AppError::BadRequest(
            "constraints.minTermMonths must be <= constraints.maxTermMonths".into(),
        ));
    }
    if req
        .constraints
        .catalog_lane
        .as_deref()
        .is_some_and(|lane| !matches!(lane, "live" | "test"))
    {
        return Err(AppError::BadRequest(
            "constraints.catalogLane must be 'live' or 'test'".into(),
        ));
    }

    let (common_facts, implicit) = normalize_common_facts(&req.common_facts)?;
    // The product catalog resolves through the snapshot — the same versioned
    // publication as every other evaluation input (MPE-450). Only the active
    // disposition enters candidate expansion; investor metadata is unversioned
    // catalog data and joins per request exactly as it did before versioning.
    let investor_rows: Vec<(String, String, String, String)> =
        sqlx::query_as("SELECT code, kind, content_class, owner FROM investors")
            .fetch_all(pool)
            .await?;
    let investors: std::collections::HashMap<String, (String, String, String)> = investor_rows
        .into_iter()
        .map(|(code, kind, content_class, owner)| (code, (kind, content_class, owner)))
        .collect();
    let products: Vec<SearchProductRow> = snapshot
        .products
        .iter()
        .filter(|meta| meta.spec.active)
        .map(|meta| {
            SearchProductRow::from_meta(
                meta,
                investors.get(meta.spec.investor.as_deref().unwrap_or("")),
            )
        })
        .collect();
    let mut product_prevalidation = BTreeMap::new();
    for product in &products {
        let parsed = product
            .prevalidation
            .as_ref()
            .map(|value| {
                PrevalidationSpec::parse(value, &format!("product:{}", product.code))
                    .map_err(|err| AppError::Internal(anyhow::anyhow!(err)))
            })
            .transpose()?;
        product_prevalidation.insert(product.code.clone(), parsed);
    }

    // Resolve the data-driven conforming limit once on the common facts. This
    // is the same snapshot-scoped pure-eval boundary used by legacy eligibility.
    let conforming = resolve_conforming_limit(&engine, &common_facts).await;
    let base_ctx = crate::pricing::overlays::inject_limits(&common_facts, conforming);

    let mut candidates = Vec::new();
    let mut products_excluded = 0usize;
    for product in products.iter().cloned() {
        if !product_matches(&product, &req.constraints, &implicit) {
            products_excluded += 1;
            continue;
        }
        let mut paths = product.paths();
        if paths.is_empty() {
            paths.push(String::new());
        }
        paths.retain(|path| {
            (req.constraints.execution_paths.is_empty()
                || req.constraints.execution_paths.iter().any(|p| p == path))
                && implicit
                    .execution_path
                    .as_ref()
                    .is_none_or(|selected| selected == path)
        });
        if paths.is_empty() {
            products_excluded += 1;
            continue;
        }
        for path in paths {
            let execution_path = (!path.is_empty()).then_some(path);
            let key = match &execution_path {
                Some(path) => format!("{}:{path}", product.code),
                None => product.code.clone(),
            };
            candidates.push(Candidate {
                product: product.clone(),
                execution_path,
                key,
                variant: None,
            });
        }
    }

    let v2 = req.version == 2;
    let mut truncated_product_paths = BTreeSet::new();
    let mut expansion_limits = None;
    let mut eval_inputs = Vec::with_capacity(candidates.len());
    let mut eval_meta = Vec::with_capacity(candidates.len());
    for base_candidate in candidates {
        let (base_context, assumptions, fact_override_applications) = candidate_context(
            &base_ctx,
            &base_candidate.product,
            base_candidate.execution_path.as_deref(),
            &req.underwriting,
            &req.fact_overrides,
        );

        if !v2 {
            // Version 1 preserves the Phase 1 contract exactly: overlays attach
            // once per product/path and mutate that single outcome in place.
            let loan_attachments = crate::pricing::overlays::resolve_attachments(
                &base_context,
                snapshot.programs.as_slice(),
            );
            let mut attached = crate::pricing::overlays::for_product(
                &loan_attachments,
                &base_context,
                &base_candidate.product.amortization,
                &base_candidate.product.agency,
                base_candidate.product.investor.as_deref(),
            );
            let program_keys: Vec<String> =
                attached.iter().map(|program| program.key.clone()).collect();
            let (context, derived_facts, fact_overrides) = finalize_candidate_context(
                base_context,
                &base_candidate.product,
                &program_keys,
                &req.fact_overrides,
                fact_override_applications,
            );
            attached.extend(crate::pricing::overlays::resolve_investor_overlays(
                &context,
                snapshot.programs.as_slice(),
                &base_candidate.product.amortization,
                &base_candidate.product.agency,
                base_candidate.product.investor.as_deref(),
            ));
            let product = ProductRef {
                code: base_candidate.product.code.clone(),
                name: base_candidate.product.name.clone(),
            };
            let prevalidated = evaluate_candidate_prevalidation(
                &context,
                product_prevalidation
                    .get(&base_candidate.product.code)
                    .and_then(Option::as_ref),
                &base_candidate.product.code,
                &attached,
            );
            if let Some(failure) = prevalidated {
                eval_meta.push(EvalMeta {
                    candidate: base_candidate,
                    assumptions,
                    derived_facts,
                    fact_overrides,
                    prevalidated: Some((failure, attached, context)),
                });
                continue;
            }
            let share_key = decision_share_key(
                snapshot,
                base_candidate.product.eligibility_base.as_deref(),
                &product.code,
                &context,
            );
            eval_inputs.push(ProductDecisionEval {
                span_key: base_candidate.key.clone(),
                base_key: base_candidate.product.eligibility_base.clone(),
                context,
                attached,
                product,
                share_key,
            });
            eval_meta.push(EvalMeta {
                candidate: base_candidate,
                assumptions,
                derived_facts,
                fact_overrides,
                prevalidated: None,
            });
            continue;
        }

        // Version 2 is variant-first. Optional variant-producing programs are
        // enumerated as compatible subsets; mandatory overlays layer onto every
        // subset; legacy always-applied overlays retain their manual/auto
        // behavior without splitting the outcome.
        let expansion = crate::pricing::variants::expand_product_variants(
            &base_context,
            snapshot.programs.as_slice(),
            &base_candidate.product.amortization,
            &base_candidate.product.agency,
            base_candidate.product.investor.as_deref(),
        );
        if expansion.truncated {
            truncated_product_paths.insert(base_candidate.key.clone());
        }
        expansion_limits = Some((
            expansion.max_optional_programs_per_variant,
            expansion.max_variants_per_product_path,
        ));

        for plan in expansion.plans {
            let program_set = plan.program_set();
            let optional_programs: Vec<String> = plan
                .optional_programs
                .iter()
                .map(|program| program.key.clone())
                .collect();
            let mandatory_programs: Vec<String> = plan
                .mandatory_programs
                .iter()
                .map(|program| program.key.clone())
                .collect();
            let always_applied_programs: Vec<String> = plan
                .always_applied_programs
                .iter()
                .map(|program| program.key.clone())
                .collect();
            let mut candidate = base_candidate.clone();
            candidate.key = format!("{}{}", candidate.key, plan.key_suffix());
            candidate.variant = Some(VariantInfo {
                program_set: program_set.clone(),
                optional_programs: optional_programs.clone(),
                mandatory_programs: mandatory_programs.clone(),
                always_applied_programs: always_applied_programs.clone(),
                optional_program_count: expansion.optional_program_count,
                expansion_truncated: expansion.truncated,
            });

            let mut context = base_context.clone();
            context["variant"] = json!({
                "key": candidate.key,
                "programSet": program_set.clone(),
                "optionalPrograms": optional_programs,
                "mandatoryPrograms": mandatory_programs,
                "alwaysAppliedPrograms": always_applied_programs,
            });
            let mut attached = plan.attached_programs();
            let (context, derived_facts, fact_overrides) = finalize_candidate_context(
                context,
                &candidate.product,
                &program_set,
                &req.fact_overrides,
                fact_override_applications.clone(),
            );
            attached.extend(crate::pricing::overlays::resolve_investor_overlays(
                &context,
                snapshot.programs.as_slice(),
                &candidate.product.amortization,
                &candidate.product.agency,
                candidate.product.investor.as_deref(),
            ));
            let product = ProductRef {
                code: candidate.product.code.clone(),
                name: candidate.product.name.clone(),
            };
            let prevalidated = evaluate_candidate_prevalidation(
                &context,
                product_prevalidation
                    .get(&candidate.product.code)
                    .and_then(Option::as_ref),
                &candidate.product.code,
                &attached,
            );
            if let Some(failure) = prevalidated {
                eval_meta.push(EvalMeta {
                    candidate,
                    assumptions: assumptions.clone(),
                    derived_facts,
                    fact_overrides,
                    prevalidated: Some((failure, attached, context)),
                });
                continue;
            }
            let share_key = decision_share_key(
                snapshot,
                candidate.product.eligibility_base.as_deref(),
                &product.code,
                &context,
            );
            eval_inputs.push(ProductDecisionEval {
                span_key: candidate.key.clone(),
                base_key: candidate.product.eligibility_base.clone(),
                context,
                attached,
                product,
                share_key,
            });
            eval_meta.push(EvalMeta {
                candidate,
                assumptions: assumptions.clone(),
                derived_facts,
                fact_overrides,
                prevalidated: None,
            });
        }
    }

    let candidates_evaluated = eval_meta.len();
    let catalog_prevalidated_rows = eval_meta
        .iter()
        .filter(|meta| meta.prevalidated.is_some())
        .count();
    let engine_candidates = eval_inputs.len();
    tracing::Span::current().record("candidates", engine_candidates);
    let eval_batch = evaluate_product_decisions(
        engine.clone(),
        eval_inputs,
        collect_traces,
        req.mode == SearchMode::Strict && !include_ineligible,
    )
    .await;
    let evals = eval_batch.results;
    let eval_stats = eval_batch.stats;

    let mut rows = Vec::new();
    let mut pricing_inputs = Vec::new();
    let mut engine_ineligible_rows = 0usize;
    let mut evals = evals.into_iter();
    for meta in eval_meta {
        let EvalMeta {
            candidate,
            assumptions,
            derived_facts,
            fact_overrides,
            prevalidated,
        } = meta;
        if let Some((failure, attached, context)) = prevalidated {
            // Eligible-only callers never receive hard-ineligible rows, so do
            // not pay even the cheap row-materialization cost for catalog
            // rejections. Summary counters below still account for them.
            if include_ineligible {
                rows.push(search_outcome(
                    candidate,
                    assumptions,
                    derived_facts,
                    fact_overrides,
                    SearchOutcomeStatus::Ineligible,
                    vec![failure.reason],
                    Vec::new(),
                    &attached,
                    &context,
                    None,
                ));
            }
            continue;
        }
        let join = evals.next().expect("eval result for engine candidate");
        match join {
            Ok(output) => {
                let crate::pricing::eligibility::ProductDecisionOutput {
                    product,
                    outcome,
                    attached,
                    context,
                    ..
                } = output;
                match outcome {
                    Ok(value) => {
                        // Lazy materialization (MPE-445): the cheap verdict
                        // analysis decides filtering and pricing before any
                        // response-row construction. Ineligible rows an
                        // eligible-only caller will never receive are dropped
                        // here rather than built and retained away at the end,
                        // and pricing inputs are cloned only for rows pricing
                        // will actually consume.
                        let analysis =
                            analyze_decision_outcome(&value, &attached, &context, req.mode);
                        if analysis.status == SearchOutcomeStatus::Ineligible {
                            engine_ineligible_rows += 1;
                            if !include_ineligible {
                                continue;
                            }
                        }
                        if req.pricing.is_some_and(|options| {
                            analysis.status == SearchOutcomeStatus::Eligible
                                || (analysis.status == SearchOutcomeStatus::Conditional
                                    && options.include_conditional)
                        }) {
                            pricing_inputs.push((
                                rows.len(),
                                product.clone(),
                                context.clone(),
                                attached.clone(),
                            ));
                        }
                        rows.push(search_outcome(
                            candidate,
                            assumptions,
                            derived_facts,
                            fact_overrides,
                            analysis.status,
                            analysis.hard_reasons,
                            analysis.required_inputs,
                            &attached,
                            &context,
                            value.get("trace").cloned(),
                        ));
                    }
                    Err(err) => {
                        engine_ineligible_rows += 1;
                        if include_ineligible {
                            rows.push(error_row(
                                candidate,
                                assumptions,
                                derived_facts,
                                fact_overrides,
                                json_reason(&err),
                            ));
                        }
                    }
                }
            }
            Err(e) => {
                engine_ineligible_rows += 1;
                if include_ineligible {
                    rows.push(error_row(
                        candidate,
                        assumptions,
                        derived_facts,
                        fact_overrides,
                        json!({
                            "id": "error.evalTask",
                            "message": format!("eval task failed: {e}"),
                            "source": "system",
                        }),
                    ));
                }
            }
        }
    }
    debug_assert!(evals.next().is_none());

    let pricing_summary = if let Some(options) = req.pricing {
        let started = std::time::Instant::now();
        let candidates = pricing_inputs.len();
        let pricing_evals: Vec<_> = pricing_inputs
            .into_iter()
            .map(|(row_index, product, context, attached)| {
                let engine = engine.clone();
                async move {
                    let product_code = product.code.clone();
                    let result = crate::pricing::pipeline::price_prepared_candidate(
                        snapshot,
                        engine,
                        product,
                        context,
                        attached,
                        options.rate,
                        options.lock_term_days,
                        collect_traces,
                    )
                    .await;
                    (row_index, product_code, result)
                }
            })
            .collect();
        let mut priced_count = 0;
        let mut unpriced_count = 0;
        for (row_index, product_code, result) in futures::future::join_all(pricing_evals).await {
            rows[row_index].pricing = Some(match result {
                Ok(priced) => {
                    priced_count += 1;
                    let mut value = serde_json::to_value(priced).unwrap_or_default();
                    value["status"] = json!("priced");
                    value["variantKey"] = json!(rows[row_index].key);
                    value
                }
                Err(reason) => {
                    unpriced_count += 1;
                    json!({
                        "status": "unpriced",
                        "reason": reason,
                        "variantKey": rows[row_index].key,
                        "product": {"code": product_code},
                    })
                }
            });
        }
        Some(SearchPricingSummary {
            candidates,
            priced: priced_count,
            unpriced: unpriced_count,
            elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
        })
    } else {
        None
    };

    let eligible_count = rows
        .iter()
        .filter(|r| r.status == SearchOutcomeStatus::Eligible)
        .count();
    let conditional_count = rows
        .iter()
        .filter(|r| r.status == SearchOutcomeStatus::Conditional)
        .count();
    // Engine ineligible rows are counted as they are analyzed — including
    // filtered rows that were never materialized — so this total is identical
    // whether or not the caller asked for ineligible rows. Catalog
    // prevalidated rows are always hard-ineligible rejections.
    let ineligible_count = engine_ineligible_rows + catalog_prevalidated_rows;
    debug_assert!(
        include_ineligible
            || rows
                .iter()
                .all(|r| r.status != SearchOutcomeStatus::Ineligible)
    );
    // Reduction is response shaping, not an eligibility mutation: apply it
    // only after pricing so economic rank is available. The outcome counts
    // above remain evaluation facts rather than winner-only counts.
    let rows_before_execution_reduction = rows.len();
    if response_profile == SearchResponseProfile::Shopping
        && execution_reduction == ExecutionReduction::BestExecution
    {
        rows = reduce_best_execution(rows);
    }
    let execution_reduction_drops = rows_before_execution_reduction - rows.len();
    if response_profile == SearchResponseProfile::Shopping {
        for row in &mut rows {
            compact_shopping_row(row);
        }
    }
    let groups =
        (response_profile == SearchResponseProfile::Audit).then(|| build_groups(&rows, req.mode));
    let mut applied_constraints = serde_json::to_value(&req.constraints).unwrap_or_default();
    let implicit_json = implicit.as_json();
    if !implicit_json.as_object().is_none_or(Map::is_empty) {
        applied_constraints["selectedLoan"] = implicit_json;
    }

    let variant_expansion = v2.then(|| {
        let (max_optional, max_variants) = expansion_limits.unwrap_or((
            crate::pricing::variants::MAX_OPTIONAL_PROGRAMS_PER_VARIANT,
            crate::pricing::variants::MAX_VARIANTS_PER_PRODUCT_PATH,
        ));
        VariantExpansionReport {
            max_optional_programs_per_variant: max_optional,
            max_variants_per_product_path: max_variants,
            truncated_product_paths: truncated_product_paths.into_iter().collect(),
        }
    });

    Ok(ProductSearchReport {
        version: req.version,
        revision: match revision {
            EvalRevision::Latest => "latest".to_string(),
            EvalRevision::Draft => "draft".to_string(),
            EvalRevision::AsOf(ts) => ts.to_rfc3339(),
        },
        mode: req.mode,
        response_profile,
        execution_reduction,
        applied_constraints,
        summary: SearchSummary {
            products_scanned: products.len(),
            products_excluded,
            candidates_evaluated,
            main_eval_invocations: eval_stats.main_eval_invocations,
            sharing_hits: eval_stats.sharing_hits,
            sharing_misses: eval_stats.sharing_misses,
            unshared_rows: eval_stats.unshared_rows,
            catalog_prevalidated_rows,
            engine_candidates,
            decision_eval_invocations: eval_stats.decision_eval_invocations,
            fast_fail_product_skips: eval_stats.fast_fail_product_skips,
            eval_workers: eval_stats.eval_workers,
            eval_runtimes: eval_stats.eval_runtimes,
            eligible: eligible_count,
            conditional: conditional_count,
            ineligible: ineligible_count,
            rows_before_execution_reduction,
            execution_reduction_drops,
            returned: rows.len(),
        },
        results: rows,
        groups,
        variant_expansion,
        pricing_summary,
    })
}

fn validate_underwriting(underwriting: &SearchUnderwriting) -> Result<(), AppError> {
    // Assumptions become eval context, so they are inside the same no-PII
    // boundary as common facts rather than a side channel around the guard.
    crate::security::pii_guard::check_loan(
        &serde_json::to_value(&underwriting.by_path).unwrap_or_default(),
    )?;
    for (path, value) in &underwriting.by_path {
        if path.trim().is_empty() {
            return Err(AppError::BadRequest(
                "underwriting.byPath keys must be non-empty execution paths".into(),
            ));
        }
        let Some(obj) = value.as_object() else {
            return Err(AppError::BadRequest(format!(
                "underwriting.byPath.{path} must be an object"
            )));
        };
        if obj.contains_key("path") {
            return Err(AppError::BadRequest(format!(
                "underwriting.byPath.{path}.path is reserved; the execution-path dimension supplies it"
            )));
        }
        if obj.contains_key("result") && obj.contains_key("ausRecommendation") {
            return Err(AppError::BadRequest(format!(
                "underwriting.byPath.{path} must not mix result.recommendation with legacy flat ausRecommendation"
            )));
        }
        if let Some(result) = obj.get("result") {
            let Some(result_obj) = result.as_object() else {
                return Err(AppError::BadRequest(format!(
                    "underwriting.byPath.{path}.result must be an object"
                )));
            };
            if let Some(source) = result_obj.get("source") {
                let Some(source) = source.as_str() else {
                    return Err(AppError::BadRequest(format!(
                        "underwriting.byPath.{path}.result.source must be a string"
                    )));
                };
                if !matches!(source, "supplied" | "assumed") {
                    return Err(AppError::BadRequest(format!(
                        "underwriting.byPath.{path}.result.source must be 'supplied' or 'assumed'"
                    )));
                }
            }
            if result_obj
                .get("system")
                .is_some_and(|value| !value.is_string())
            {
                return Err(AppError::BadRequest(format!(
                    "underwriting.byPath.{path}.result.system must be a string"
                )));
            }
            match result_obj.get("recommendation") {
                Some(value) if value.as_str().is_some_and(|text| !text.trim().is_empty()) => {}
                _ => {
                    return Err(AppError::BadRequest(format!(
                        "underwriting.byPath.{path}.result.recommendation must be a non-empty string"
                    )));
                }
            }
        }
    }
    Ok(())
}

fn validate_fact_overrides(overrides: &SearchFactOverrides) -> Result<(), AppError> {
    crate::security::pii_guard::check_loan(&serde_json::to_value(overrides).unwrap_or_default())?;
    for (scope, entries) in [
        ("byProduct", &overrides.by_product),
        ("byProgram", &overrides.by_program),
    ] {
        for (key, value) in entries {
            if key.trim().is_empty() {
                return Err(AppError::BadRequest(format!(
                    "factOverrides.{scope} keys must be non-empty"
                )));
            }
            let Some(obj) = value.as_object() else {
                return Err(AppError::BadRequest(format!(
                    "factOverrides.{scope}.{key} must be an object"
                )));
            };
            crate::domain::loan::LoanScenario::parse(value).map_err(|e| {
                AppError::BadRequest(format!(
                    "invalid factOverrides.{scope}.{key} loan model: {e}"
                ))
            })?;
            for forbidden in ["product", "variant", "derived"] {
                if obj.contains_key(forbidden) {
                    return Err(AppError::BadRequest(format!(
                        "factOverrides.{scope}.{key}.{forbidden} is reserved catalog/eval context"
                    )));
                }
            }
            if let Some(loan) = obj.get("loan").and_then(Value::as_object) {
                for dimension in ["type", "amortization", "termMonths"] {
                    if loan.contains_key(dimension) {
                        return Err(AppError::BadRequest(format!(
                            "factOverrides.{scope}.{key}.loan.{dimension} is a search constraint, not an override"
                        )));
                    }
                }
                if loan
                    .get("arm")
                    .and_then(Value::as_object)
                    .is_some_and(|arm| arm.contains_key("initialFixedMonths"))
                {
                    return Err(AppError::BadRequest(format!(
                        "factOverrides.{scope}.{key}.loan.arm.initialFixedMonths is a search constraint, not an override"
                    )));
                }
            }
            if obj
                .get("underwriting")
                .and_then(Value::as_object)
                .is_some_and(|underwriting| underwriting.contains_key("path"))
            {
                return Err(AppError::BadRequest(format!(
                    "factOverrides.{scope}.{key}.underwriting.path is a search constraint, not an override"
                )));
            }
        }
    }
    Ok(())
}

fn merge_root_objects(target: &mut Value, overlay: &Value) {
    let Some(overlay_obj) = overlay.as_object() else {
        return;
    };
    for (key, value) in overlay_obj {
        match (target.get_mut(key), value) {
            (Some(Value::Object(target_child)), Value::Object(_)) => {
                merge_objects_value(target_child, value);
            }
            _ => {
                target[key] = value.clone();
            }
        }
    }
}

fn apply_program_fact_overrides(
    ctx: &mut Value,
    program_keys: &[String],
    overrides: &SearchFactOverrides,
    applications: &mut Vec<FactOverrideApplication>,
) {
    for key in program_keys {
        if let Some(overlay) = overrides.by_program.get(key) {
            merge_root_objects(ctx, overlay);
            applications.push(FactOverrideApplication {
                scope: "program".into(),
                key: key.clone(),
                source: format!("factOverrides.byProgram.{key}"),
            });
        }
    }
}

/// Evaluates product-owned prevalidation first, then attached overlay-owned
/// prevalidation in deterministic attachment order. Investor overlay owners use
/// their `investor:<code>` provenance so generated rows explain which catalog
/// layer conclusively rejected the candidate.
fn evaluate_candidate_prevalidation(
    context: &Value,
    product_spec: Option<&PrevalidationSpec>,
    product_code: &str,
    attached: &[crate::pricing::overlays::AttachedProgram],
) -> Option<PrevalidationFailure> {
    let mut rescinded_reason_ids = BTreeSet::new();
    for overlay in attached {
        if let Some(delta) = overlay.spec.eligibility.as_ref() {
            rescinded_reason_ids.extend(delta.suppress_reasons.iter().cloned());
            rescinded_reason_ids.extend(delta.relax.iter().map(|rule| rule.reason_id.clone()));
        }
    }

    if let Some(spec) = product_spec {
        let owner = format!("product:{product_code}");
        if let Some(failure) = evaluate_prevalidation_with_rescinded(
            context,
            [(owner.as_str(), spec)],
            &rescinded_reason_ids,
        ) {
            return Some(failure);
        }
    }
    for overlay in attached {
        let Some(spec) = overlay.spec.prevalidation.as_ref() else {
            continue;
        };
        let owner = if crate::pricing::overlays::is_investor_overlay(&overlay.spec) {
            format!("investor:{}", overlay.key)
        } else {
            format!("program:{}", overlay.key)
        };
        if let Some(failure) = evaluate_prevalidation_with_rescinded(
            context,
            [(owner.as_str(), spec)],
            &rescinded_reason_ids,
        ) {
            return Some(failure);
        }
    }
    None
}

fn finalize_candidate_context(
    mut ctx: Value,
    product: &SearchProductRow,
    program_keys: &[String],
    overrides: &SearchFactOverrides,
    mut applications: Vec<FactOverrideApplication>,
) -> (
    Value,
    Vec<crate::pricing::derived::DerivedFact>,
    Vec<FactOverrideApplication>,
) {
    apply_program_fact_overrides(&mut ctx, program_keys, overrides, &mut applications);
    let exact_term_u32 = u32::try_from(product.exact_term()).unwrap_or(1).max(1);
    let derived_facts = crate::pricing::derived::apply_product_fact_derivations(
        &mut ctx,
        exact_term_u32,
        &product.amortization,
        &product.interest_only,
    );
    (ctx, derived_facts, applications)
}

/// Lifts legacy scalar product dimensions out of common facts and returns
/// them as selected-loan constraints. This is the compatibility bridge called
/// out by the megaplan: caller-supplied loan type/amortization/term/path are
/// filters, never facts injected across the whole catalog.
fn normalize_common_facts(input: &Value) -> Result<(Value, ImplicitConstraints), AppError> {
    if !input.is_object() {
        return Err(AppError::BadRequest(
            "commonFacts must be a loan-scenario object".into(),
        ));
    }
    crate::security::pii_guard::check_loan(input)?;
    crate::domain::loan::LoanScenario::parse(input)
        .map_err(|e| AppError::BadRequest(format!("invalid commonFacts loan model: {e}")))?;

    let mut facts = input.clone();
    let mut implicit = ImplicitConstraints::default();
    if let Some(loan) = facts.get_mut("loan").and_then(Value::as_object_mut) {
        implicit.loan_type = loan
            .remove("type")
            .and_then(|v| v.as_str().map(str::to_string));
        implicit.amortization = loan
            .remove("amortization")
            .and_then(|v| v.as_str().map(str::to_string));
        implicit.term_months = loan
            .remove("termMonths")
            .and_then(|v| v.as_u64())
            .and_then(|v| u32::try_from(v).ok());
        if let Some(arm) = loan.get_mut("arm").and_then(Value::as_object_mut) {
            implicit.arm_initial_fixed_months = arm
                .remove("initialFixedMonths")
                .and_then(|v| v.as_u64())
                .and_then(|v| u32::try_from(v).ok());
        }
    }
    if let Some(underwriting) = facts.get_mut("underwriting").and_then(Value::as_object_mut) {
        implicit.execution_path = underwriting
            .remove("path")
            .and_then(|v| v.as_str().map(str::to_string));
    }
    Ok((facts, implicit))
}

fn product_matches(
    product: &SearchProductRow,
    constraints: &SearchConstraints,
    implicit: &ImplicitConstraints,
) -> bool {
    let exact_term_u32 = u32::try_from(product.exact_term()).unwrap_or(0);
    let explicitly_requested = constraints.products.iter().any(|c| c == &product.code);
    if !constraints.products.is_empty() && !explicitly_requested {
        return false;
    }
    // Regression fixtures inserted into shared test databases must never
    // contaminate realistic wide-open search. Selecting the additive test
    // lane (or explicitly naming the product) is the deliberate opt-in.
    if product.catalog_lane == "test"
        && !explicitly_requested
        && constraints.catalog_lane.as_deref() != Some("test")
    {
        return false;
    }
    if !constraints.agencies.is_empty()
        && !constraints.agencies.iter().any(|a| a == &product.agency)
    {
        return false;
    }
    if !constraints.investors.is_empty() {
        let Some(investor) = product.investor.as_deref() else {
            return false;
        };
        if !constraints.investors.iter().any(|i| i == investor) {
            return false;
        }
    }
    if !constraints.loan_types.is_empty()
        && !constraints
            .loan_types
            .iter()
            .any(|t| t == &product.loan_type)
    {
        return false;
    }
    if implicit
        .loan_type
        .as_ref()
        .is_some_and(|selected| selected != &product.loan_type)
    {
        return false;
    }
    if !constraints.amortizations.is_empty()
        && !constraints
            .amortizations
            .iter()
            .any(|a| a == &product.amortization)
    {
        return false;
    }
    if implicit
        .amortization
        .as_ref()
        .is_some_and(|selected| selected != &product.amortization)
    {
        return false;
    }
    if !constraints.term_months.is_empty() && !constraints.term_months.contains(&exact_term_u32) {
        return false;
    }
    if implicit
        .term_months
        .is_some_and(|selected| selected != exact_term_u32)
    {
        return false;
    }
    if constraints
        .min_term_months
        .is_some_and(|min| exact_term_u32 < min)
        || constraints
            .max_term_months
            .is_some_and(|max| exact_term_u32 > max)
    {
        return false;
    }
    if !constraints.arm_initial_fixed_months.is_empty() {
        let months = product
            .arm_initial_fixed_months
            .and_then(|v| u32::try_from(v).ok());
        if !months.is_some_and(|m| constraints.arm_initial_fixed_months.contains(&m)) {
            return false;
        }
    }
    !implicit.arm_initial_fixed_months.is_some_and(|selected| {
        product
            .arm_initial_fixed_months
            .and_then(|v| u32::try_from(v).ok())
            != Some(selected)
    })
}

async fn resolve_conforming_limit(engine: &DecisionEngine, loan: &Value) -> Option<f64> {
    let engine = engine.clone();
    let loan = loan.clone();
    tokio::task::spawn_blocking(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("eval runtime");
        rt.block_on(engine.evaluate_serialized(
            "limits.conforming",
            loan.into(),
            EvaluationSerializedOptions::default(),
        ))
        .ok()
        .and_then(|out| {
            out.get("result")
                .and_then(|r| r.get("value"))
                .and_then(Value::as_f64)
        })
    })
    .await
    .ok()
    .flatten()
}

fn candidate_context(
    base: &Value,
    product: &SearchProductRow,
    execution_path: Option<&str>,
    underwriting: &SearchUnderwriting,
    fact_overrides: &SearchFactOverrides,
) -> (Value, Vec<SearchAssumption>, Vec<FactOverrideApplication>) {
    let mut ctx = base.clone();
    let exact_term = product.exact_term();
    {
        let loan = ensure_object(&mut ctx, "loan");
        loan.insert("type".into(), json!(product.loan_type));
        loan.insert("amortization".into(), json!(product.amortization));
        loan.insert("termMonths".into(), json!(exact_term));
        if product.amortization == "arm" {
            if !loan.get("arm").is_some_and(Value::is_object) {
                loan.insert("arm".into(), json!({}));
            }
            if let Some(months) = product.arm_initial_fixed_months {
                loan["arm"]["initialFixedMonths"] = json!(months);
            }
        } else {
            loan.remove("arm");
        }
    }

    let mut applications = Vec::new();
    if let Some(overlay) = fact_overrides.by_product.get(&product.code) {
        merge_root_objects(&mut ctx, overlay);
        applications.push(FactOverrideApplication {
            scope: "product".into(),
            key: product.code.clone(),
            source: format!("factOverrides.byProduct.{}", product.code),
        });
    }

    let mut assumptions = Vec::new();
    {
        let underwriting_obj = ensure_object(&mut ctx, "underwriting");
        if let Some(path) = execution_path {
            if let Some(overlay) = underwriting.by_path.get(path) {
                let (merge_overlay, mut overlay_assumptions) =
                    normalize_underwriting_overlay(path, overlay);
                assumptions.append(&mut overlay_assumptions);
                merge_objects_value(underwriting_obj, &merge_overlay);
            }
            underwriting_obj.insert("path".into(), json!(path));
        } else {
            underwriting_obj.remove("path");
        }
    }

    ctx["product"] = json!({
        "code": product.code,
        "loanType": product.loan_type,
        "amortization": product.amortization,
        // Preserve the legacy meaning: this is the term-bucket anchor used by
        // seeded shared decisions and pricing matrices.
        "termMonths": product.term_months,
        "exactTermMonths": exact_term,
        "agency": product.agency,
        "armInitialFixedMonths": product.arm_initial_fixed_months,
        "executionPath": execution_path,
        "productFamily": product.product_family,
        "investor": product.investor,
        "armIndex": product.arm_index,
        "armMargin": product.arm_margin,
        "armCapFamily": product.arm_cap_family,
        "interestOnly": product.interest_only,
        "rateSheetKey": product.rate_sheet_key.as_deref().unwrap_or(&product.code),
        "investorKind": product.investor_kind,
        "investorContentClass": product.investor_content_class,
        "investorOwner": product.investor_owner,
    });
    (ctx, assumptions, applications)
}

/// Normalizes a path-specific underwriting overlay. The preferred shape is
/// `{result: {recommendation, source, system?}}`; `source: "supplied"` is
/// caller evidence and therefore not reported as an assumption. Legacy flat
/// `ausRecommendation` overlays remain accepted and are explicitly marked as
/// assumed so old integrations can never masquerade as supplied AUS results.
fn normalize_underwriting_overlay(path: &str, overlay: &Value) -> (Value, Vec<SearchAssumption>) {
    let source = format!("underwriting.byPath.{path}");
    let mut merge_overlay = overlay.clone();
    let mut assumptions = Vec::new();

    if let Some(result) = overlay.get("result").and_then(Value::as_object) {
        let result_source = result
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or("assumed");
        if let Some(recommendation) = result.get("recommendation").and_then(Value::as_str) {
            merge_overlay["ausRecommendation"] = json!(recommendation);
            merge_overlay["ausResultSource"] = json!(result_source);
            if result_source == "assumed" {
                assumptions.push(SearchAssumption {
                    path: "underwriting.ausRecommendation".into(),
                    value: json!(recommendation),
                    source: source.clone(),
                });
            }
        }
        let mut remainder = overlay.clone();
        if let Some(obj) = remainder.as_object_mut() {
            obj.remove("result");
        }
        collect_assumptions("underwriting", &remainder, &source, &mut assumptions);
    } else {
        collect_assumptions("underwriting", overlay, &source, &mut assumptions);
        if overlay.get("ausRecommendation").is_some() {
            merge_overlay["ausResultSource"] = json!("assumed");
        }
    }
    (merge_overlay, assumptions)
}

fn ensure_object<'a>(value: &'a mut Value, key: &str) -> &'a mut Map<String, Value> {
    if !value.get(key).is_some_and(Value::is_object) {
        value[key] = json!({});
    }
    value
        .get_mut(key)
        .and_then(Value::as_object_mut)
        .expect("section object")
}

fn merge_objects_value(target: &mut Map<String, Value>, overlay: &Value) {
    if let Some(overlay_obj) = overlay.as_object() {
        for (key, value) in overlay_obj {
            match (target.get_mut(key), value) {
                (Some(Value::Object(target_child)), Value::Object(overlay_child)) => {
                    merge_objects_value(target_child, &Value::Object(overlay_child.clone()));
                }
                _ => {
                    target.insert(key.clone(), value.clone());
                }
            }
        }
    }
}

fn collect_assumptions(prefix: &str, value: &Value, source: &str, out: &mut Vec<SearchAssumption>) {
    if let Some(obj) = value.as_object() {
        for (key, child) in obj {
            collect_assumptions(&format!("{prefix}.{key}"), child, source, out);
        }
    } else {
        out.push(SearchAssumption {
            path: prefix.to_string(),
            value: value.clone(),
            source: source.to_string(),
        });
    }
}

/// Cheap verdict analysis for one successful decision outcome. This is the
/// only computation needed to decide whether a row survives eligible-only
/// filtering; the bulky response-row construction in `search_outcome` is
/// skipped entirely for rows that will not be returned (MPE-445).
struct DecisionAnalysis {
    status: SearchOutcomeStatus,
    hard_reasons: Vec<Value>,
    required_inputs: Vec<Value>,
}

fn analyze_decision_outcome(
    value: &Value,
    attached: &[crate::pricing::overlays::AttachedProgram],
    context: &Value,
    mode: SearchMode,
) -> DecisionAnalysis {
    let result = value.get("result");
    let decision_eligible = result
        .and_then(|r| r.get("eligible"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let reasons: Vec<Value> = result
        .and_then(|r| r.get("reasons"))
        .and_then(Value::as_array)
        .map(|rs| rs.iter().map(normalize_reason).collect())
        .unwrap_or_default();
    let reasons = if attached.is_empty() {
        reasons
    } else {
        crate::pricing::overlays::apply_eligibility_deltas(reasons, attached, context)
    };
    let decision_eligible = if attached.is_empty() {
        decision_eligible
    } else {
        reasons.is_empty()
    };
    let (hard_reasons, required_inputs) = partition_missing_inputs(reasons, context);
    let mut hard_reasons = hard_reasons;
    if !decision_eligible && hard_reasons.is_empty() && required_inputs.is_empty() {
        hard_reasons.push(json!({
            "id": "error.verdict",
            "message": "decision returned ineligible without a fail reason",
            "source": "system",
        }));
    }
    let status = match mode {
        SearchMode::Strict => {
            if decision_eligible && hard_reasons.is_empty() && required_inputs.is_empty() {
                SearchOutcomeStatus::Eligible
            } else {
                SearchOutcomeStatus::Ineligible
            }
        }
        SearchMode::Conditional => {
            if decision_eligible && hard_reasons.is_empty() && required_inputs.is_empty() {
                SearchOutcomeStatus::Eligible
            } else if hard_reasons.is_empty() {
                SearchOutcomeStatus::Conditional
            } else {
                SearchOutcomeStatus::Ineligible
            }
        }
    };
    DecisionAnalysis {
        status,
        hard_reasons,
        required_inputs,
    }
}

fn error_row(
    candidate: Candidate,
    assumptions: Vec<SearchAssumption>,
    derived_facts: Vec<crate::pricing::derived::DerivedFact>,
    fact_overrides: Vec<FactOverrideApplication>,
    reason: Value,
) -> SearchOutcome {
    search_outcome(
        candidate,
        assumptions,
        derived_facts,
        fact_overrides,
        SearchOutcomeStatus::Ineligible,
        vec![reason],
        Vec::new(),
        &[],
        &json!({}),
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn search_outcome(
    candidate: Candidate,
    assumptions: Vec<SearchAssumption>,
    derived_facts: Vec<crate::pricing::derived::DerivedFact>,
    fact_overrides: Vec<FactOverrideApplication>,
    status: SearchOutcomeStatus,
    reasons: Vec<Value>,
    required_inputs: Vec<Value>,
    attached: &[crate::pricing::overlays::AttachedProgram],
    context: &Value,
    trace: Option<Value>,
) -> SearchOutcome {
    let product = &candidate.product;
    let exact_term = product.exact_term();
    let (program_layer, investor_layer) = crate::pricing::overlays::partition_layers(attached);
    let programs: Vec<Value> = program_layer
        .iter()
        .map(crate::pricing::overlays::attachment_json)
        .collect();
    let investor_overlays: Vec<Value> = investor_layer
        .iter()
        .map(crate::pricing::overlays::attachment_json)
        .collect();
    let mut loan_context = json!({
        "type": product.loan_type,
        "amortization": product.amortization,
        "termMonths": exact_term,
    });
    if product.amortization == "arm" {
        if let Some(months) = product.arm_initial_fixed_months {
            loan_context["arm"] = json!({"initialFixedMonths": months});
        }
    }
    // Keep the response compact by projecting the candidate-specific loan
    // dimensions, but use the actual merged underwriting object. The latter
    // is the evidence that a DU outcome was not smuggled into an LPA lane (or
    // vice versa) when byPath assumptions are supplied.
    let underwriting_context = context
        .get("underwriting")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let mut execution_context = json!({
        "loan": loan_context,
        "underwriting": underwriting_context,
        "product": context.get("product").cloned().unwrap_or_default(),
    });
    if let Some(variant) = context.get("variant") {
        execution_context["variant"] = variant.clone();
    }
    if let Some(derived) = context.get("derived") {
        execution_context["derived"] = derived.clone();
    }
    if let Some(reference_data) = context.get("referenceData") {
        execution_context["referenceData"] = reference_data.clone();
    }
    SearchOutcome {
        key: candidate.key,
        product: ProductRef {
            code: product.code.clone(),
            name: product.name.clone(),
        },
        dimensions: ProductDimensions {
            agency: product.agency.clone(),
            loan_type: product.loan_type.clone(),
            amortization: product.amortization.clone(),
            term_months: exact_term,
            term_bucket_months: product.term_months,
            arm_initial_fixed_months: product.arm_initial_fixed_months,
            execution_path: candidate.execution_path.clone(),
            product_family: product.product_family.clone(),
            investor: product.investor.clone(),
            arm_index: product.arm_index.clone(),
            arm_margin: product.arm_margin,
            arm_cap_family: product.arm_cap_family.clone(),
            interest_only: product.interest_only.clone(),
            rate_sheet_key: Some(
                product
                    .rate_sheet_key
                    .clone()
                    .unwrap_or_else(|| product.code.clone()),
            ),
            investor_kind: product.investor_kind.clone(),
            investor_content_class: product.investor_content_class.clone(),
            investor_owner: product.investor_owner.clone(),
        },
        status,
        reasons,
        required_inputs,
        assumptions,
        derived_facts,
        fact_overrides,
        evidence: None,
        drilldown: None,
        programs,
        investor_overlays,
        variant: candidate.variant,
        execution_context,
        pricing: None,
        trace,
    }
}

/// Canonical comparable shopping group for best-execution reduction. Product
/// code, agency/investor, and execution path are deliberately omitted: those
/// are the execution alternatives being compared. Consumer/product shape and
/// exact shopper-program composition remain part of the group, so distinct
/// terms, ARM structures, interest-only behavior, and program variants never
/// collapse into one another.
fn execution_group_key(row: &SearchOutcome) -> String {
    let program_set = row_program_set(row).join("+");
    let overrides = row
        .fact_overrides
        .iter()
        .map(|item| format!("{}:{}", item.scope, item.key))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join("+");
    [
        row.dimensions.loan_type.as_str(),
        row.dimensions.amortization.as_str(),
        &row.dimensions.term_months.to_string(),
        &row.dimensions
            .arm_initial_fixed_months
            .map(|value| value.to_string())
            .unwrap_or_else(|| "none".into()),
        row.dimensions.arm_index.as_deref().unwrap_or("none"),
        &row.dimensions
            .arm_margin
            .map(|value| value.to_string())
            .unwrap_or_else(|| "none".into()),
        row.dimensions.arm_cap_family.as_deref().unwrap_or("none"),
        row.dimensions.interest_only.as_str(),
        row.dimensions.product_family.as_str(),
        &program_set,
        &overrides,
    ]
    .join("\u{1f}")
}

fn row_program_set(row: &SearchOutcome) -> Vec<String> {
    if let Some(variant) = &row.variant {
        return variant.program_set.clone();
    }
    let mut programs: Vec<String> = row
        .programs
        .iter()
        .filter_map(|program| program.get("code").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    programs.sort();
    programs.dedup();
    programs
}

fn status_rank(status: SearchOutcomeStatus) -> u8 {
    match status {
        SearchOutcomeStatus::Eligible => 0,
        SearchOutcomeStatus::Conditional => 1,
        SearchOutcomeStatus::Ineligible => 2,
    }
}

#[derive(Debug, Clone, PartialEq)]
struct ExecutionRank {
    status: SearchOutcomeStatus,
    pricing_state: u8,
    price: Option<f64>,
    required_inputs: usize,
    key: String,
}

fn execution_rank(row: &SearchOutcome) -> ExecutionRank {
    let pricing_status = row
        .pricing
        .as_ref()
        .and_then(|pricing| pricing.get("status"))
        .and_then(Value::as_str);
    let price = row
        .pricing
        .as_ref()
        .and_then(|pricing| pricing.get("lines"))
        .and_then(Value::as_array)
        .and_then(|lines| lines.first())
        .and_then(|line| line.get("price"))
        .and_then(Value::as_f64);
    let pricing_state = match (pricing_status, price) {
        (Some("priced"), Some(_)) => 0,
        (Some("priced"), None) | (Some("unpriced"), _) => 1,
        _ => 2,
    };
    ExecutionRank {
        status: row.status,
        pricing_state,
        price,
        required_inputs: row.required_inputs.len(),
        key: row.key.clone(),
    }
}

/// Deterministic best-execution ordering. Eligibility outranks economics; a
/// priceable execution outranks an unpriceable one; higher price at the pinned
/// rate wins; fewer missing inputs break conditional ties; finally the unique
/// row key breaks all remaining ties lexicographically. Non-price cost
/// components are not commingled into one scalar because their timing, payer,
/// and recurrence units are not commensurable; they remain visible on the row.
fn compare_execution_ranks(a: &ExecutionRank, b: &ExecutionRank) -> Ordering {
    status_rank(a.status)
        .cmp(&status_rank(b.status))
        .then_with(|| a.pricing_state.cmp(&b.pricing_state))
        .then_with(|| match (a.price, b.price) {
            (Some(left), Some(right)) => right.total_cmp(&left),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        })
        .then_with(|| a.required_inputs.cmp(&b.required_inputs))
        .then_with(|| a.key.cmp(&b.key))
}

fn reduce_best_execution(rows: Vec<SearchOutcome>) -> Vec<SearchOutcome> {
    let mut positions = BTreeMap::new();
    let mut winners: Vec<SearchOutcome> = Vec::new();
    for row in rows {
        let group = execution_group_key(&row);
        if let Some(index) = positions.get(&group).copied() {
            let candidate_rank = execution_rank(&row);
            let winner_rank = execution_rank(&winners[index]);
            if compare_execution_ranks(&candidate_rank, &winner_rank) == Ordering::Less {
                winners[index] = row;
            }
        } else {
            positions.insert(group, winners.len());
            winners.push(row);
        }
    }
    winners
}

fn compact_reason(reason: &Value) -> Value {
    let Some(object) = reason.as_object() else {
        return reason.clone();
    };
    let mut compact = Map::new();
    for key in ["id", "message", "source", "missingInput", "inputPath"] {
        if let Some(value) = object.get(key) {
            compact.insert(key.to_string(), value.clone());
        }
    }
    Value::Object(compact)
}

fn compact_shopping_pricing(mut pricing: Value) -> Value {
    if let Some(object) = pricing.as_object_mut() {
        // Row-level identity/overlay provenance already carries these fields;
        // repeating them inside every pricing payload doubles the bytes.
        object.remove("product");
        object.remove("programs");
        object.remove("investorOverlays");
        object.remove("variantKey");
        if let Some(lines) = object.get_mut("lines").and_then(Value::as_array_mut) {
            for line in lines {
                if let Some(adjustments) = line.get_mut("adjustments").and_then(Value::as_array_mut)
                {
                    for adjustment in adjustments {
                        if let Some(adjustment) = adjustment.as_object_mut() {
                            // Keep the matrix-level waterfall verdict and
                            // provenance, but omit raw matched-cell arrays,
                            // traces, transformation mechanics, and duplicated
                            // component metadata. Those remain in audit rows.
                            adjustment.remove("adjustments");
                            adjustment.remove("component");
                            adjustment.remove("transformations");
                            adjustment.remove("performance");
                            adjustment.remove("trace");
                            adjustment.remove("rawValue");
                        }
                    }
                }
            }
        }
    }
    pricing
}

fn compact_shopping_row(row: &mut SearchOutcome) {
    let mut overlay_sources = vec!["base".to_string(), "product".to_string()];
    overlay_sources.extend(row.programs.iter().filter_map(|program| {
        program
            .get("code")
            .and_then(Value::as_str)
            .map(|code| format!("program:{code}"))
    }));
    overlay_sources.extend(row.investor_overlays.iter().filter_map(|overlay| {
        overlay
            .get("code")
            .and_then(Value::as_str)
            .map(|code| format!("investor:{code}"))
    }));
    row.evidence = Some(CompactEvidence {
        assumptions: row
            .assumptions
            .iter()
            .map(|assumption| CompactEvidenceItem {
                path: assumption.path.clone(),
                source: assumption.source.clone(),
            })
            .collect(),
        derived_facts: row
            .derived_facts
            .iter()
            .map(|fact| CompactEvidenceItem {
                path: fact.path.clone(),
                source: fact.source.clone(),
            })
            .collect(),
        fact_overrides: row.fact_overrides.clone(),
        overlay_sources,
    });
    row.drilldown = Some(DrilldownRef {
        key: row.key.clone(),
        product: row.product.code.clone(),
        execution_path: row.dimensions.execution_path.clone(),
        program_set: row_program_set(row),
    });
    row.reasons = row.reasons.iter().map(compact_reason).collect();
    row.assumptions.clear();
    row.derived_facts.clear();
    row.fact_overrides.clear();
    row.pricing = row.pricing.take().map(compact_shopping_pricing);
    row.trace = None;
}

/// Splits decision/overlay reasons into hard failures and facts that are
/// currently unknown. Rule content can opt in explicitly with a
/// `missingInput` (or `inputPath`) field; current agency content is bridged
/// through stable `input.required.*` reason ids and a conservative canonical
/// mapping that only fires when the fact is actually absent/null.
fn partition_missing_inputs(reasons: Vec<Value>, context: &Value) -> (Vec<Value>, Vec<Value>) {
    let mut hard = Vec::new();
    let mut required = Vec::new();
    for reason in reasons {
        if let Some(path) = missing_input_path(&reason, context) {
            required.push(json!({
                "path": path,
                "reasonId": reason.get("id").cloned().unwrap_or(Value::Null),
                "message": reason.get("message").cloned().unwrap_or(Value::Null),
                "source": reason.get("source").cloned().unwrap_or(Value::Null),
            }));
        } else {
            hard.push(reason);
        }
    }
    (hard, required)
}

fn missing_input_path(reason: &Value, context: &Value) -> Option<String> {
    for key in ["missingInput", "inputPath"] {
        if let Some(path) = reason.get(key).and_then(Value::as_str) {
            if fact_missing(context, path) {
                return Some(path.to_string());
            }
        }
    }
    let id = reason.get("id").and_then(Value::as_str)?;
    let explicit = id
        .strip_prefix("input.required.")
        .map(|suffix| match suffix {
            "loan.totaldti" => "loan.totalDti",
            "existingloan" => "existingLoan",
            "existingloan.agency" => "existingLoan.agency",
            "existingloan.type" => "existingLoan.type",
            "existingloan.monthsseasoned" => "existingLoan.monthsSeasoned",
            "existingloan.paymenthistory.latepayments12months" => {
                "existingLoan.paymentHistory.latePayments12Months"
            }
            "existingloan.paymenthistory.current" => "existingLoan.paymentHistory.current",
            "existingloan.paymenthistory.latepayments180days" => {
                "existingLoan.paymentHistory.latePayments180Days"
            }
            "borrower.amiratio" => "borrower.amiRatio",
            "borrower.creditscore" => "borrower.creditScore",
            "underwriting.ausrecommendation" => "underwriting.ausRecommendation",
            "underwriting.usdaratiowaiverapproved" => "underwriting.usdaRatioWaiverApproved",
            "loan.housingexpenseratio" => "loan.housingExpenseRatio",
            "property.ruraleligible" => "property.ruralEligible",
            "transaction.usdarefinancetype" => "transaction.usdaRefinanceType",
            "transaction.usdaguaranteefinanced" => "transaction.usdaGuaranteeFeeFinanced",
            "property.appraisedvalue" => "property.appraisedValue",
            "refinancebenefit.paymentreduction" => {
                "transaction.refinanceBenefit.paymentReductionAmount"
            }
            "refinancebenefit.ratereduction" => "transaction.refinanceBenefit.rateReductionPercent",
            "refinancebenefit.nettangiblebenefit" => {
                "transaction.refinanceBenefit.netTangibleBenefit"
            }
            "refinancebenefit.recoupmentmonths" => "transaction.refinanceBenefit.recoupmentMonths",
            "loan.baseamount" => "loan.baseAmount",
            "loan.residualincome" => "loan.residualIncome",
            "loan.arm.initialfixedmonths" => "loan.arm.initialFixedMonths",
            "loan.arm.adjustmentintervalmonths" => "loan.arm.adjustmentIntervalMonths",
            "loan.arm.initialadjustmentcappercent" => "loan.arm.initialAdjustmentCapPercent",
            "loan.arm.periodicadjustmentcappercent" => "loan.arm.periodicAdjustmentCapPercent",
            "loan.arm.lifetimecappercent" => "loan.arm.lifetimeCapPercent",
            "borrower.householdsize" => "borrower.householdSize",
            "borrower.va.entitlementamount" => "borrower.va.entitlementAmount",
            "borrower.va.entitlementused" => "borrower.va.entitlementUsed",
            "borrower.va.fundingfeeexempt" => "borrower.va.fundingFeeExempt",
            "borrower.va.fundingfeefirstuse" => "borrower.va.fundingFeeFirstUse",
            "transaction.downpaymentpercent" => "transaction.downPaymentPercent",
            "transaction.vafundingfeefinanced" => "transaction.vaFundingFeeFinanced",
            "property.state" => "property.state",
            other => other,
        });
    if let Some(path) = explicit {
        if fact_missing(context, path) {
            return Some(path.to_string());
        }
    }
    let canonical = match id {
        "aus.approveeligible" | "lpa.accept.required" => Some("underwriting.ausRecommendation"),
        "creditscore.required" => Some("borrower.creditScore"),
        "coe.required" => Some("borrower.va.coeStatus"),
        "rural.eligibility" => Some("property.ruralEligible"),
        "occupancy.primary" => Some("property.occupancy"),
        "units.max" | "units.min" => Some("loan.units"),
        "renovation.required" | "renovation.cost.required" => Some("transaction.renovationCost"),
        "energyimprovement.required" | "energy.cost.required" => {
            Some("transaction.energyImprovementCost")
        }
        _ => None,
    }?;
    if fact_missing(context, canonical) {
        Some(canonical.to_string())
    } else {
        None
    }
}

fn fact_missing(context: &Value, path: &str) -> bool {
    let mut current = context;
    for segment in path.split('.') {
        let Some(next) = current.get(segment) else {
            return true;
        };
        if next.is_null() {
            return true;
        }
        current = next;
    }
    false
}

fn build_groups(rows: &[SearchOutcome], mode: SearchMode) -> SearchGroups {
    let mut groups = SearchGroups {
        by_product: BTreeMap::new(),
        by_agency: BTreeMap::new(),
        by_investor: BTreeMap::new(),
        by_loan_type: BTreeMap::new(),
        by_product_family: BTreeMap::new(),
        by_amortization: BTreeMap::new(),
        by_term: BTreeMap::new(),
        by_program: BTreeMap::new(),
        by_execution_path: BTreeMap::new(),
        by_strictness: BTreeMap::new(),
        by_status: BTreeMap::new(),
    };
    for row in rows {
        insert_group(&mut groups.by_product, row.product.code.clone(), &row.key);
        insert_group(
            &mut groups.by_agency,
            row.dimensions.agency.clone(),
            &row.key,
        );
        if let Some(investor) = &row.dimensions.investor {
            insert_group(&mut groups.by_investor, investor.clone(), &row.key);
        }
        insert_group(
            &mut groups.by_loan_type,
            row.dimensions.loan_type.clone(),
            &row.key,
        );
        insert_group(
            &mut groups.by_product_family,
            row.dimensions.product_family.clone(),
            &row.key,
        );
        if row.programs.is_empty() {
            insert_group(&mut groups.by_program, "<none>".into(), &row.key);
        } else {
            for program in &row.programs {
                if let Some(code) = program.get("code").and_then(Value::as_str) {
                    insert_group(&mut groups.by_program, code.to_string(), &row.key);
                }
            }
        }
        insert_group(
            &mut groups.by_amortization,
            row.dimensions.amortization.clone(),
            &row.key,
        );
        insert_group(
            &mut groups.by_term,
            row.dimensions.term_months.to_string(),
            &row.key,
        );
        insert_group(
            &mut groups.by_execution_path,
            row.dimensions
                .execution_path
                .clone()
                .unwrap_or_else(|| "unspecified".into()),
            &row.key,
        );
        let strictness = serde_json::to_value(mode)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".into());
        insert_group(&mut groups.by_strictness, strictness, &row.key);
        let status = serde_json::to_value(row.status)
            .ok()
            .and_then(|value| value.as_str().map(str::to_string))
            .unwrap_or_else(|| "unknown".into());
        insert_group(&mut groups.by_status, status, &row.key);
    }
    groups
}

fn insert_group(map: &mut BTreeMap<String, Vec<String>>, key: String, outcome_key: &str) {
    map.entry(key).or_default().push(outcome_key.to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn product_dimensions_lift_out_of_common_facts() {
        let input = json!({
            "loan": {"purpose": "rateTermRefi", "type": "conventional", "amount": 400000,
                     "termMonths": 360, "amortization": "fixed", "ltv": 80},
            "underwriting": {"path": "du", "ausRecommendation": "approveEligible"}
        });
        let (facts, implicit) = normalize_common_facts(&input).unwrap();
        assert!(facts["loan"].get("type").is_none());
        assert!(facts["loan"].get("termMonths").is_none());
        assert!(facts["underwriting"].get("path").is_none());
        assert_eq!(implicit.loan_type.as_deref(), Some("conventional"));
        assert_eq!(implicit.term_months, Some(360));
        assert_eq!(implicit.execution_path.as_deref(), Some("du"));
        assert_eq!(facts["loan"]["purpose"], "rateTermRefi");
    }

    #[test]
    fn input_required_reason_becomes_required_input_only_when_fact_is_absent() {
        let reason =
            json!({"id":"input.required.loan.ltv","message":"ltv required","source":"base"});
        let missing = json!({"loan": {}});
        let present = json!({"loan": {"ltv": 80}});
        assert_eq!(
            missing_input_path(&reason, &missing),
            Some("loan.ltv".to_string())
        );
        assert_eq!(missing_input_path(&reason, &present), None);
    }

    #[test]
    fn explicit_missing_input_metadata_wins() {
        let reason = json!({
            "id":"ratio.max",
            "message":"ratio required",
            "source":"base",
            "missingInput":"loan.totalDti"
        });
        let ctx = json!({"loan": {}});
        assert_eq!(
            missing_input_path(&reason, &ctx),
            Some("loan.totalDti".to_string())
        );
    }

    #[test]
    fn conditional_partition_preserves_hard_failures() {
        let reasons = vec![
            json!({"id":"input.required.loan.ltv","message":"ltv required","source":"base"}),
            json!({"id":"dti.max","message":"dti too high","source":"base"}),
        ];
        let (hard, required) = partition_missing_inputs(reasons, &json!({"loan": {}}));
        assert_eq!(hard.len(), 1);
        assert_eq!(required.len(), 1);
        assert_eq!(required[0]["path"], "loan.ltv");
    }

    fn rank(
        status: SearchOutcomeStatus,
        pricing_state: u8,
        price: Option<f64>,
        required_inputs: usize,
        key: &str,
    ) -> ExecutionRank {
        ExecutionRank {
            status,
            pricing_state,
            price,
            required_inputs,
            key: key.to_string(),
        }
    }

    #[test]
    fn best_execution_rank_orders_status_before_price() {
        let eligible = rank(SearchOutcomeStatus::Eligible, 0, Some(98.0), 0, "z-row");
        let conditional = rank(SearchOutcomeStatus::Conditional, 0, Some(101.0), 0, "a-row");
        assert_eq!(
            compare_execution_ranks(&eligible, &conditional),
            Ordering::Less
        );
    }

    #[test]
    fn best_execution_rank_orders_price_then_required_inputs_then_key() {
        let higher_price = rank(SearchOutcomeStatus::Eligible, 0, Some(99.25), 4, "z-row");
        let lower_price = rank(SearchOutcomeStatus::Eligible, 0, Some(99.0), 0, "a-row");
        assert_eq!(
            compare_execution_ranks(&higher_price, &lower_price),
            Ordering::Less
        );

        let fewer_inputs = rank(SearchOutcomeStatus::Conditional, 0, Some(99.25), 1, "z-row");
        let more_inputs = rank(SearchOutcomeStatus::Conditional, 0, Some(99.25), 2, "a-row");
        assert_eq!(
            compare_execution_ranks(&fewer_inputs, &more_inputs),
            Ordering::Less
        );

        let key_a = rank(SearchOutcomeStatus::Eligible, 0, Some(99.25), 0, "A-row");
        let key_z = rank(SearchOutcomeStatus::Eligible, 0, Some(99.25), 0, "z-row");
        assert_eq!(compare_execution_ranks(&key_a, &key_z), Ordering::Less);
        assert_eq!(compare_execution_ranks(&key_z, &key_a), Ordering::Greater);
    }

    #[test]
    fn best_execution_rank_prefers_priceable_rows_before_price_comparison() {
        let priced = rank(SearchOutcomeStatus::Eligible, 0, Some(98.0), 0, "z-row");
        let unpriced = rank(SearchOutcomeStatus::Eligible, 1, None, 0, "a-row");
        assert_eq!(compare_execution_ranks(&priced, &unpriced), Ordering::Less);
    }
}
