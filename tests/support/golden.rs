//! Data-driven golden-scenario harness for evaluation regression catalogs.
//!
//! The harness is intentionally generic: a JSON catalog declares PII-free
//! canonical loan inputs, the endpoint to call, and product-level outcome or
//! pricing assertions. It knows nothing about agency-, program-, or
//! tenant-specific rules, so future catalogs can reuse it without copying
//! rule logic into Rust.

use std::collections::{BTreeMap, HashSet};

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use tower::ServiceExt;

use mpex::auth::testkit;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoldenCatalog {
    pub version: u32,
    pub scenarios: Vec<GoldenScenario>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct GoldenScenario {
    pub id: String,
    #[serde(default)]
    pub description: Option<String>,
    pub endpoint: Endpoint,
    /// Canonical PII-free input context ({loan, borrower, property, scenario}).
    pub input: Value,
    /// Product filter used by pricing requests. Eligibility always evaluates
    /// the active catalog and assertions select the products of interest.
    #[serde(default)]
    pub products: Vec<String>,
    #[serde(default)]
    pub rate: Option<f64>,
    #[serde(default)]
    pub lock_term_days: Option<u32>,
    #[serde(default = "default_as_of")]
    pub as_of: String,
    pub expect: Expectation,
}

fn default_as_of() -> String {
    "draft".into()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Endpoint {
    Eligibility,
    Pricing,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Expectation {
    /// Eligibility assertions keyed by product code.
    #[serde(default)]
    pub outcomes: BTreeMap<String, EligibilityExpectation>,
    /// Pricing assertions keyed by product code.
    #[serde(default)]
    pub pricing: BTreeMap<String, PricingExpectation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutcomeBucket {
    Eligible,
    Ineligible,
}

impl OutcomeBucket {
    fn as_str(self) -> &'static str {
        match self {
            Self::Eligible => "eligible",
            Self::Ineligible => "ineligible",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PricingBucket {
    Priced,
    Unpriced,
}

impl PricingBucket {
    fn as_str(self) -> &'static str {
        match self {
            Self::Priced => "priced",
            Self::Unpriced => "unpriced",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EligibilityExpectation {
    #[serde(default)]
    pub bucket: Option<OutcomeBucket>,
    /// Exact ordered reason ids, when a catalog needs order-sensitive goldens.
    #[serde(default)]
    pub reason_ids_exact: Option<Vec<String>>,
    #[serde(default)]
    pub reason_ids_include: Vec<String>,
    #[serde(default)]
    pub reason_ids_exclude: Vec<String>,
    /// Expected source for a reason id, e.g. ltv.max -> program:homeReady.
    #[serde(default)]
    pub reason_sources: BTreeMap<String, String>,
    #[serde(default)]
    pub program_codes_include: Vec<String>,
    #[serde(default)]
    pub program_codes_exclude: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PricingExpectation {
    #[serde(default)]
    pub bucket: Option<PricingBucket>,
    #[serde(default)]
    pub line_count: Option<usize>,
    #[serde(default)]
    pub line: Option<PriceLineExpectation>,
    /// Adjustment entries that must appear in at least one pricing line.
    #[serde(default)]
    pub adjustments_include: Vec<AdjustmentExpectation>,
    /// Matrix keys that must not appear in any pricing line.
    #[serde(default)]
    pub adjustment_keys_absent: Vec<String>,
    #[serde(default)]
    pub program_codes_include: Vec<String>,
    #[serde(default)]
    pub program_codes_exclude: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PriceLineExpectation {
    #[serde(default)]
    pub rate: Option<f64>,
    #[serde(default)]
    pub lock_term_days: Option<u32>,
    #[serde(default)]
    pub base_price: Option<f64>,
    #[serde(default)]
    pub adjustment_total: Option<f64>,
    #[serde(default)]
    pub price: Option<f64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdjustmentExpectation {
    pub matrix: String,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub value: Option<f64>,
}

/// Parses and validates a golden catalog. This is deliberately strict: schema
/// errors, duplicate scenario ids, non-object inputs, wrong endpoint sections,
/// and obvious PII-bearing keys/values fail before any HTTP call is made.
pub fn parse_catalog(text: &str) -> Result<GoldenCatalog, String> {
    let catalog: GoldenCatalog =
        serde_json::from_str(text).map_err(|e| format!("invalid golden catalog JSON: {e}"))?;
    validate_catalog(&catalog)?;
    Ok(catalog)
}

pub fn validate_catalog(catalog: &GoldenCatalog) -> Result<(), String> {
    if catalog.version != 1 {
        return Err(format!("unsupported catalog version {}", catalog.version));
    }
    if catalog.scenarios.is_empty() {
        return Err("catalog must contain at least one scenario".into());
    }
    let mut ids = HashSet::new();
    for scenario in &catalog.scenarios {
        if scenario.id.trim().is_empty() {
            return Err("scenario ids must be non-empty".into());
        }
        if !ids.insert(scenario.id.as_str()) {
            return Err(format!("duplicate scenario id {:?}", scenario.id));
        }
        if scenario
            .description
            .as_deref()
            .is_some_and(|description| description.trim().is_empty())
        {
            return Err(format!(
                "{}: description must be non-empty when present",
                scenario.id
            ));
        }
        if scenario.as_of.trim().is_empty() {
            return Err(format!("{}: asOf must be non-empty", scenario.id));
        }
        if !scenario.input.is_object() {
            return Err(format!("{}: input must be a JSON object", scenario.id));
        }
        assert_no_pii(&scenario.input).map_err(|e| format!("{}: {e}", scenario.id))?;
        match scenario.endpoint {
            Endpoint::Eligibility => {
                if scenario.expect.outcomes.is_empty() {
                    return Err(format!(
                        "{}: eligibility scenarios need expect.outcomes",
                        scenario.id
                    ));
                }
                if !scenario.expect.pricing.is_empty() {
                    return Err(format!(
                        "{}: eligibility scenario cannot declare pricing expectations",
                        scenario.id
                    ));
                }
            }
            Endpoint::Pricing => {
                if scenario.products.is_empty() {
                    return Err(format!(
                        "{}: pricing scenarios need an explicit products filter",
                        scenario.id
                    ));
                }
                if scenario.expect.pricing.is_empty() {
                    return Err(format!(
                        "{}: pricing scenarios need expect.pricing",
                        scenario.id
                    ));
                }
                if !scenario.expect.outcomes.is_empty() {
                    return Err(format!(
                        "{}: pricing scenario cannot declare eligibility outcomes",
                        scenario.id
                    ));
                }
            }
        }
    }
    Ok(())
}

/// Rejects obvious personal-data keys and SSN-shaped strings in scenario
/// inputs. This complements the API's guard: fixture authors get a local,
/// data-driven failure before a catalog can persist prohibited data.
pub fn assert_no_pii(value: &Value) -> Result<(), String> {
    let mut errors = Vec::new();
    scan_no_pii(value, "$", &mut errors);
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn scan_no_pii(value: &Value, path: &str, errors: &mut Vec<String>) {
    const FORBIDDEN_KEY_FRAGMENTS: &[&str] = &[
        "ssn",
        "socialsecurity",
        "firstname",
        "lastname",
        "borrowername",
        "accountnumber",
        "loannumber",
        "email",
        "phone",
        "dateofbirth",
        "streetaddress",
        "address",
    ];
    match value {
        Value::Object(map) => {
            for (key, child) in map {
                let normalized: String = key
                    .chars()
                    .filter(|c| c.is_ascii_alphanumeric())
                    .flat_map(char::to_lowercase)
                    .collect();
                if FORBIDDEN_KEY_FRAGMENTS
                    .iter()
                    .any(|fragment| normalized.contains(fragment))
                {
                    errors.push(format!("{path}.{key}: prohibited personal-data key"));
                }
                scan_no_pii(child, &format!("{path}.{key}"), errors);
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                scan_no_pii(child, &format!("{path}[{index}]"), errors);
            }
        }
        Value::String(text) => {
            let ssn = Regex::new(r"\b\d{3}-\d{2}-\d{4}\b").expect("valid SSN regex");
            if ssn.is_match(text) {
                errors.push(format!("{path}: SSN-shaped value"));
            }
        }
        _ => {}
    }
}

/// POSTs one scenario to its declared endpoint and asserts the response.
pub async fn run_scenario(app: &Router, scenario: &GoldenScenario) -> Result<(), String> {
    match scenario.endpoint {
        Endpoint::Eligibility => {
            let request = json!({
                "loan": scenario.input.clone(),
                "asOf": scenario.as_of.clone(),
                "includeIneligible": true,
            });
            let report = post_json(app, "/api/evaluate/eligibility", request).await?;
            assert_eligibility_report(&report, scenario)
        }
        Endpoint::Pricing => {
            let mut request = json!({
                "loan": scenario.input.clone(),
                "products": scenario.products.clone(),
                "asOf": scenario.as_of.clone(),
            });
            if let Some(rate) = scenario.rate {
                request["rate"] = json!(rate);
            }
            if let Some(term) = scenario.lock_term_days {
                request["lockTermDays"] = json!(term);
            }
            let report = post_json(app, "/api/evaluate/pricing", request).await?;
            assert_pricing_report(&report, scenario)
        }
    }
}

async fn post_json(app: &Router, uri: &str, body: Value) -> Result<Value, String> {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(uri)
                .header("content-type", "application/json")
                .header(
                    "authorization",
                    format!("Bearer {}", testkit::admin_token()),
                )
                .body(Body::from(
                    serde_json::to_vec(&body).map_err(|e| format!("serialize request: {e}"))?,
                ))
                .map_err(|e| format!("build request: {e}"))?,
        )
        .await
        .map_err(|e| format!("router error: {e}"))?;
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX)
        .await
        .map_err(|e| format!("read response body: {e}"))?;
    let parsed: Value = serde_json::from_slice(&bytes).map_err(|e| {
        format!(
            "response was not JSON ({e}): {}",
            String::from_utf8_lossy(&bytes)
        )
    })?;
    if status != StatusCode::OK {
        return Err(format!("POST {uri} returned {status}: {parsed}"));
    }
    Ok(parsed)
}

fn find_outcome<'a>(report: &'a Value, product: &str) -> Option<(&'static str, &'a Value)> {
    for bucket in ["eligible", "ineligible"] {
        if let Some(row) = report
            .get(bucket)
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.get("product")
                        .and_then(|p| p.get("code"))
                        .and_then(Value::as_str)
                        == Some(product)
                })
            })
        {
            return Some((bucket, row));
        }
    }
    None
}

pub fn assert_eligibility_report(report: &Value, scenario: &GoldenScenario) -> Result<(), String> {
    for (product, expectation) in &scenario.expect.outcomes {
        let Some((actual_bucket, row)) = find_outcome(report, product) else {
            return Err(format!(
                "{}: product {product} missing from both eligibility buckets: {report}",
                scenario.id
            ));
        };
        if let Some(bucket) = expectation.bucket {
            if bucket.as_str() != actual_bucket {
                return Err(format!(
                    "{}: {product} expected bucket {} but was {actual_bucket}: {row}",
                    scenario.id,
                    bucket.as_str()
                ));
            }
        }

        let reasons = row
            .get("reasons")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ids: Vec<String> = reasons
            .iter()
            .filter_map(|r| r.get("id").and_then(Value::as_str).map(str::to_string))
            .collect();
        if let Some(exact) = &expectation.reason_ids_exact {
            if ids != *exact {
                return Err(format!(
                    "{}: {product} exact reason ids differ — expected {exact:?}, got {ids:?}: {row}",
                    scenario.id
                ));
            }
        }
        for id in &expectation.reason_ids_include {
            if !ids.iter().any(|actual| actual == id) {
                return Err(format!(
                    "{}: {product} missing reason id {id:?}; got {ids:?}: {row}",
                    scenario.id
                ));
            }
        }
        for id in &expectation.reason_ids_exclude {
            if ids.iter().any(|actual| actual == id) {
                return Err(format!(
                    "{}: {product} unexpectedly had reason id {id:?}: {row}",
                    scenario.id
                ));
            }
        }
        for (id, expected_source) in &expectation.reason_sources {
            let Some(reason) = reasons
                .iter()
                .find(|r| r.get("id").and_then(Value::as_str) == Some(id.as_str()))
            else {
                return Err(format!(
                    "{}: {product} missing reason {id:?} for source assertion: {row}",
                    scenario.id
                ));
            };
            let actual_source = reason
                .get("source")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if actual_source != expected_source {
                return Err(format!(
                    "{}: {product} reason {id:?} expected source {expected_source:?}, got {actual_source:?}: {row}",
                    scenario.id
                ));
            }
        }

        let program_codes = row
            .get("programs")
            .and_then(Value::as_array)
            .map(|programs| {
                programs
                    .iter()
                    .filter_map(|p| p.get("code").and_then(Value::as_str))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for code in &expectation.program_codes_include {
            if !program_codes.contains(&code.as_str()) {
                return Err(format!(
                    "{}: {product} missing attached program {code:?}; got {program_codes:?}: {row}",
                    scenario.id
                ));
            }
        }
        for code in &expectation.program_codes_exclude {
            if program_codes.contains(&code.as_str()) {
                return Err(format!(
                    "{}: {product} unexpectedly attached program {code:?}: {row}",
                    scenario.id
                ));
            }
        }
    }
    Ok(())
}

fn find_pricing_product<'a>(report: &'a Value, product: &str) -> Option<(&'static str, &'a Value)> {
    for bucket in ["priced", "unpriced"] {
        if let Some(row) = report
            .get(bucket)
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter().find(|row| {
                    row.get("product")
                        .and_then(|p| p.get("code"))
                        .and_then(Value::as_str)
                        == Some(product)
                })
            })
        {
            return Some((bucket, row));
        }
    }
    None
}

fn close_enough(actual: Option<f64>, expected: f64) -> bool {
    actual.is_some_and(|value| (value - expected).abs() < 1e-9)
}

fn assert_number(
    scenario_id: &str,
    product: &str,
    field: &str,
    actual: Option<f64>,
    expected: f64,
    row: &Value,
) -> Result<(), String> {
    if close_enough(actual, expected) {
        Ok(())
    } else {
        Err(format!(
            "{scenario_id}: {product} expected {field} {expected}, got {actual:?}: {row}"
        ))
    }
}

pub fn assert_pricing_report(report: &Value, scenario: &GoldenScenario) -> Result<(), String> {
    for (product, expectation) in &scenario.expect.pricing {
        let Some((actual_bucket, row)) = find_pricing_product(report, product) else {
            return Err(format!(
                "{}: product {product} missing from both pricing buckets: {report}",
                scenario.id
            ));
        };
        if let Some(bucket) = expectation.bucket {
            if bucket.as_str() != actual_bucket {
                return Err(format!(
                    "{}: {product} expected bucket {} but was {actual_bucket}: {row}",
                    scenario.id,
                    bucket.as_str()
                ));
            }
        }

        let program_codes = row
            .get("programs")
            .and_then(Value::as_array)
            .map(|programs| {
                programs
                    .iter()
                    .filter_map(|p| p.get("code").and_then(Value::as_str))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        for code in &expectation.program_codes_include {
            if !program_codes.contains(&code.as_str()) {
                return Err(format!(
                    "{}: {product} missing attached program {code:?}; got {program_codes:?}: {row}",
                    scenario.id
                ));
            }
        }
        for code in &expectation.program_codes_exclude {
            if program_codes.contains(&code.as_str()) {
                return Err(format!(
                    "{}: {product} unexpectedly attached program {code:?}: {row}",
                    scenario.id
                ));
            }
        }

        if actual_bucket == "unpriced" {
            // Bucket and program assertions are meaningful for unpriced rows;
            // line/adjustment assertions are not applicable.
            continue;
        }

        let lines = row
            .get("lines")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(count) = expectation.line_count {
            if lines.len() != count {
                return Err(format!(
                    "{}: {product} expected {count} pricing lines, got {}: {row}",
                    scenario.id,
                    lines.len()
                ));
            }
        }
        if let Some(line_expectation) = &expectation.line {
            let selected = if let Some(rate) = line_expectation.rate {
                lines
                    .iter()
                    .find(|line| close_enough(line.get("rate").and_then(Value::as_f64), rate))
            } else {
                lines.first()
            };
            let Some(line) = selected else {
                return Err(format!(
                    "{}: {product} no pricing line matched expectation: {row}",
                    scenario.id
                ));
            };
            if let Some(rate) = line_expectation.rate {
                assert_number(
                    &scenario.id,
                    product,
                    "rate",
                    line.get("rate").and_then(Value::as_f64),
                    rate,
                    row,
                )?;
            }
            if let Some(term) = line_expectation.lock_term_days {
                let actual = line.get("lockTermDays").and_then(Value::as_u64);
                if actual != Some(term as u64) {
                    return Err(format!(
                        "{}: {product} expected lockTermDays {term}, got {actual:?}: {row}",
                        scenario.id
                    ));
                }
            }
            for (field, expected) in [
                ("basePrice", line_expectation.base_price),
                ("adjustmentTotal", line_expectation.adjustment_total),
                ("price", line_expectation.price),
            ] {
                if let Some(expected) = expected {
                    assert_number(
                        &scenario.id,
                        product,
                        field,
                        line.get(field).and_then(Value::as_f64),
                        expected,
                        row,
                    )?;
                }
            }
        }

        let adjustments: Vec<&Value> = lines
            .iter()
            .flat_map(|line| {
                line.get("adjustments")
                    .and_then(Value::as_array)
                    .map(|rows| rows.iter().collect::<Vec<_>>())
                    .unwrap_or_default()
            })
            .collect();
        for expected in &expectation.adjustments_include {
            let candidates: Vec<&&Value> = adjustments
                .iter()
                .filter(|line| {
                    line.get("matrix").and_then(Value::as_str) == Some(expected.matrix.as_str())
                })
                .collect();
            let Some(adjustment) = candidates.first() else {
                return Err(format!(
                    "{}: {product} missing adjustment matrix {:?}: {row}",
                    scenario.id, expected.matrix
                ));
            };
            if let Some(status) = &expected.status {
                let actual = adjustment.get("status").and_then(Value::as_str);
                if actual != Some(status.as_str()) {
                    return Err(format!(
                        "{}: {product} matrix {:?} expected status {status:?}, got {actual:?}: {row}",
                        scenario.id, expected.matrix
                    ));
                }
            }
            if let Some(value) = expected.value {
                assert_number(
                    &scenario.id,
                    product,
                    "adjustment value",
                    adjustment.get("value").and_then(Value::as_f64),
                    value,
                    row,
                )?;
            }
        }
        for key in &expectation.adjustment_keys_absent {
            if adjustments
                .iter()
                .any(|line| line.get("matrix").and_then(Value::as_str) == Some(key.as_str()))
            {
                return Err(format!(
                    "{}: {product} unexpectedly included adjustment matrix {key:?}: {row}",
                    scenario.id
                ));
            }
        }
    }
    Ok(())
}

/// Test helper for assertion unit coverage: build a minimal eligibility report.
pub fn eligibility_fixture_for_test() -> Value {
    json!({
        "revision": "draft",
        "eligible": [{
            "product": {"code": "PASS", "name": "Pass"},
            "eligible": true,
            "reasons": [],
            "programs": [{"code": "overlay", "name": "Overlay", "source": "manual"}]
        }],
        "ineligible": [{
            "product": {"code": "FAIL", "name": "Fail"},
            "eligible": false,
            "reasons": [{"id": "tenant.fico.min", "message": "fico", "source": "program:tenantAlphaStrictCredit"}],
            "programs": [{"code": "tenantAlphaStrictCredit", "name": "Tenant", "source": "manual"}]
        }],
        "programAttachments": [],
        "elapsedMs": 0.0
    })
}
