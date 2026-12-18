//! Versioned product artifact spec (MPE-450 phase 8).
//!
//! Products are immutable artifacts keyed `(key, status, env, published_at)`
//! like every other evaluation input. The spec JSONB is the byte-complete
//! product definition: identity, shape, execution binding, rate source,
//! margin, prevalidation metadata, catalog lane, and active disposition.
//!
//! Validation has two tiers matching the artifact lifecycle:
//! - **structural** ([`ProductSpec::parse`]) runs at draft-write time and at
//!   snapshot assembly — enums, ranges, slug shapes, prevalidation syntax.
//!   Snapshot assembly drops unparseable rows with a warning (same philosophy
//!   as matrices/programs), so an incomplete draft can never resolve.
//! - **referential** ([`validate_references`]) runs at publish time inside the
//!   publication transaction — eligibility base decision exists, investor
//!   exists, rate sheet key resolves, base product exists. Drafts may be
//!   saved with dangling references but can never become resolvable catalog
//!   state while they remain invalid.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{Postgres, Transaction};

use crate::rules::prevalidation::PrevalidationSpec;

pub const LOAN_TYPES: &[&str] = &["conventional", "fha", "va", "usda", "jumbo"];
pub const AMORTIZATIONS: &[&str] = &["fixed", "arm"];
pub const AGENCIES: &[&str] = &[
    "fnma",
    "fhlmc",
    "gnma-fha",
    "gnma-va",
    "gnma-usda",
    "non-agency",
];
pub const INTEREST_ONLY: &[&str] = &["none", "optional", "required"];
pub const CATALOG_LANES: &[&str] = &["live", "test"];

/// The full versioned product definition. Keys are camelCase — the same
/// keying the product-search request/response contract already uses, so
/// specs read naturally beside API payloads. Optional fields use serde
/// defaults so sparse drafts and legacy-shaped rows parse leniently; the
/// structural checks below own correctness.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductSpec {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_loan_type")]
    pub loan_type: String,
    #[serde(default = "default_amortization")]
    pub amortization: String,
    #[serde(default = "default_term_months")]
    pub term_months: i32,
    #[serde(default)]
    pub exact_term_months: Option<i32>,
    #[serde(default)]
    pub arm_initial_fixed_months: Option<i32>,
    #[serde(default = "default_interest_only")]
    pub interest_only: String,
    #[serde(default = "default_agency")]
    pub agency: String,
    #[serde(default)]
    pub investor: Option<String>,
    #[serde(default)]
    pub execution_paths: Vec<String>,
    #[serde(default = "default_product_family")]
    pub product_family: String,
    #[serde(default)]
    pub eligibility_base: Option<String>,
    #[serde(default)]
    pub rate_sheet_key: Option<String>,
    #[serde(default = "default_catalog_lane")]
    pub catalog_lane: String,
    #[serde(default = "default_active")]
    pub active: bool,
    #[serde(default)]
    pub prevalidation: Option<Value>,
    #[serde(default)]
    pub arm_index: Option<String>,
    #[serde(default)]
    pub arm_margin: Option<f64>,
    #[serde(default)]
    pub arm_cap_family: Option<String>,
    /// Rate source: imported index label, or derivation off a base product.
    #[serde(default)]
    pub mnd_label: Option<String>,
    #[serde(default)]
    pub base_product_code: Option<String>,
    #[serde(default)]
    pub rate_adjustment: f64,
    /// Lender margin override; None inherits the global default.
    #[serde(default)]
    pub margin: Option<f64>,
}

fn default_loan_type() -> String {
    "conventional".into()
}
fn default_amortization() -> String {
    "fixed".into()
}
fn default_term_months() -> i32 {
    360
}
fn default_interest_only() -> String {
    "none".into()
}
fn default_agency() -> String {
    "non-agency".into()
}
fn default_product_family() -> String {
    "unclassified".into()
}
fn default_catalog_lane() -> String {
    "live".into()
}
fn default_active() -> bool {
    true
}

