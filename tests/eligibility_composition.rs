//! MPE-343 golden-file regression: the composition restructure (shared base
//! decisions + thin per-product decisions, merged in the pipeline) must
//! produce verdicts identical to the pre-restructure monolithic per-product
//! tables. Expectations below are hand-derived from the pre-restructure seed
//! rules — same reason ids, same order — plus the new correct provenance
//! (shared rules emit source 'base', product rules 'product').
//!
//! Gated on DATABASE_URL like every integration test; CI runs it against a
//! fresh postgres where the seed applies cleanly.

use serde_json::{json, Value};
use sqlx::PgPool;
use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::Request;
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

async fn eval_eligibility_request(
    app: &axum::Router,
    loan: Value,
    include_ineligible: Option<bool>,
) -> Value {
    let mut body = json!({ "loan": loan, "asOf": "draft" });
    if let Some(include) = include_ineligible {
        body["includeIneligible"] = json!(include);
    }
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/evaluate/eligibility")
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
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

async fn eval_eligibility(app: &axum::Router, loan: Value) -> Value {
    eval_eligibility_request(app, loan, None).await
}

/// product -> (eligible, ordered reason ids, ordered reason sources)
fn verdicts(report: &Value) -> Vec<(String, bool, Vec<String>, Vec<String>)> {
    let mut out = Vec::new();
    for bucket in ["eligible", "ineligible"] {
        for row in report[bucket].as_array().unwrap() {
            let reasons = row["reasons"].as_array().unwrap();
            out.push((
                row["product"]["code"].as_str().unwrap().to_string(),
                row["eligible"].as_bool().unwrap(),
                reasons
                    .iter()
                    .map(|r| r["id"].as_str().unwrap_or("?").to_string())
                    .collect(),
                reasons
                    .iter()
                    .map(|r| r["source"].as_str().unwrap_or("?").to_string())
                    .collect(),
            ));
        }
    }
    out
}

fn verdict<'a>(
    all: &'a [(String, bool, Vec<String>, Vec<String>)],
    code: &str,
) -> &'a (String, bool, Vec<String>, Vec<String>) {
    all.iter()
        .find(|v| v.0 == code)
        .unwrap_or_else(|| panic!("{code} missing from report: {all:?}"))
}

fn loan(overrides: Value) -> Value {
    let mut base = json!({
        "loan": {"purpose": "purchase", "type": "conventional", "amount": 450000,
                 "termMonths": 360, "amortization": "fixed", "ltv": 80.0, "dti": 36, "totalDti": 36, "housingExpenseRatio": 24, "units": 1},
        "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
        "borrower": {"creditScore": 740},
        "scenario": {"lockTermDays": 30}
    });
    for (section, fields) in overrides.as_object().unwrap() {
        for (k, v) in fields.as_object().unwrap() {
            base[section][k] = v.clone();
        }
    }
    base
}

#[tokio::test]
async fn include_ineligible_controls_bucket_and_true_keeps_all_reasons() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset - skipping includeIneligible test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let scenario = loan(json!({
        "loan": {"ltv": 98.0, "units": 5, "termMonths": 300},
        "borrower": {"creditScore": 600}
    }));

    let included = eval_eligibility_request(&app, scenario.clone(), Some(true)).await;
    let ineligible = included["ineligible"].as_array().unwrap();
    assert!(
        !ineligible.is_empty(),
        "true must include ineligible products"
    );
    let conv30 = ineligible
        .iter()
        .find(|p| p["product"]["code"] == "CONV30")
        .unwrap_or_else(|| panic!("CONV30 missing: {included}"));
    let ids: Vec<_> = conv30["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["ltv.max", "fico.min", "units.max"]);

    // Omitted preserves the legacy response shape: the ineligible bucket was
    // always present before the explicit control existed.
    let legacy = eval_eligibility_request(&app, scenario.clone(), None).await;
    assert!(!legacy["ineligible"].as_array().unwrap().is_empty());

    let suppressed = eval_eligibility_request(&app, scenario, Some(false)).await;
    assert!(suppressed["eligible"].is_array());
    assert_eq!(suppressed["ineligible"], json!([]));
}

