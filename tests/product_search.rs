//! MPE-413 golden API tests for versioned multi-agency product search.
//! These run against the seeded catalog: the acceptance surface is that one
//! request can fan out across agency, amortization, term, and execution lane
//! without scalar loan dimensions being smuggled through as common facts.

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

fn common_refinance() -> Value {
    json!({
        "loan": {
            "purpose": "rateTermRefi",
            "amount": 450000,
            "ltv": 80.0,
            "cltv": 80.0,
            "hcltv": 80.0,
            "tltv": 80.0,
            "totalDti": 36.0,
            "units": 1
        },
        "property": {
            "type": "sfr",
            "occupancy": "primary",
            "state": "TX",
            "ruralEligible": false
        },
        "borrower": {
            "creditScore": 740,
            "minimumDecisionCreditScore": 740,
            "amiRatio": 105,
            "reservesMonths": 6
        },
        "existingLoan": {
            "agency": "fnma",
            "type": "conventional",
            "monthsSeasoned": 24,
            "paymentHistory": {"current": true, "latePayments12Months": 0}
        },
        "transaction": {
            "refinanceBenefit": {
                "rateReductionPercent": 0.75,
                "paymentReductionAmount": 150.0
            }
        },
        "scenario": {"lockTermDays": 30}
    })
}

fn search_request(common_facts: Value) -> Value {
    json!({
        "version": 1,
        "mode": "strict",
        "commonFacts": common_facts,
        "underwriting": {
            "byPath": {
                "du": {"ausRecommendation": "approveEligible"},
                "lpa": {"ausRecommendation": "accept"}
            }
        },
        "asOf": "draft",
        "includeIneligible": true
    })
}

fn outcome<'a>(report: &'a Value, key: &str) -> Option<&'a Value> {
    report["results"]
        .as_array()?
        .iter()
        .find(|row| row["key"] == key)
}