impl ProductSpec {
    /// Deserialize + structurally validate. `owner` identifies the artifact in
    /// error messages (e.g. `product:FNMA30`). Returns field-level messages
    /// joined — callers that need per-field structure use
    /// [`ProductSpec::structural_errors`] directly.
    pub fn parse(value: &Value, owner: &str) -> Result<Self, String> {
        let spec: Self = serde_json::from_value(value.clone())
            .map_err(|e| format!("{owner}: spec is not a product definition: {e}"))?;
        let errors = spec.structural_errors();
        if errors.is_empty() {
            Ok(spec)
        } else {
            Err(errors
                .into_iter()
                .map(|(field, msg)| format!("{owner}: {field}: {msg}"))
                .collect::<Vec<_>>()
                .join("; "))
        }
    }

    /// Structural validation only — no database access. Field names are the
    /// camelCase keys clients supply, matching the 422 field-error contract.
    pub fn structural_errors(&self) -> Vec<(String, String)> {
        let mut errors: Vec<(String, String)> = Vec::new();
        let mut err = |field: &str, msg: String| errors.push((field.into(), msg));

        if self.name.trim().is_empty() {
            err("name", "must be non-empty".into());
        }
        if !LOAN_TYPES.contains(&self.loan_type.as_str()) {
            err(
                "loanType",
                format!("must be one of {LOAN_TYPES:?}, got {:?}", self.loan_type),
            );
        }
        if !AMORTIZATIONS.contains(&self.amortization.as_str()) {
            err(
                "amortization",
                format!(
                    "must be one of {AMORTIZATIONS:?}, got {:?}",
                    self.amortization
                ),
            );
        }
        if !(1..=600).contains(&self.term_months) {
            err(
                "termMonths",
                format!("must be 1-600, got {}", self.term_months),
            );
        }
        if let Some(exact) = self.exact_term_months {
            if !(1..=600).contains(&exact) {
                err("exactTermMonths", format!("must be 1-600, got {exact}"));
            }
        }
        if self.amortization == "arm" && self.arm_initial_fixed_months.is_none() {
            err(
                "armInitialFixedMonths",
                "is required when amortization is arm".into(),
            );
        }
        if let Some(fixed) = self.arm_initial_fixed_months {
            if fixed <= 0 {
                err(
                    "armInitialFixedMonths",
                    format!("must be positive, got {fixed}"),
                );
            }
        }
        if !INTEREST_ONLY.contains(&self.interest_only.as_str()) {
            err(
                "interestOnly",
                format!(
                    "must be one of {INTEREST_ONLY:?}, got {:?}",
                    self.interest_only
                ),
            );
        }
        if !AGENCIES.contains(&self.agency.as_str()) {
            err(
                "agency",
                format!("must be one of {AGENCIES:?}, got {:?}", self.agency),
            );
        }
        if self.product_family.trim().is_empty() {
            err("productFamily", "must be non-empty".into());
        }
        if !CATALOG_LANES.contains(&self.catalog_lane.as_str()) {
            err(
                "catalogLane",
                format!(
                    "must be one of {CATALOG_LANES:?}, got {:?}",
                    self.catalog_lane
                ),
            );
        }

        let mut seen_paths = std::collections::BTreeSet::new();
        for path in &self.execution_paths {
            let slug_ok = !path.is_empty()
                && path.len() <= 64
                && path
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
            if !slug_ok {
                err(
                    "executionPaths",
                    format!("path {path:?} must be a lowercase slug (a-z0-9-) of 1-64 chars"),
                );
                break;
            }
            if !seen_paths.insert(path.clone()) {
                err("executionPaths", format!("duplicate path {path:?}"));
                break;
            }
        }

        if let Some(spec) = &self.prevalidation {
            if let Err(msg) = PrevalidationSpec::parse(spec, "product:<spec>") {
                err("prevalidation", msg);
            }
        }

        if let Some(index) = &self.arm_index {
            if index.trim().is_empty() {
                err("armIndex", "must be non-empty when set".into());
            }
        }
        if let Some(margin) = self.arm_margin {
            if !margin.is_finite() || !(0.0..20.0).contains(&margin) {
                err(
                    "armMargin",
                    format!("must be finite and within [0, 20), got {margin}"),
                );
            }
        }
        if let Some(caps) = &self.arm_cap_family {
            if caps.trim().is_empty() {
                err("armCapFamily", "must be non-empty when set".into());
            }
        }
        if let Some(margin) = self.margin {
            if !margin.is_finite() || !(-20.0..20.0).contains(&margin) {
                err(
                    "margin",
                    format!("must be finite and within (-20, 20), got {margin}"),
                );
            }
        }
        if self.mnd_label.is_some() && self.base_product_code.is_some() {
            err(
                "mndLabel",
                "an index product cannot also derive from a base product".into(),
            );
        }
        errors
    }