#[tokio::test]
async fn golden_verdicts_survive_composition() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping golden composition test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Scenario A — clean conventional purchase, fixed 30y.
    let report = eval_eligibility(
        &app,
        loan(json!({"loan": {}, "property": {}, "borrower": {}, "scenario": {}})),
    )
    .await;
    let v = verdicts(&report);
    assert!(verdict(&v, "CONV30").1, "CONV30 eligible");
    // MPE-346: term membership moved into the shared base decision as a
    // bucket rule keyed by the product anchor (360 = 21-30yr, 180 = 10-15yr).
    assert_eq!(verdict(&v, "CONV15").2, vec!["term.bucket"]);
    assert_eq!(verdict(&v, "CONV15").3, vec!["base"]);
    // arm.initialFixedMonths is absent on a fixed-rate loan and `null != 84`
    // fails — identical to the pre-restructure monolith, where the same row
    // collected for scenario-A-shaped loans.
    assert_eq!(
        verdict(&v, "CONV75ARM").2,
        vec!["amortization.mismatch", "arm.fixedMonths"]
    );
    assert_eq!(verdict(&v, "CONV75ARM").3, vec!["base", "product"]);
    assert_eq!(verdict(&v, "FHA30").2, vec!["loantype.mismatch"]);
    assert_eq!(verdict(&v, "FHA30").3, vec!["base"]);
    // JUMBO30: type mismatch AND amount under the conforming floor both
    // collect (multi-reason behavior is pre-restructure — preserved).
    assert_eq!(
        verdict(&v, "JUMBO30").2,
        vec!["loanType.mismatch", "amount.conformingMin"]
    );
    assert_eq!(verdict(&v, "JUMBO30").3, vec!["base", "base"]);

    // Scenario B — multi-fail conventional: ltv 98, fico 600, units 5,
    // term 300. MPE-346: 300 months is inside CONV30's 21-30yr bucket, so
    // the exact-term rejection is gone; CONV15 still fails its 10-15yr bucket.
    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"ltv": 98.0, "units": 5, "termMonths": 300},
            "borrower": {"creditScore": 600}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert_eq!(
        verdict(&v, "CONV30").2,
        vec!["ltv.max", "fico.min", "units.max"]
    );
    assert_eq!(verdict(&v, "CONV30").3, vec!["base", "base", "base"]);
    assert_eq!(
        verdict(&v, "CONV15").2,
        vec!["ltv.max", "fico.min", "units.max", "term.bucket"]
    );
    assert_eq!(
        verdict(&v, "CONV15").3,
        vec!["base", "base", "base", "base"]
    );

    // Scenario C — ARM loan, correct fixed period: CONV75ARM eligible.
    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"amortization": "arm", "ltv": 90.0, "arm": {"initialFixedMonths": 84}},
            "borrower": {"creditScore": 700}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert!(verdict(&v, "CONV75ARM").1, "CONV75ARM eligible");
    assert_eq!(verdict(&v, "CONV30").2, vec!["amortization.mismatch"]);
    assert_eq!(verdict(&v, "CONV30").3, vec!["base"]);

    // Scenario D — clean FHA loan: FHA30 eligible, conventional mismatches.
    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"type": "fha", "ltv": 96.0},
            "borrower": {"creditScore": 600}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert!(verdict(&v, "FHA30").1, "FHA30 eligible");
    // FICO 600 passes FHA's 580 floor but fails conventional's 620 — the
    // monolith collected both rows identically. MPE-345: the conventional
    // base cap tightened 97 -> 95 (standard conventional fixed caps at 95%
    // in the real world; 97% is program territory — HomeReady relaxes it),
    // so a 96% LTV now also fails ltv.max against conventional products.
    assert_eq!(
        verdict(&v, "CONV30").2,
        vec!["loanType.mismatch", "ltv.max", "fico.min"]
    );
    assert_eq!(verdict(&v, "CONV30").3, vec!["base", "base", "base"]);

    // Scenario E — FHA non-primary occupancy fails the occupancy rule.
    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"type": "fha", "ltv": 96.0},
            "property": {"occupancy": "investment"},
            "borrower": {"creditScore": 600}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert_eq!(verdict(&v, "FHA30").2, vec!["occupancy.primary"]);
    assert_eq!(verdict(&v, "FHA30").3, vec!["base"]);

    // Scenario F — jumbo over the conforming floor: eligible.
    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"type": "jumbo", "amount": 900000, "ltv": 75.0},
            "borrower": {"creditScore": 720}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert!(verdict(&v, "JUMBO30").1, "JUMBO30 eligible");

    // Scenario G — jumbo amount under the floor: conformingMin only.
    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"type": "jumbo", "amount": 500000, "ltv": 75.0},
            "borrower": {"creditScore": 720}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert_eq!(verdict(&v, "JUMBO30").2, vec!["amount.conformingMin"]);
}

