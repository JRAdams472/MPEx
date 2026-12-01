//! MPE-381 tenant-customization regression harness tests.
//!
//! Pure catalog/schema/assertion tests run everywhere. The end-to-end seeded
//! catalog pass is intentionally gated on DATABASE_URL like the rest of the
//! integration suite and skips locally when no Postgres database is present.

mod support;

use std::sync::Arc;

use axum::Router;
use serde_json::json;
use sqlx::PgPool;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rules::snapshot::SnapshotStore;
use support::golden::{
    assert_eligibility_report, assert_no_pii, assert_pricing_report, eligibility_fixture_for_test,
    parse_catalog, run_scenario, GoldenScenario,
};

const TENANT_CATALOG: &str = include_str!("fixtures/tenant_golden_scenarios.json");

#[test]
fn tenant_catalog_is_valid_data_driven_input() {
    let catalog = parse_catalog(TENANT_CATALOG).expect("tenant catalog parses");
    assert_eq!(catalog.scenarios.len(), 9);
    assert!(catalog
        .scenarios
        .iter()
        .any(|s| s.endpoint == support::golden::Endpoint::Eligibility));
    assert!(catalog
        .scenarios
        .iter()
        .any(|s| s.endpoint == support::golden::Endpoint::Pricing));
}

#[test]
fn pii_scanner_rejects_nested_keys_and_ssn_values() {
    let key_case = json!({"borrower": {"firstName": "redacted"}});
    let err = assert_no_pii(&key_case).unwrap_err();
    assert!(err.contains("firstName"), "{err}");

    let value_case = json!({"loan": {"note": "test 123-45-6789 value"}});
    let err = assert_no_pii(&value_case).unwrap_err();
    assert!(err.contains("SSN-shaped"), "{err}");

    assert!(assert_no_pii(&json!({
        "loan": {"type": "conventional", "ltv": 90},
        "borrower": {"creditScore": 700}
    }))
    .is_ok());
}

#[test]
fn catalog_validation_rejects_malformed_or_mismatched_scenarios() {
    let empty = "{\"version\":1,\"scenarios\":[]}";
    assert!(parse_catalog(empty).unwrap_err().contains("at least one"));

    let missing_products = "{
      \"version\": 1,
      \"scenarios\": [{
        \"id\": \"bad\",
        \"endpoint\": \"pricing\",
        \"input\": {},
        \"expect\": {\"pricing\": {\"P\": {\"bucket\": \"priced\"}}}
      }]
    }";
    assert!(parse_catalog(missing_products)
        .unwrap_err()
        .contains("explicit products filter"));

    let unknown_field = "{
      \"version\": 1,
      \"scenarios\": [{
        \"id\": \"bad\",
        \"endpoint\": \"eligibility\",
        \"input\": {},
        \"expect\": {\"outcomes\": {\"P\": {\"bucket\": \"eligible\"}}},
        \"surprise\": true
      }]
    }";
    assert!(parse_catalog(unknown_field)
        .unwrap_err()
        .contains("invalid golden catalog JSON"));
}

fn eligibility_scenario(expect: serde_json::Value) -> GoldenScenario {
    serde_json::from_value(json!({
        "id": "assertion.test",
        "endpoint": "eligibility",
        "input": {},
        "expect": {"outcomes": {"FAIL": expect}}
    }))
    .unwrap()
}

#[test]
fn eligibility_assertions_check_bucket_reason_source_and_program() {
    let scenario = eligibility_scenario(json!({
        "bucket": "ineligible",
        "reasonIdsInclude": ["tenant.fico.min"],
        "reasonSources": {"tenant.fico.min": "program:tenantAlphaStrictCredit"},
        "programCodesInclude": ["tenantAlphaStrictCredit"]
    }));
    assert!(assert_eligibility_report(&eligibility_fixture_for_test(), &scenario).is_ok());

    let wrong_source = eligibility_scenario(json!({
        "bucket": "ineligible",
        "reasonSources": {"tenant.fico.min": "program:somebodyElse"}
    }));
    let err =
        assert_eligibility_report(&eligibility_fixture_for_test(), &wrong_source).unwrap_err();
    assert!(err.contains("expected source"), "{err}");

    let wrong_bucket = eligibility_scenario(json!({"bucket": "eligible"}));
    let err =
        assert_eligibility_report(&eligibility_fixture_for_test(), &wrong_bucket).unwrap_err();
    assert!(err.contains("expected bucket"), "{err}");
}

fn pricing_scenario(expect: serde_json::Value) -> GoldenScenario {
    serde_json::from_value(json!({
        "id": "pricing.assertion.test",
        "endpoint": "pricing",
        "input": {},
        "products": ["P"],
        "expect": {"pricing": {"P": expect}}
    }))
    .unwrap()
}

fn pricing_report_fixture() -> serde_json::Value {
    json!({
        "revision": "draft",
        "priced": [{
            "product": {"code": "P", "name": "P"},
            "rateSheet": "P",
            "programs": [{"code": "tenantAlphaPricingOverlay", "name": "Tenant", "source": "manual"}],
            "lines": [{
                "rate": 6.5,
                "lockTermDays": 30,
                "basePrice": 100.0,
                "adjustmentTotal": 0.375,
                "price": 100.375,
                "adjustments": [{
                    "matrix": "llpa.tenantAlpha.priceOverlay",
                    "priority": 65,
                    "status": "applied",
                    "value": 0.375,
                    "adjustments": [0.375]
                }]
            }]
        }],
        "unpriced": [],
        "elapsedMs": 0.0
    })
}

#[test]
fn pricing_assertions_check_lines_adjustments_and_programs() {
    let scenario = pricing_scenario(json!({
        "bucket": "priced",
        "lineCount": 1,
        "line": {"rate": 6.5, "lockTermDays": 30, "basePrice": 100.0, "price": 100.375},
        "adjustmentsInclude": [{
            "matrix": "llpa.tenantAlpha.priceOverlay",
            "status": "applied",
            "value": 0.375
        }],
        "programCodesInclude": ["tenantAlphaPricingOverlay"]
    }));
    assert!(assert_pricing_report(&pricing_report_fixture(), &scenario).is_ok());

    let absent = pricing_scenario(json!({
        "bucket": "priced",
        "adjustmentKeysAbsent": ["llpa.tenantAlpha.priceOverlay"]
    }));
    let err = assert_pricing_report(&pricing_report_fixture(), &absent).unwrap_err();
    assert!(err.contains("unexpectedly included"), "{err}");

    let wrong_value = pricing_scenario(json!({
        "adjustmentsInclude": [{
            "matrix": "llpa.tenantAlpha.priceOverlay",
            "value": 0.5
        }]
    }));
    let err = assert_pricing_report(&pricing_report_fixture(), &wrong_value).unwrap_err();
    assert!(err.contains("adjustment value"), "{err}");
}

async fn seeded_app(pool: &PgPool) -> Router {
    sqlx::migrate!("./migrations").run(pool).await.unwrap();
    mpex::seed::run(pool, "seed").await.unwrap();
    testkit::ensure_grants(pool).await;
    api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    })
}

#[tokio::test]
async fn tenant_golden_scenarios_regress_seeded_draft_catalog() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping tenant golden-scenario acceptance test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = seeded_app(&pool).await;
    let catalog = parse_catalog(TENANT_CATALOG).expect("tenant catalog parses");
    for scenario in &catalog.scenarios {
        if let Err(error) = run_scenario(&app, scenario).await {
            panic!("golden scenario {} failed:\n{error}", scenario.id);
        }
    }
}