    /// Serialize back to the canonical spec JSON shape stored in
    /// `product_versions.spec` — nulls stripped so byte identity is stable.
    pub fn to_spec_json(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or(Value::Null);
        if let Value::Object(map) = &mut value {
            map.retain(|_, v| !v.is_null());
        }
        value
    }
}

/// Publish-time referential validation, run inside the publication
/// transaction. Existence checks cover rows in ANY status in the dev lane:
/// the same publication stamps the referencing product and the referenced
/// draft artifact together, and dev-lane resolution fills gaps from drafts —
/// a reference that resolves in dev is valid. Returns field-level errors
/// keyed `<productCode>.<field>` so one failing product cannot hide another's
/// errors.
pub async fn validate_references(
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
    spec: &ProductSpec,
) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut errors = Vec::new();
    if let Some(investor) = &spec.investor {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM investors WHERE code = $1)")
                .bind(investor)
                .fetch_one(&mut **tx)
                .await?;
        if !exists {
            errors.push((
                format!("{key}.investor"),
                format!("unknown investor {investor:?}"),
            ));
        }
    }
    if let Some(base) = &spec.eligibility_base {
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM decisions WHERE key = $1 AND env = 'dev')",
        )
        .bind(base)
        .fetch_one(&mut **tx)
        .await?;
        if !exists {
            errors.push((
                format!("{key}.eligibilityBase"),
                format!("no decision artifact exists for key {base:?}"),
            ));
        }
    }
    if let Some(sheet) = &spec.rate_sheet_key {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rate_sheet_keys WHERE key = $1)")
                .bind(sheet)
                .fetch_one(&mut **tx)
                .await?;
        if !exists {
            errors.push((
                format!("{key}.rateSheetKey"),
                format!("no rate sheet key is registered for {sheet:?}"),
            ));
        }
    }
    if let Some(base) = &spec.base_product_code {
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM products WHERE code = $1)")
                .bind(base)
                .fetch_one(&mut **tx)
                .await?;
        if !exists {
            errors.push((
                format!("{key}.baseProductCode"),
                format!("unknown base product {base:?}"),
            ));
        }
    }
    Ok(errors)
}

/// Dev-lane working resolution SQL: latest published per key, with drafts
/// filling keys that have no published row. This is the exact resolution
/// `Snapshot` performs for `LatestPublished` in dev — duplicated here as a
/// constant because generation-plane callers (rate-index import, margin
/// resolution) read inside their own transactions where the cached snapshot
/// is not the right consistency boundary: generation must see the writes
/// already inside its own transaction.
pub const DEV_RESOLUTION_SQL: &str = "WITH pub AS (
       SELECT DISTINCT ON (key) key, spec, 0 AS prio FROM product_versions
       WHERE status = 'published' AND env = 'dev' ORDER BY key, published_at DESC
     ), drf AS (
       SELECT DISTINCT ON (key) key, spec, 1 AS prio FROM product_versions
       WHERE status = 'draft' AND env = 'dev'
       ORDER BY key, updated_at DESC
     )
     SELECT DISTINCT ON (key) key, spec FROM (
       SELECT * FROM pub UNION ALL SELECT * FROM drf
     ) t ORDER BY key, prio";

/// Resolve the dev-lane working catalog inside any executor/transaction.
/// Structurally invalid rows are skipped — they never resolve anywhere.
pub async fn resolve_dev_specs<'e, E>(ex: E) -> Result<Vec<(String, ProductSpec)>, sqlx::Error>
where
    E: sqlx::Executor<'e, Database = sqlx::Postgres>,
{
    let rows: Vec<(String, Value)> = sqlx::query_as(DEV_RESOLUTION_SQL).fetch_all(ex).await?;
    Ok(rows
        .into_iter()
        .filter_map(|(key, spec)| {
            ProductSpec::parse(&spec, &format!("product:{key}"))
                .ok()
                .map(|parsed| (key, parsed))
        })
        .collect())
}
