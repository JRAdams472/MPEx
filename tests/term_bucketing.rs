//! MPE-346 acceptance: products are term-bucket anchors, not exact-term
//! constraints. A 25-year conventional scenario is eligible for CONV30 and
//! prices off its 30-year base curve with the exact-term adjustment applied;
//! out-of-bucket terms still fail in the shared base decision.

use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rules::snapshot::SnapshotStore;

async fn app_with_seed(pool: &PgPool) -> axum::Router {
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

async fn call(app: &axum::Router, method: &str, uri: &str, body: Value) -> (StatusCode, Value) {
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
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
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

fn loan(term_months: u32, credit_score: u32) -> Value {
    json!({
        "loan": {"purpose": "rateTermRefi", "type": "conventional", "amount": 400000,
                 "termMonths": term_months, "amortization": "fixed", "ltv": 75.0,
                 "dti": 36, "totalDti": 36, "housingExpenseRatio": 24, "units": 1},
        "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
        "borrower": {"creditScore": credit_score},
        "scenario": {"lockTermDays": 30}
    })
}

fn outcome<'a>(report: &'a Value, bucket: &str, code: &str) -> &'a Value {
    report[bucket]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["product"]["code"] == json!(code))
        .unwrap_or_else(|| panic!("{code} missing from {bucket}: {report}"))
}

#[tokio::test]
async fn bucketed_terms_compose_and_price_off_the_anchor_curve() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping term bucketing acceptance test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // 300 months (25 years) is inside CONV30's 21-30yr bucket: no exact-term
    // rejection remains. It is outside CONV15's 10-15yr bucket.
    let (status, report) = call(
        &app,
        "POST",
        "/api/evaluate/eligibility",
        json!({"loan": loan(300, 740), "asOf": "draft"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "eligibility failed: {report}");
    let conv30 = outcome(&report, "eligible", "CONV30");
    assert_eq!(conv30["eligible"], json!(true));
    assert_eq!(conv30["reasons"], json!([]));
    let conv15 = outcome(&report, "ineligible", "CONV15");
    assert_eq!(conv15["reasons"][0]["id"], json!("term.bucket"));
    assert_eq!(conv15["reasons"][0]["source"], json!("base"));

    // 240 months (20 years) is below the conventional 21-30yr bucket edge and
    // still fails. FHA's per-group 16-30yr edge accepts the same term.
    let (status, report) = call(
        &app,
        "POST",
        "/api/evaluate/eligibility",
        json!({"loan": loan(240, 740), "asOf": "draft"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "eligibility failed: {report}");
    let conv30 = outcome(&report, "ineligible", "CONV30");
    assert_eq!(conv30["reasons"][0]["id"], json!("term.bucket"));

    let mut fha240 = loan(240, 740);
    fha240["loan"]["type"] = json!("fha");
    let (status, report) = call(
        &app,
        "POST",
        "/api/evaluate/eligibility",
        json!({"loan": fha240, "asOf": "draft"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "eligibility failed: {report}");
    let fha30 = outcome(&report, "eligible", "FHA30");
    assert_eq!(fha30["eligible"], json!(true));

    // Price the 25-year scenario off CONV30's 30-year curve. The matrix's
    // column keys on product.termMonths == 360, so an applied hit also proves
    // the pricing pipeline injects the bucket anchor into the rule context.
    let (status, body) = call(
        &app,
        "PUT",
        "/api/rate-sheets/CONV30",
        json!({
            "spec": {
                "rates": [6.5],
                "lockTerms": [30],
                "prices": {"6.5:30": 100.0}
            }
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rate sheet write failed: {body}");

    // FICO 600 misses the seeded ficoLtv cells, isolating the term adjustment.
    let (status, report) = call(
        &app,
        "POST",
        "/api/evaluate/pricing",
        json!({
            "loan": loan(300, 600),
            "products": ["CONV30"],
            "rate": 6.5,
            "lockTermDays": 30,
            "asOf": "draft"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pricing failed: {report}");
    let priced = report["priced"].as_array().unwrap();
    assert_eq!(priced.len(), 1, "CONV30 did not price: {report}");
    let line = &priced[0]["lines"][0];
    assert_eq!(line["basePrice"], json!(100.0));
    assert_eq!(line["adjustmentTotal"], json!(0.125), "waterfall: {line}");
    assert_eq!(line["price"], json!(100.125));
    let term = line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["matrix"] == json!("llpa.term.conv30"))
        .unwrap_or_else(|| panic!("term matrix missing from waterfall: {line}"));
    assert_eq!(term["status"], json!("applied"));
    assert_eq!(term["priority"], json!(25));
    assert_eq!(term["value"], json!(0.125));
    assert_eq!(term["adjustments"], json!([0.125]));
}