/// Thin-or-absent composition: FHA15/VA30 previously had NO product decision
/// (error.decision). The restructure covers them through the fha/va bases;
/// after MPE-346 their term membership comes from base bucket rules rather
/// than per-product exact-term decisions.
#[tokio::test]
async fn previously_undecided_products_now_compose() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping composition coverage test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"type": "fha", "termMonths": 180, "ltv": 90.0},
            "borrower": {"creditScore": 600}
        })),
    )
    .await;
    let v = verdicts(&report);
    assert!(verdict(&v, "FHA15").1, "FHA15 eligible at 180mo");
    assert_eq!(verdict(&v, "FHA30").2, vec!["term.bucket"]);
    assert_eq!(verdict(&v, "FHA30").3, vec!["base"]);

    let report = eval_eligibility(
        &app,
        loan(json!({
            "loan": {"type": "va", "purpose": "purchase", "amount": 300000, "baseAmount": 300000, "termMonths": 360, "ltv": 95.0, "totalDti": 36.0, "residualIncome": 1500.0},
            "property": {"occupancy": "primary", "state": "TX"},
            "borrower": {"creditScore": 640, "householdSize": 4, "va": {"coeStatus": "confirmed", "entitlementAmount": 36000, "entitlementUsed": 0, "fundingFeeExempt": false, "fundingFeeFirstUse": true}},
            "transaction": {"downPaymentPercent": 5.0, "vaFundingFeeFinanced": true}
        })),
    )
    .await;
    let v = verdicts(&report);
    // Migration 0016 backfills VA30's eligibility_base — migration 0009
    // pre-inserted the product before bases existed, and seeds do not update
    // existing product rows. This assertion exercises the compose path rather
    // than a product decision.
    assert!(
        verdict(&v, "VA30").1,
        "VA30 eligible: {:?}",
        verdict(&v, "VA30")
    );
}

/// Composition provenance: with traces requested the merged outcome nests
/// per-layer traces under {base, product}.
#[tokio::test]
async fn composed_trace_nests_layers() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping trace composition test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/evaluate/eligibility")
                .header("content-type", "application/json")
                .header(
                    "authorization",
                    format!("Bearer {}", testkit::admin_token()),
                )
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "loan": loan(json!({"loan": {}})),
                        "asOf": "draft",
                        "trace": true
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let report: Value = serde_json::from_slice(&bytes).unwrap();

    // CONV75ARM is the remaining seeded product with both layers: the fixed
    // products' exact-term decisions were removed when term buckets moved
    // into the shared bases (MPE-346).
    let conv75arm = report["ineligible"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["product"]["code"] == "CONV75ARM")
        .expect("CONV75ARM in report");
    let trace = &conv75arm["trace"];
    assert!(
        trace.get("base").is_some() && trace.get("product").is_some(),
        "composed trace nests both layers: {trace}"
    );
}