fn result_keys(report: &Value) -> Vec<&str> {
    report["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| row["key"].as_str())
        .collect()
}

#[tokio::test]
async fn wide_open_refinance_search_spans_agencies_and_execution_paths() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let report = post(
        &app,
        "/api/evaluate/product-search",
        search_request(common_refinance()),
    )
    .await;

    assert_eq!(report["version"], 1);
    assert_eq!(report["mode"], "strict");
    for key in [
        "FNMA30:du",
        "FHLMC30:lpa",
        "FHA30:manual",
        "VA30:manual",
        "USDA30:manual",
        "JUMBO30:manual",
    ] {
        assert!(
            outcome(&report, key).is_some(),
            "{key} missing from results: {}",
            result_keys(&report).join(",")
        );
    }

    assert_eq!(
        outcome(&report, "FNMA30:du").unwrap()["dimensions"]["executionPath"],
        "du"
    );
    assert_eq!(
        outcome(&report, "FHLMC30:lpa").unwrap()["dimensions"]["executionPath"],
        "lpa"
    );
    assert_eq!(
        outcome(&report, "FNMA30:du").unwrap()["executionContext"]["underwriting"]
            ["ausRecommendation"],
        "approveEligible"
    );
    assert_eq!(
        outcome(&report, "FHLMC30:lpa").unwrap()["executionContext"]["underwriting"]
            ["ausRecommendation"],
        "accept"
    );
    assert_eq!(
        outcome(&report, "FHA30:manual").unwrap()["executionContext"]["loan"]["type"],
        "fha"
    );
    assert_eq!(
        outcome(&report, "USDA30:manual").unwrap()["executionContext"]["loan"]["type"],
        "usda"
    );

    for agency in [
        "fnma",
        "fhlmc",
        "gnma-fha",
        "gnma-va",
        "gnma-usda",
        "non-agency",
    ] {
        assert!(
            report["groups"]["byAgency"].get(agency).is_some(),
            "missing agency group {agency}: {}",
            report["groups"]["byAgency"]
        );
    }
    assert!(report["groups"]["byExecutionPath"]["du"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FNMA30:du"));
    assert!(report["groups"]["byExecutionPath"]["lpa"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FHLMC30:lpa"));

    assert_eq!(
        outcome(&report, "FNMA30:du").unwrap()["status"],
        "eligible",
        "FNMA DU baseline should pass the complete conforming scenario: {}",
        outcome(&report, "FNMA30:du").unwrap()
    );
    assert_eq!(
        outcome(&report, "FHLMC30:lpa").unwrap()["status"],
        "eligible",
        "FHLMC LPA baseline should pass the complete conforming scenario: {}",
        outcome(&report, "FHLMC30:lpa").unwrap()
    );
}

#[tokio::test]
async fn fixed_and_arm_candidates_appear_together_with_product_derived_dimensions() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut request = search_request(common_refinance());
    request["constraints"] = json!({"products": ["FNMA30", "FNMA5ARM"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let fixed = outcome(&report, "FNMA30:du").expect("FNMA30 DU row");
    let arm = outcome(&report, "FNMA5ARM:du").expect("FNMA5ARM DU row");
    assert_eq!(fixed["dimensions"]["amortization"], "fixed");
    assert_eq!(fixed["dimensions"]["termMonths"], 360);
    assert_eq!(arm["dimensions"]["amortization"], "arm");
    assert_eq!(arm["dimensions"]["armInitialFixedMonths"], 60);
    assert_eq!(
        arm["executionContext"]["loan"]["arm"]["initialFixedMonths"],
        60
    );
    assert!(fixed["executionContext"]["loan"].get("arm").is_none());

    assert!(report["groups"]["byAmortization"]["fixed"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FNMA30:du"));
    assert!(report["groups"]["byAmortization"]["arm"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FNMA5ARM:du"));
    assert!(report["groups"]["byTerm"]["360"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FNMA30:du"));
}

#[tokio::test]
async fn legacy_product_scalars_become_constraints_not_catalog_wide_facts() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"]["type"] = json!("conventional");
    facts["loan"]["amortization"] = json!("fixed");
    facts["loan"]["termMonths"] = json!(360);
    facts["underwriting"] = json!({"path": "du"});
    let report = post(&app, "/api/evaluate/product-search", search_request(facts)).await;

    assert_eq!(
        report["appliedConstraints"]["selectedLoan"]["loanType"],
        "conventional"
    );
    assert_eq!(
        report["appliedConstraints"]["selectedLoan"]["executionPath"],
        "du"
    );
    assert!(outcome(&report, "FNMA30:du").is_some());
    assert!(
        outcome(&report, "FHLMC30:lpa").is_none(),
        "scalar loan.type/underwriting.path must filter rather than rewrite FHLMC context"
    );
    assert!(
        outcome(&report, "FHA30:manual").is_none(),
        "scalar conventional type must filter government products"
    );
}

#[tokio::test]
async fn strict_and_conditional_modes_classify_missing_inputs() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"].as_object_mut().unwrap().remove("ltv");
    facts["loan"].as_object_mut().unwrap().remove("cltv");
    facts["loan"].as_object_mut().unwrap().remove("hcltv");
    facts["loan"].as_object_mut().unwrap().remove("tltv");

    let mut strict = search_request(facts.clone());
    strict["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let strict_report = post(&app, "/api/evaluate/product-search", strict).await;
    let strict_row = outcome(&strict_report, "FNMA30:du").expect("strict FNMA row");
    assert_eq!(strict_row["status"], "ineligible");
    assert!(strict_row["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["path"] == "loan.ltv"));

    let mut conditional = search_request(facts);
    conditional["mode"] = json!("conditional");
    conditional["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let conditional_report = post(&app, "/api/evaluate/product-search", conditional).await;
    let conditional_row = outcome(&conditional_report, "FNMA30:du").expect("conditional FNMA row");
    assert_eq!(
        conditional_row["status"], "conditional",
        "missing LTV should be conditional rather than silently passing or hard-failing: {conditional_row}"
    );
    assert_eq!(conditional_row["reasons"], json!([]));
    assert!(conditional_row["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["path"] == "loan.ltv"));
}
