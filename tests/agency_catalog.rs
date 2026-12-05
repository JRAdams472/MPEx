//! MPE-364 golden scenarios for the seeded representative agency catalog.
//! These tests intentionally run against the real seed artifacts rather than
//! bespoke fixture rows: the catalog itself is the acceptance surface.

use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rules::snapshot::SnapshotStore;

async fn app_with_seed(pool: &PgPool) -> Router {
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

async fn post(app: &Router, uri: &str, body: Value) -> Value {
    let res = app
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
                .body(Body::from(serde_json::to_vec(&body).unwrap()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn loan(loan_type: &str, purpose: &str) -> Value {
    json!({
        "loan": {"purpose": purpose, "type": loan_type, "amount": 350000,
                 "termMonths": 360, "amortization": "fixed", "ltv": 96.0, "dti": 36, "units": 1},
        "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
        "borrower": {"creditScore": 700, "amiRatio": 75},
        "scenario": {"lockTermDays": 30}
    })
}

fn outcome<'a>(report: &'a Value, code: &str) -> Option<&'a Value> {
    ["eligible", "ineligible"].iter().find_map(|bucket| {
        report[*bucket]
            .as_array()?
            .iter()
            .find(|row| row["product"]["code"] == code)
    })
}

#[tokio::test]
async fn seeded_catalog_has_agency_dimension_and_overlay_catalog() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    mpex::seed::run(&pool, "seed").await.unwrap();

    let agency_products: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM products WHERE agency IN ('fnma','fhlmc','gnma-fha','gnma-va','gnma-usda')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        agency_products >= 19,
        "agency products seeded: {agency_products}"
    );

    for key in [
        "homeReady",
        "refiNow",
        "homeStyleRenovation",
        "homeStyleEnergy",
        "mhAdvantage",
        "homePossible",
        "homeOne",
        "refiPossible",
        "choiceRenovation",
        "choiceHome",
        "greenChoice",
        "fha203b",
        "fhaStreamline",
        "fha203k",
        "fha203h",
        "fha247248",
        "vaStandard",
        "vaIrrrl",
        "vaEem",
        "usda502",
        "usdaStreamline",
    ] {
        let spec: Value =
            sqlx::query_scalar("SELECT spec FROM programs WHERE key=$1 AND status='draft'")
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap();
        mpex::rules::program::ProgramSpec::parse(&spec, key).unwrap();
    }
}

#[tokio::test]
async fn homeready_and_homepossible_price_through_respective_agency_curves() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let report = post(
        &app,
        "/api/evaluate/pricing",
        json!({"loan": loan("conventional", "purchase"), "products": ["FNMA30", "FHLMC30"], "rate": 6.5, "asOf": "draft"}),
    )
    .await;

    let priced = report["priced"].as_array().unwrap();
    let fnma = priced
        .iter()
        .find(|p| p["product"]["code"] == "FNMA30")
        .unwrap();
    let fhlmc = priced
        .iter()
        .find(|p| p["product"]["code"] == "FHLMC30")
        .unwrap();
    assert!(fnma["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "homeReady"));
    assert!(!fnma["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "homePossible"));
    assert!(fhlmc["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "homePossible"));
    assert!(!fhlmc["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "homeReady"));

    let fnma_price = fnma["lines"][0]["price"].as_f64().unwrap();
    let fhlmc_price = fhlmc["lines"][0]["price"].as_f64().unwrap();
    // Sheet prices embed the 1.000 lender margin (MPE-399): par cells
    // price 99.0, so LLPAs layer on top of that — not of 100.
    assert_eq!(
        fnma_price, 99.0,
        "FNMA HomeReady waives modeled LLPAs without an extra credit: {fnma}"
    );
    assert_eq!(
        fhlmc_price, 99.0,
        "FHLMC HomePossible waives modeled LLPAs without the retired invented cap: {fhlmc}"
    );
    assert_eq!(
        fnma_price, fhlmc_price,
        "both affordability programs now use waiver provenance rather than fake negative caps"
    );
}

#[tokio::test]
async fn fha_streamline_suppresses_standard_fico_rule() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut l = loan("fha", "streamlineRefi");
    l["borrower"]["creditScore"] = json!(500);
    l["existingLoan"] = json!({"agency": "fha", "monthsSeasoned": 12});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": l, "asOf": "draft"}),
    )
    .await;
    let fha30 = outcome(&report, "FHA30").expect("FHA30 outcome");
    assert!(
        fha30["eligible"].as_bool().unwrap(),
        "streamline suppresses fico.min: {fha30}"
    );
    assert!(fha30["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "fhaStreamline"));
}

#[tokio::test]
async fn usda_arm_request_is_ineligible_because_no_arm_curve_exists() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut l = loan("usda", "purchase");
    l["loan"]["amortization"] = json!("arm");
    l["loan"]["arm"] = json!({"initialFixedMonths": 60});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": l, "asOf": "draft"}),
    )
    .await;
    let usda30 = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(!usda30["eligible"].as_bool().unwrap());
    assert!(usda30["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "amortization.mismatch"));
    let usda_arm_count: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM products WHERE agency='gnma-usda' AND amortization='arm' AND active",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(usda_arm_count, 0, "no USDA ARM curve is seeded");
}
