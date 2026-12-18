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

async fn post_raw(app: &Router, uri: &str, body: Value) -> (StatusCode, Value) {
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
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

async fn post(app: &Router, uri: &str, body: Value) -> Value {
    let (status, body) = post_raw(app, uri, body).await;
    assert_eq!(status, StatusCode::OK, "response body: {body}");
    body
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

fn search_request_v2(common_facts: Value) -> Value {
    let mut request = search_request(common_facts);
    request["version"] = json!(2);
    request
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
        "HVJ30:manual",
        "HVJ7ARM:manual",
        "HVJ30IO:manual",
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
    for row in report["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["dimensions"]["agency"] == "non-agency")
    {
        assert_eq!(
            row["dimensions"]["investor"], "harborview-financial",
            "realistic wide-open search must not emit an unowned non-agency execution: {row}"
        );
        assert_eq!(row["dimensions"]["investorContentClass"], "representative");
    }

    assert!(report["groups"]["byExecutionPath"]["lpa"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FHLMC30:lpa"));
    assert!(report["groups"]["byProductFamily"]["conforming"]
        .as_array()
        .unwrap()
        .iter()
        .any(|k| k == "FNMA30:du"));
    assert!(report["groups"]["byProgram"]["<none>"].is_array());
    assert!(report["groups"]["byStrictness"]["strict"]
        .as_array()
        .is_some_and(|keys| !keys.is_empty()));
    assert!(report["groups"]["byStatus"]["eligible"]
        .as_array()
        .is_some_and(|keys| !keys.is_empty()));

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
async fn v2_variant_expansion_reports_pre_overlay_sharing_instrumentation() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let report = post(
        &app,
        "/api/evaluate/product-search",
        search_request_v2(common_refinance()),
    )
    .await;

    let candidates = report["summary"]["candidatesEvaluated"].as_u64().unwrap();
    let invocations = report["summary"]["mainEvalInvocations"].as_u64().unwrap();
    let hits = report["summary"]["sharingHits"].as_u64().unwrap();
    let misses = report["summary"]["sharingMisses"].as_u64().unwrap();
    let unshared = report["summary"]["unsharedRows"].as_u64().unwrap();

    assert!(
        candidates >= 100,
        "wide-open v2 should expand the seeded catalog broadly; got {candidates}"
    );
    assert!(
        invocations < candidates / 2,
        "dependency-aware sharing should collapse a majority of variant rows: {invocations}/{candidates}"
    );
    assert_eq!(hits, candidates - invocations);
    assert_eq!(misses, invocations);
    assert_eq!(
        unshared, 0,
        "seeded input/expression/table/output artifacts should remain analyzable"
    );
}

#[tokio::test]
async fn inline_pricing_prices_exact_program_variant_contexts() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["borrower"]["amiRatio"] = json!(75);
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert!(
        report["pricingSummary"]["candidates"].as_u64().unwrap() >= 2,
        "baseline plus expanded variants should be priced: {report}"
    );
    assert_eq!(report["pricingSummary"]["unpriced"], 0);
    for key in ["FNMA30:du", "FNMA30:du@homeReady"] {
        let row = outcome(&report, key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(row["status"], "eligible");
        assert_eq!(row["pricing"]["status"], "priced", "{key} pricing: {row}");
        assert_eq!(row["pricing"]["variantKey"], key);
        assert_eq!(row["pricing"]["lines"][0]["rate"], 6.5);
        assert_eq!(row["pricing"]["lines"][0]["lockTermDays"], 30);
        assert!(row["pricing"]["lines"][0]["price"].is_number());
        if let Some(components) = row["pricing"]["lines"][0].get("costComponents") {
            assert!(components.is_array());
        }
    }

    let baseline = outcome(&report, "FNMA30:du").unwrap();
    let home_ready = outcome(&report, "FNMA30:du@homeReady").unwrap();
    assert!(home_ready["pricing"]["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|program| program["code"] == "homeReady"));
    assert_ne!(
        baseline["pricing"]["lines"][0]["price"], home_ready["pricing"]["lines"][0]["price"],
        "the homeReady variant must preserve waiver economics rather than copying baseline pricing"
    );
    assert!(home_ready["pricing"]["lines"][0]["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|adjustment| adjustment["suppressedBy"] == "program:homeReady"));
}

#[tokio::test]
async fn wide_open_conditional_search_returns_inline_pricing_without_request_reshaping() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut request = search_request_v2(common_refinance());
    request["mode"] = json!("conditional");
    request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let priceable: Vec<_> = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["status"] == "eligible" || row["status"] == "conditional")
        .collect();
    assert!(
        priceable.len() >= 4,
        "wide-open mixed-catalog search should expose several eligible/conditional variants"
    );
    assert_eq!(
        report["pricingSummary"]["candidates"].as_u64().unwrap() as usize,
        priceable.len()
    );
    for row in priceable {
        assert_eq!(
            row["pricing"]["status"], "priced",
            "{} must carry pricing assembled from its exact execution context: {row}",
            row["key"]
        );
        assert_eq!(row["pricing"]["variantKey"], row["key"]);
        assert_eq!(row["pricing"]["lines"][0]["rate"], 6.5);
    }
    assert!(report["results"].as_array().unwrap().iter().any(|row| {
        row["pricing"]["status"] == "priced" && row["dimensions"]["agency"] == "fnma"
    }));
    assert!(report["results"].as_array().unwrap().iter().any(|row| {
        row["pricing"]["status"] == "priced" && row["dimensions"]["agency"] == "fhlmc"
    }));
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

#[tokio::test]
async fn v2_failed_optional_homeready_variant_does_not_poison_fnma_baseline() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut request = search_request_v2(common_refinance());
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert_eq!(report["version"], 2);
    let baseline = outcome(&report, "FNMA30:du").expect("plain FNMA30 baseline variant");
    assert_eq!(
        baseline["status"], "eligible",
        "optional-program failure must leave the baseline outcome independent: {baseline}"
    );
    assert_eq!(baseline["variant"]["programSet"], json!([]));

    let home_ready =
        outcome(&report, "FNMA30:du@homeReady").expect("distinct HomeReady variant row");
    assert_eq!(home_ready["status"], "ineligible");
    assert_eq!(
        home_ready["variant"]["optionalPrograms"],
        json!(["homeReady"])
    );
    assert!(home_ready["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason["id"] == "ami.max"));

    let keys = result_keys(&report);
    assert_eq!(
        keys.iter().collect::<std::collections::BTreeSet<_>>().len(),
        keys.len(),
        "variant keys must be deduplicated and stable"
    );
    assert!(keys
        .iter()
        .filter(|key| key.contains('@'))
        .all(
            |key| !outcome(&report, key).unwrap()["variant"]["programSet"]
                .as_array()
                .unwrap()
                .is_empty()
        ));
}

#[tokio::test]
async fn v2_attached_homeready_variant_is_distinct_and_can_pass() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["borrower"]["amiRatio"] = json!(75);
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let baseline = outcome(&report, "FNMA30:du").expect("FNMA30 baseline row");
    let home_ready = outcome(&report, "FNMA30:du@homeReady").expect("HomeReady row");
    assert_eq!(baseline["status"], "eligible");
    assert_eq!(
        home_ready["status"], "eligible",
        "a complete HomeReady-conforming scenario should pass its variant: {home_ready}"
    );
    assert_ne!(baseline["key"], home_ready["key"]);
    assert!(home_ready["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|program| program["code"] == "homeReady" && program["source"] == "variant"));
    assert_eq!(
        home_ready["executionContext"]["variant"]["programSet"],
        json!(["homeReady"])
    );
}

#[tokio::test]
async fn v2_mandatory_high_balance_layers_across_every_variant() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"]["amount"] = json!(900000);
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert!(
        outcome(&report, "FNMA30:du").is_none(),
        "a high-balance loan may not produce an unlayered conforming baseline row"
    );
    let mandatory = outcome(&report, "FNMA30:du@fnmaHighBalance").unwrap_or_else(|| {
        panic!(
            "mandatory high-balance baseline variant missing from keys: {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        mandatory["variant"]["mandatoryPrograms"],
        json!(["fnmaHighBalance"])
    );
    assert!(mandatory["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|program| program["code"] == "fnmaHighBalance" && program["source"] == "mandatory"));

    let layered_home_ready = outcome(&report, "FNMA30:du@fnmaHighBalance+homeReady")
        .expect("HomeReady variant must also carry mandatory high-balance");
    assert_eq!(
        layered_home_ready["variant"]["programSet"],
        json!(["fnmaHighBalance", "homeReady"])
    );
    assert!(report["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["product"]["code"] == "FNMA30")
        .all(|row| row["variant"]["programSet"]
            .as_array()
            .unwrap()
            .iter()
            .any(|program| program == "fnmaHighBalance")));
}

#[tokio::test]
async fn v2_fnma_program_feature_golden_matrix() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut purchase = common_refinance();
    purchase["loan"]["purpose"] = json!("purchase");
    purchase["loan"]["ltv"] = json!(80.0);
    purchase["borrower"]["creditScore"] = json!(740);
    purchase["property"]["occupancy"] = json!("primary");
    let mut request = search_request_v2(purchase.clone());
    request["constraints"] = json!({"products": ["FNMA30", "FNMA5ARM"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(outcome(&report, "FNMA30:du").unwrap()["status"], "eligible");
    assert!(
        outcome(&report, "FNMA5ARM:du").is_some(),
        "wide-open search derives ARM product dimensions"
    );

    let mut cashout = purchase.clone();
    cashout["loan"]["purpose"] = json!("cashOutRefi");
    let mut request = search_request_v2(cashout);
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FNMA30:du").unwrap()["status"],
        "eligible",
        "80% primary cash-out remains inside the DU matrix"
    );

    let mut buydown = purchase.clone();
    buydown["transaction"] =
        json!({"temporaryBuydown": {"type": "3-2-1", "termMonths": 48, "fundingSource": "seller"}});
    let mut request = search_request_v2(buydown);
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let row = outcome(&report, "FNMA30:du@temporaryBuydown").expect("buydown variant");
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "buydown.term.max"));

    for (program, transaction, property) in [
        (
            "mhAdvantage",
            json!({}),
            json!({"type": "manufactured", "occupancy": "primary", "state": "TX"}),
        ),
        (
            "homeStyleRenovation",
            json!({"renovationCost": 50000}),
            json!({"type": "sfr", "occupancy": "primary", "state": "TX"}),
        ),
        (
            "homeStyleEnergy",
            json!({"energyImprovementCost": 10000}),
            json!({"type": "sfr", "occupancy": "primary", "state": "TX"}),
        ),
    ] {
        let mut facts = purchase.clone();
        facts["transaction"] = transaction;
        facts["property"] = property;
        let mut request = search_request_v2(facts);
        request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
        let report = post(&app, "/api/evaluate/product-search", request).await;
        let key = format!("FNMA30:du@{program}");
        assert!(
            outcome(&report, &key).is_some(),
            "missing {key}; keys {}",
            result_keys(&report).join(",")
        );
    }
}

#[tokio::test]
async fn v2_fhlmc_program_feature_golden_matrix() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut purchase = common_refinance();
    purchase["loan"]["purpose"] = json!("purchase");
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        purchase["loan"][field] = json!(97.0);
    }
    purchase["borrower"]["amiRatio"] = json!(75.0);

    let mut request = search_request_v2(purchase.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let home_possible = outcome(&report, "FHLMC30:lpa@homePossible").expect("HomePossible variant");
    assert_eq!(
        home_possible["status"], "eligible",
        "fixed-rate one-unit HomePossible supports 97% ratios: {home_possible}"
    );

    let mut request = search_request_v2(purchase.clone());
    request["constraints"] = json!({"products": ["FHLMC7ARM"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let arm_home_possible =
        outcome(&report, "FHLMC7ARM:lpa@homePossible").expect("ARM HomePossible variant");
    assert!(
        arm_home_possible["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "ltv.max"),
        "one-unit ARM HomePossible must remain capped at 95%: {arm_home_possible}"
    );

    let mut home_one = purchase.clone();
    home_one["borrower"]["firstTimeBuyer"] = json!(true);
    home_one["borrower"]["homeownershipEducationComplete"] = json!(true);
    let mut request = search_request_v2(home_one);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa", "manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(
            &report,
            "FHLMC30:lpa@fhlmcFirstTimeHomebuyerCreditFeeCap+homeOne"
        )
        .unwrap()["status"],
        "eligible"
    );
    let manual_home_one = outcome(
        &report,
        "FHLMC30:manual@fhlmcFirstTimeHomebuyerCreditFeeCap+homeOne",
    )
    .expect("manual HomeOne variant");
    assert!(manual_home_one["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["reasonId"] == "lpa.accept.required"));

    let mut standard_ratio = purchase.clone();
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        standard_ratio["loan"][field] = json!(95.0);
    }
    standard_ratio["borrower"]["firstTimeBuyer"] = json!(true);
    standard_ratio["borrower"]["homeownershipEducationComplete"] = json!(true);
    let mut request = search_request_v2(standard_ratio);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(outcome(
        &report,
        "FHLMC30:lpa@fhlmcFirstTimeHomebuyerCreditFeeCap+homeOne"
    )
    .unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ltv.min"));

    let mut hp_manual = purchase.clone();
    hp_manual["borrower"]["creditScore"] = json!(659);
    let mut request = search_request_v2(hp_manual.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:manual@homePossible").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "fico.min")
    );
    hp_manual["borrower"]["creditScore"] = json!(660);
    let mut request = search_request_v2(hp_manual);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FHLMC30:manual@homePossible").unwrap()["status"],
        "eligible",
        "Home Possible manual fixed purchase boundary should pass at its 660 Indicator Score proxy"
    );

    let mut hp_three_unit = purchase.clone();
    hp_three_unit["loan"]["units"] = json!(3);
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        hp_three_unit["loan"][field] = json!(75.0);
    }
    hp_three_unit["loan"]["arm"] = json!({"index": "SOFR", "margin": 2.0});
    let mut request = search_request_v2(hp_three_unit.clone());
    request["constraints"] = json!({"products": ["FHLMC7ARM"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FHLMC7ARM:lpa@homePossible").unwrap()["status"],
        "eligible",
        "3-4 unit ARM Home Possible boundary should pass at 75%"
    );
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        hp_three_unit["loan"][field] = json!(76.0);
    }
    let mut request = search_request_v2(hp_three_unit);
    request["constraints"] = json!({"products": ["FHLMC7ARM"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC7ARM:lpa@homePossible").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "ltv.max")
    );

    let mut refi = common_refinance();
    refi["borrower"]["amiRatio"] = json!(100.0);
    refi["existingLoan"]["agency"] = json!("fhlmc");
    let mut request = search_request_v2(refi.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FHLMC30:lpa@refiPossible").unwrap()["status"],
        "eligible"
    );
    refi["transaction"]["refinanceBenefit"]["rateReductionPercent"] = json!(0.25);
    let mut request = search_request_v2(refi);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@refiPossible").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "refinance.benefit.rate")
    );

    let mut refi_missing = common_refinance();
    refi_missing["borrower"]["amiRatio"] = json!(100.0);
    refi_missing["existingLoan"]["agency"] = json!("fhlmc");
    refi_missing["transaction"]["refinanceBenefit"]
        .as_object_mut()
        .unwrap()
        .remove("paymentReductionAmount");
    let mut request = search_request_v2(refi_missing);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@refiPossible").unwrap()["requiredInputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == "transaction.refinanceBenefit.paymentReductionAmount")
    );

    let mut refi_two_unit = common_refinance();
    refi_two_unit["borrower"]["amiRatio"] = json!(100.0);
    refi_two_unit["existingLoan"]["agency"] = json!("fhlmc");
    refi_two_unit["loan"]["units"] = json!(2);
    let mut request = search_request_v2(refi_two_unit);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@refiPossible").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "occupancy.primary")
    );

    let mut refi_buydown = common_refinance();
    refi_buydown["borrower"]["amiRatio"] = json!(100.0);
    refi_buydown["existingLoan"]["agency"] = json!("fhlmc");
    refi_buydown["transaction"]["temporaryBuydown"] =
        json!({"type": "2-1", "termMonths": 24, "fundingSource": "seller"});
    let mut request = search_request_v2(refi_buydown);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@fhlmcTemporaryBuydown+refiPossible").unwrap_or_else(
            || panic!(
                "missing mandatory buydown plus Refi Possible row: {}",
                result_keys(&report).join(",")
            )
        )["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "buydown.refipossible")
    );

    let mut high_cost = common_refinance();
    high_cost["loan"]["amount"] = json!(900000);
    let mut request = search_request_v2(high_cost);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(outcome(&report, "FHLMC30:lpa").is_none());
    assert_eq!(
        outcome(&report, "FHLMC30:lpa@superConforming").unwrap()["variant"]["mandatoryPrograms"],
        json!(["superConforming"])
    );

    let mut two_unit = common_refinance();
    two_unit["loan"]["units"] = json!(2);
    two_unit["loan"]["amount"] = json!(900000);
    let mut request = search_request_v2(two_unit.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa").is_some(),
        "900k is still inside the 2026 two-unit baseline conforming limit"
    );
    two_unit["loan"]["amount"] = json!(1100000);
    let mut request = search_request_v2(two_unit);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(outcome(&report, "FHLMC30:lpa").is_none());
    assert_eq!(
        outcome(&report, "FHLMC30:lpa@superConforming").unwrap()["variant"]["mandatoryPrograms"],
        json!(["superConforming"])
    );

    let mut features = common_refinance();
    features["loan"]["purpose"] = json!("purchase");
    features["transaction"] = json!({"renovationCost": 50000, "energyImprovementCost": 10000});
    features["property"]["appraisedValue"] = json!(500000);
    let mut request = search_request_v2(features.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    for key in ["FHLMC30:lpa@choiceRenovation", "FHLMC30:lpa@greenChoice"] {
        assert!(
            outcome(&report, key).is_some(),
            "missing {key}: {}",
            result_keys(&report).join(",")
        );
    }
    assert_eq!(
        outcome(&report, "FHLMC30:lpa@greenChoice").unwrap()["status"],
        "eligible"
    );

    let mut green_too_costly = features.clone();
    green_too_costly["transaction"]["energyImprovementCost"] = json!(80000);
    let mut request = search_request_v2(green_too_costly);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@greenChoice").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "energyimprovement.max")
    );

    let mut green_missing_value = features.clone();
    green_missing_value["property"]
        .as_object_mut()
        .unwrap()
        .remove("appraisedValue");
    let mut request = search_request_v2(green_missing_value);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@greenChoice").unwrap()["requiredInputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["path"] == "property.appraisedValue")
    );

    let mut reno_investment = features.clone();
    reno_investment["property"]["occupancy"] = json!("investment");
    reno_investment["loan"]["units"] = json!(2);
    let mut request = search_request_v2(reno_investment);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@choiceRenovation").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "units.investment")
    );

    let mut choice = features.clone();
    choice["transaction"] = json!({});
    choice["property"]["type"] = json!("manufactured");
    choice["property"]["manufacturedHomeClass"] = json!("multiWide");
    for field in ["ltv", "hcltv", "tltv"] {
        choice["loan"][field] = json!(95.0);
    }
    let mut request = search_request_v2(choice.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FHLMC30:lpa@choiceHome").unwrap()["status"],
        "eligible"
    );

    let mut choice_arm = choice.clone();
    choice_arm["borrower"]["amiRatio"] = json!(75.0);
    choice_arm["loan"]["arm"] = json!({"index": "SOFR", "margin": 2.0});
    let mut request = search_request_v2(choice_arm);
    request["constraints"] = json!({"products": ["FHLMC5ARM"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(
            &report,
            "FHLMC5ARM:lpa@choiceHome+fhlmcDutyToServeCreditFeeCap"
        )
        .unwrap()["status"],
        "eligible",
        "CHOICEHome permits 5/6 ARMs when not combined with fixed-only programs"
    );
    assert!(outcome(
        &report,
        "FHLMC5ARM:lpa@fhlmcDutyToServeCreditFeeCap+homePossible"
    )
    .unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "arm.manufactured"));

    let mut non_choice_home_one = choice.clone();
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        non_choice_home_one["loan"][field] = json!(97.0);
    }
    non_choice_home_one["borrower"]["firstTimeBuyer"] = json!(true);
    non_choice_home_one["borrower"]["homeownershipEducationComplete"] = json!(true);
    let mut request = search_request_v2(non_choice_home_one);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    // amiRatio stays at 105 here, so neither credit fee cap attaches and the
    // bare HomeOne variant key is correct.
    assert!(outcome(&report, "FHLMC30:lpa@homeOne").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "property.manufactured"));

    let mut buydown = purchase.clone();
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        buydown["loan"][field] = json!(80.0);
    }
    buydown["transaction"] =
        json!({"temporaryBuydown": {"type": "2-1", "termMonths": 24, "fundingSource": "seller"}});
    let mut request = search_request_v2(buydown.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FHLMC30:lpa@fhlmcTemporaryBuydown").unwrap()["status"],
        "eligible"
    );

    buydown["loan"]["purpose"] = json!("cashOutRefi");
    let mut request = search_request_v2(buydown.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC30:lpa@fhlmcTemporaryBuydown").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "buydown.cashout")
    );

    buydown["loan"]["purpose"] = json!("purchase");
    buydown["loan"]["units"] = json!(3);
    let mut request = search_request_v2(buydown);
    request["constraints"] = json!({"products": ["FHLMC5ARM"], "executionPaths": ["lpa"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(
        outcome(&report, "FHLMC5ARM:lpa@fhlmcTemporaryBuydown").unwrap()["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "buydown.arm.units")
    );

    let mut cashout_manual = common_refinance();
    cashout_manual["loan"]["purpose"] = json!("cashOutRefi");
    for field in ["ltv", "cltv", "hcltv", "tltv"] {
        cashout_manual["loan"][field] = json!(75.0);
    }
    cashout_manual["borrower"]["creditScore"] = json!(719);
    let mut request = search_request_v2(cashout_manual.clone());
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert!(outcome(&report, "FHLMC30:manual").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "fico.min"));
    cashout_manual["borrower"]["creditScore"] = json!(720);
    let mut request = search_request_v2(cashout_manual);
    request["constraints"] = json!({"products": ["FHLMC30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(
        outcome(&report, "FHLMC30:manual").unwrap()["status"],
        "eligible"
    );
}

fn variant_test_program(code: &str, conflicts_with: &[&str]) -> Value {
    json!({
        "code": code,
        "name": format!("Variant test {code}"),
        "kind": "program",
        "appliesTo": {
            "loanTypes": ["conventional"],
            "amortization": ["fixed"],
            "agencies": ["non-agency"]
        },
        "attachment": {"mode": "manual"},
        "variant": {"attachment": "optional", "behavior": "producesVariants"},
        "compatibility": {"conflictsWith": conflicts_with}
    })
}

#[tokio::test]
async fn v2_conflicting_programs_do_not_produce_impossible_combinations() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    for (code, conflicts) in [
        ("variantTestA", vec!["variantTestB"]),
        ("variantTestB", vec![]),
    ] {
        sqlx::query(
            "INSERT INTO programs (key,status,spec) VALUES ($1,'draft',$2)
             ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec",
        )
        .bind(code)
        .bind(variant_test_program(code, &conflicts))
        .execute(&pool)
        .await
        .unwrap();
    }

    let mut request = search_request_v2(common_refinance());
    request["constraints"] = json!({"products": ["CONV30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let keys = result_keys(&report);

    assert!(keys.contains(&"CONV30:manual"));
    assert!(keys.contains(&"CONV30:manual@variantTestA"));
    assert!(keys.contains(&"CONV30:manual@variantTestB"));
    assert!(
        !keys.contains(&"CONV30:manual@variantTestA+variantTestB"),
        "conflicting programs must not combine: {}",
        keys.join(",")
    );
    assert_eq!(
        keys.len(),
        3,
        "the small synthetic catalog should produce exactly baseline plus the two non-combinable singles: {}",
        keys.join(",")
    );

    sqlx::query(
        "DELETE FROM programs WHERE key IN ('variantTestA', 'variantTestB') AND status = 'draft'",
    )
    .execute(&pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn v2_program_variants_expand_across_every_supported_execution_path() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut request = search_request_v2(common_refinance());
    request["constraints"] = json!({"products": ["FNMA30"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    for key in [
        "FNMA30:du",
        "FNMA30:manual",
        "FNMA30:du@homeReady",
        "FNMA30:manual@homeReady",
    ] {
        assert!(
            outcome(&report, key).is_some(),
            "{key} missing from execution-path variant expansion: {}",
            result_keys(&report).join(",")
        );
    }
    assert_eq!(
        outcome(&report, "FNMA30:du").unwrap()["executionContext"]["underwriting"]["path"],
        "du"
    );
    assert_eq!(
        outcome(&report, "FNMA30:manual").unwrap()["executionContext"]["underwriting"]["path"],
        "manual"
    );
    assert_eq!(
        outcome(&report, "FNMA30:du").unwrap()["executionContext"]["underwriting"]
            ["ausRecommendation"],
        "approveEligible"
    );
    assert!(
        outcome(&report, "FNMA30:manual").unwrap()["executionContext"]["underwriting"]
            .get("ausRecommendation")
            .is_none()
    );
}

#[tokio::test]
async fn v2_variant_programs_do_not_cross_agency_boundaries() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut request = search_request_v2(common_refinance());
    request["constraints"] = json!({
        "products": ["FNMA30", "FHLMC30"],
        "executionPaths": ["du", "lpa"]
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert!(outcome(&report, "FNMA30:du@homeReady").is_some());
    let fhlmc_rows: Vec<&Value> = report["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["product"]["code"] == "FHLMC30")
        .collect();
    assert!(!fhlmc_rows.is_empty(), "FHLMC rows missing");
    assert!(fhlmc_rows.iter().all(|row| !row["variant"]["programSet"]
        .as_array()
        .unwrap()
        .iter()
        .any(|program| program == "homeReady")));
    assert!(fhlmc_rows.iter().any(|row| row["variant"]["programSet"]
        .as_array()
        .unwrap()
        .iter()
        .any(|program| program == "homePossible" || program == "refiPossible")));
}

#[tokio::test]
async fn test_lane_products_are_hidden_unless_selected_or_explicit() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ('LANETEST') ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ('LANETEST', 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'Catalog lane fixture',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', 'regression fixture',
             'active', true,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .execute(&pool)
    .await
    .unwrap();

    let default_report = post(
        &app,
        "/api/evaluate/product-search",
        search_request(common_refinance()),
    )
    .await;
    assert!(
        !default_report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["product"]["code"] == "LANETEST"),
        "test-lane fixture leaked into default live search"
    );

    let mut test_lane = search_request(common_refinance());
    test_lane["constraints"] = json!({"catalogLane": "test"});
    let test_report = post(&app, "/api/evaluate/product-search", test_lane).await;
    assert!(
        test_report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["product"]["code"] == "LANETEST"),
        "selected test lane did not include fixture"
    );

    let mut explicit = search_request(common_refinance());
    explicit["constraints"] = json!({"products": ["LANETEST"]});
    let explicit_report = post(&app, "/api/evaluate/product-search", explicit).await;
    assert!(
        explicit_report["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["product"]["code"] == "LANETEST"),
        "explicit product selection did not include test fixture"
    );
}

#[tokio::test]
async fn identical_artifacts_share_across_keys_and_investors_but_traces_do_not() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Two catalog keys carry byte-identical base and thin product artifacts.
    // Structural identity — not the key name — is what permits reuse.
    for suffix in ["a", "b"] {
        sqlx::query(&format!(
            "INSERT INTO decisions (key,kind,product_code,status,jdm)
             SELECT 'sharetest.base.{suffix}', kind, NULL, 'draft', jdm
             FROM decisions
             WHERE key='eligibility.base.conventionalFixed' AND status='draft'
             ON CONFLICT (key) WHERE status='draft'
             DO UPDATE SET jdm=EXCLUDED.jdm,updated_at=now()"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    for (suffix, product) in [("a", "SHAREA"), ("b", "SHAREB")] {
        sqlx::query(&format!(
            "WITH reg AS (
             INSERT INTO products (code) VALUES ('{product}') ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ('{product}', 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'Sharing fixture {suffix}',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', 'dependency sharing regression fixture',
             'eligibilityBase', 'sharetest.base.{suffix}',
             'agency', 'non-agency',
             'exactTermMonths', 360,
             'executionPaths', ('[\"manual\"]')::jsonb,
             'productFamily', 'conforming',
             'investor', '{investor}',
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
            investor = if suffix == "a" {
                "harborview-financial"
            } else {
                "tenant-demo"
            }
        ))
        .execute(&pool)
        .await
        .unwrap();
        sqlx::query(&format!(
            "INSERT INTO decisions (key,kind,product_code,status,jdm)
             SELECT 'eligibility.{product}', kind, '{product}', 'draft', jdm
             FROM decisions
             WHERE key='eligibility.base.conventionalFixed' AND status='draft'
             ON CONFLICT (key) WHERE status='draft'
             DO UPDATE SET jdm=EXCLUDED.jdm,product_code=EXCLUDED.product_code,updated_at=now()"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }

    let mut request = search_request(common_refinance());
    request["constraints"] = json!({
        "products": ["SHAREA", "SHAREB"],
        "executionPaths": ["manual"]
    });
    let report = post(&app, "/api/evaluate/product-search", request.clone()).await;
    assert_eq!(report["summary"]["candidatesEvaluated"], 2);
    assert_eq!(report["summary"]["mainEvalInvocations"], 1);
    assert_eq!(report["summary"]["sharingHits"], 1);
    assert_eq!(report["summary"]["sharingMisses"], 1);
    assert_eq!(report["summary"]["unsharedRows"], 0);
    for key in ["SHAREA:manual", "SHAREB:manual"] {
        assert!(
            outcome(&report, key).is_some(),
            "{key} missing from sharing fixture results"
        );
    }
    assert_eq!(
        outcome(&report, "SHAREA:manual").unwrap()["dimensions"]["investor"],
        "harborview-financial"
    );
    assert_eq!(
        outcome(&report, "SHAREB:manual").unwrap()["dimensions"]["investor"],
        "tenant-demo"
    );

    // Trace mode is row evidence. It must execute every row rather than reuse
    // a representative outcome and fabricate per-row trace/performance data.
    let mut trace_request = request;
    trace_request["trace"] = json!(true);
    let trace_report = post(&app, "/api/evaluate/product-search", trace_request).await;
    assert_eq!(trace_report["summary"]["candidatesEvaluated"], 2);
    assert_eq!(trace_report["summary"]["mainEvalInvocations"], 2);
    assert_eq!(trace_report["summary"]["sharingHits"], 0);
    assert_eq!(trace_report["summary"]["sharingMisses"], 0);
    assert_eq!(trace_report["summary"]["unsharedRows"], 2);
    assert!(outcome(&trace_report, "SHAREA:manual").unwrap()["trace"].is_object());
    assert!(outcome(&trace_report, "SHAREB:manual").unwrap()["trace"].is_object());

    // Trace mode is also the no-sharing control because it necessarily executes
    // every row. Apart from the trace payload itself, shared rows must be
    // byte-identical to that control: sharing may remove work, never change the
    // verdict, reasons, dimensions, assumptions, overlays, or exact context.
    for key in ["SHAREA:manual", "SHAREB:manual"] {
        let shared = outcome(&report, key).unwrap().clone();
        let mut control = outcome(&trace_report, key).unwrap().clone();
        control.as_object_mut().unwrap().remove("trace");
        assert_eq!(shared, control, "shared outcome diverged for {key}");
    }
}

#[tokio::test]
async fn investor_sensitive_artifacts_do_not_share_across_investors() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let jdm = json!({
        "nodes": [
            {"id":"in","type":"inputNode","name":"Request"},
            {"id":"facts","type":"expressionNode","name":"Investor fact","content":{
                "passThrough": true,
                "expressions":[{"id":"x1","key":"investorMismatch","value":"product.investor == 'tenant-demo'"}]
            }},
            {"id":"tbl","type":"decisionTableNode","name":"Eligibility rules","content":{
                "hitPolicy":"first",
                "inputs":[{"id":"i1","name":"Investor mismatch","field":"investorMismatch"}],
                "outputs":[{"id":"o1","name":"reason","field":"reasons[]"}],
                "rules":[{"_id":"r1","i1":"true","o1":"{id: 'investor.mismatch', message: 'tenant demo investor rejected by fixture', source: 'base'}"}]
            }},
            {"id":"fin","type":"expressionNode","name":"Verdict","content":{"expressions":[
                {"id":"e1","key":"eligible","value":"len(reasons ?? []) == 0"},
                {"id":"e2","key":"reasons","value":"reasons ?? []"}
            ]}},
            {"id":"out","type":"outputNode","name":"Response"}
        ],
        "edges": [
            {"id":"e1","sourceId":"in","targetId":"facts"},
            {"id":"e1b","sourceId":"facts","targetId":"tbl"},
            {"id":"e2","sourceId":"tbl","targetId":"fin"},
            {"id":"e3","sourceId":"fin","targetId":"out"}
        ]
    });
    for suffix in ["a", "b"] {
        sqlx::query(
            "INSERT INTO decisions (key,kind,product_code,status,jdm)
             VALUES ($1,'eligibility',NULL,'draft',$2)
             ON CONFLICT (key) WHERE status='draft'
             DO UPDATE SET jdm=EXCLUDED.jdm,updated_at=now()",
        )
        .bind(format!("sharetest.sensitive.{suffix}"))
        .bind(&jdm)
        .execute(&pool)
        .await
        .unwrap();
    }
    for (suffix, product, investor) in [
        ("a", "SHARESENSA", "harborview-financial"),
        ("b", "SHARESENSB", "tenant-demo"),
    ] {
        sqlx::query(
            "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', $2,
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', 'investor-sensitive sharing regression fixture',
             'eligibilityBase', $3,
             'agency', 'non-agency',
             'exactTermMonths', 360,
             'executionPaths', ('[\"manual\"]')::jsonb,
             'productFamily', 'conforming',
             'investor', $4,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
        )
        .bind(product)
        .bind(format!("Investor-sensitive fixture {suffix}"))
        .bind(format!("sharetest.sensitive.{suffix}"))
        .bind(investor)
        .execute(&pool)
        .await
        .unwrap();
    }

    let mut request = search_request(common_refinance());
    request["constraints"] = json!({
        "products": ["SHARESENSA", "SHARESENSB"],
        "executionPaths": ["manual"]
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(report["summary"]["candidatesEvaluated"], 2);
    assert_eq!(report["summary"]["mainEvalInvocations"], 2);
    assert_eq!(report["summary"]["sharingHits"], 0);
    assert_eq!(report["summary"]["sharingMisses"], 2);
    assert_eq!(report["summary"]["unsharedRows"], 0);
    assert_eq!(
        outcome(&report, "SHARESENSA:manual").unwrap()["status"],
        "eligible"
    );
    let sensitive = outcome(&report, "SHARESENSB:manual").unwrap();
    assert_eq!(sensitive["status"], "ineligible");
    assert!(sensitive["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason["id"] == "investor.mismatch"));
}

#[tokio::test]
async fn va_wide_open_search_surfaces_explicit_conditional_inputs() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["loan"]["purpose"] = json!("purchase");
    facts["loan"]["termMonths"] = json!(360);
    facts["loan"]["amortization"] = json!("fixed");
    facts["loan"]["residualIncome"] = json!(1500.0);
    facts["borrower"]["householdSize"] = json!(4);

    let mut conditional = search_request_v2(facts.clone());
    conditional["mode"] = json!("conditional");
    conditional["constraints"] = json!({"products": ["VA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", conditional).await;
    let row = outcome(&report, "VA30:manual@vaStandard").unwrap_or_else(|| {
        panic!(
            "VA30 manual row missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        row["status"], "conditional",
        "missing VA fee/entitlement facts must be conditional: {row}"
    );
    for path in [
        "borrower.va.entitlementAmount",
        "borrower.va.entitlementUsed",
        "borrower.va.fundingFeeExempt",
        "transaction.vaFundingFeeFinanced",
        "loan.baseAmount",
    ] {
        assert!(
            row["requiredInputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|input| input["path"] == path),
            "missing required input {path}: {row}"
        );
    }

    for path in [
        "borrower.va.fundingFeeFirstUse",
        "transaction.downPaymentPercent",
    ] {
        assert!(
            !row["requiredInputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|input| input["path"] == path),
            "{path} is branch-dependent while exemption is unknown: {row}"
        );
    }

    // Once exemption is known to be false, first-use and purchase down-payment
    // facts become required for the funding-fee band.
    facts["borrower"]["va"] = json!({"fundingFeeExempt": false});
    let mut nonexempt = search_request_v2(facts.clone());
    nonexempt["mode"] = json!("conditional");
    nonexempt["constraints"] = json!({"products": ["VA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", nonexempt).await;
    let row = outcome(&report, "VA30:manual@vaStandard").unwrap();
    for path in [
        "borrower.va.fundingFeeFirstUse",
        "transaction.downPaymentPercent",
    ] {
        assert!(
            row["requiredInputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|input| input["path"] == path),
            "missing branch-dependent input {path}: {row}"
        );
    }

    facts["loan"]["baseAmount"] = json!(450000.0);
    facts["borrower"]["va"] = json!({
        "entitlementAmount": 766550.0,
        "entitlementUsed": 0.0,
        "coeStatus": "confirmed",
        "fundingFeeExempt": false,
        "fundingFeeFirstUse": true
    });
    facts["transaction"]["downPaymentPercent"] = json!(20.0);
    facts["transaction"]["vaFundingFeeFinanced"] = json!(false);
    let mut complete = search_request_v2(facts.clone());
    complete["mode"] = json!("conditional");
    complete["constraints"] = json!({"products": ["VA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", complete).await;
    let row = outcome(&report, "VA30:manual@vaStandard").unwrap_or_else(|| {
        panic!(
            "complete VA30 manual row missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        row["status"], "eligible",
        "complete VA purchase facts should be eligible: {row}"
    );

    // ARM products inject their catalog fixed-period fact, while note facts that
    // remain unknown must be conditional inputs rather than hard failures.
    facts["loan"]["amortization"] = json!("arm");
    let mut arm = search_request_v2(facts.clone());
    arm["mode"] = json!("conditional");
    arm["constraints"] = json!({"products": ["VA7ARM"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", arm).await;
    let row = outcome(&report, "VA7ARM:manual@vaStandard").unwrap_or_else(|| {
        panic!(
            "VA7ARM manual row missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        row["status"], "conditional",
        "missing VA ARM note facts must be conditional: {row}"
    );
    for path in [
        "loan.arm.index",
        "loan.arm.margin",
        "loan.arm.adjustmentIntervalMonths",
        "loan.arm.initialAdjustmentCapPercent",
        "loan.arm.periodicAdjustmentCapPercent",
        "loan.arm.lifetimeCapPercent",
    ] {
        assert!(
            row["requiredInputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|input| input["path"] == path),
            "missing required ARM input {path}: {row}"
        );
    }
    assert!(
        !row["requiredInputs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|input| input["path"] == "loan.arm.initialFixedMonths"),
        "catalog fixed-period fact is injected for the product variant: {row}"
    );

    // IRRRL existing-loan facts are likewise conditional inputs rather than
    // coarse hard failures when the object is present but incomplete.
    facts["loan"]["purpose"] = json!("streamlineRefi");
    facts["loan"]["amortization"] = json!("fixed");
    facts["existingLoan"] = json!({});
    facts["transaction"]["refinanceBenefit"] = json!({
        "netTangibleBenefit": true,
        "recoupmentMonths": 24,
        "rateReductionPercent": 0.75,
        "paymentReductionAmount": 150.0
    });
    let mut irrrl = search_request_v2(facts);
    irrrl["mode"] = json!("conditional");
    irrrl["constraints"] = json!({"products": ["VA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", irrrl).await;
    let row = outcome(&report, "VA30:manual@vaIrrrl").unwrap_or_else(|| {
        panic!(
            "VA30 IRRRL row missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        row["status"], "conditional",
        "missing IRRRL existing-loan facts must be conditional: {row}"
    );
    for path in [
        "existingLoan.agency",
        "existingLoan.monthsSeasoned",
        "existingLoan.paymentHistory.current",
    ] {
        assert!(
            row["requiredInputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|input| input["path"] == path),
            "missing required IRRRL input {path}: {row}"
        );
    }
}

#[tokio::test]
async fn usda_wide_open_search_surfaces_conditional_inputs_and_refi_variants() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut purchase = common_refinance();
    purchase["loan"]["purpose"] = json!("purchase");
    purchase["loan"]["termMonths"] = json!(360);
    purchase["loan"]["amortization"] = json!("fixed");
    purchase["property"]
        .as_object_mut()
        .unwrap()
        .remove("ruralEligible");
    purchase["borrower"]
        .as_object_mut()
        .unwrap()
        .remove("amiRatio");
    let mut request = search_request_v2(purchase.clone());
    request["mode"] = json!("conditional");
    request["constraints"] = json!({"products": ["USDA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let row = outcome(&report, "USDA30:manual@usda502").unwrap_or_else(|| {
        panic!(
            "USDA30 purchase row missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        row["status"], "conditional",
        "missing USDA purchase facts must be conditional: {row}"
    );
    for path in [
        "property.ruralEligible",
        "borrower.amiRatio",
        "loan.baseAmount",
        "transaction.usdaGuaranteeFeeFinanced",
        "loan.housingExpenseRatio",
    ] {
        assert!(
            row["requiredInputs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|input| input["path"] == path),
            "missing required USDA input {path}: {row}"
        );
    }

    purchase["property"]["ruralEligible"] = json!(true);
    purchase["borrower"]["amiRatio"] = json!(100.0);
    purchase["loan"]["baseAmount"] = json!(450000.0);
    purchase["loan"]["housingExpenseRatio"] = json!(29.0);
    purchase["transaction"]["usdaGuaranteeFeeFinanced"] = json!(true);
    let mut request = search_request_v2(purchase.clone());
    request["mode"] = json!("conditional");
    request["constraints"] = json!({"products": ["USDA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let row = outcome(&report, "USDA30:manual@usda502").unwrap();
    assert_eq!(
        row["status"], "eligible",
        "complete manual USDA purchase facts should be eligible: {row}"
    );

    // GUS recommendation is the controlling branch input. While it is unknown,
    // manual-ratio facts must not be demanded; once GUS accepts, they are not
    // needed at all.
    let mut gus = purchase.clone();
    gus["loan"]
        .as_object_mut()
        .unwrap()
        .remove("housingExpenseRatio");
    let mut request = search_request_v2(gus.clone());
    request["mode"] = json!("conditional");
    request["constraints"] = json!({"products": ["USDA30"], "executionPaths": ["gus"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let row = outcome(&report, "USDA30:gus@usda502").unwrap_or_else(|| {
        panic!(
            "USDA30 GUS row missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert!(row["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["path"] == "underwriting.ausRecommendation"));
    assert!(!row["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["path"] == "loan.housingExpenseRatio"));

    let mut request = search_request_v2(gus);
    request["mode"] = json!("conditional");
    request["constraints"] = json!({"products": ["USDA30"], "executionPaths": ["gus"]});
    request["underwriting"]["byPath"]["gus"] = json!({"ausRecommendation": "accept"});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let row = outcome(&report, "USDA30:gus@usda502").unwrap();
    assert_eq!(
        row["status"], "eligible",
        "GUS accept should not require manual ratio inputs: {row}"
    );

    let mut refinance = common_refinance();
    refinance["loan"]["termMonths"] = json!(360);
    refinance["loan"]["amortization"] = json!("fixed");
    refinance["loan"]["baseAmount"] = json!(450000.0);
    refinance["transaction"]["usdaGuaranteeFeeFinanced"] = json!(true);
    refinance["existingLoan"]["agency"] = json!("usda");
    refinance["borrower"]
        .as_object_mut()
        .unwrap()
        .remove("amiRatio");
    let mut request = search_request_v2(refinance.clone());
    request["mode"] = json!("conditional");
    request["constraints"] = json!({"products": ["USDA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    for key in [
        "USDA30:manual@usda502+usdaNonStreamlinedRefi",
        "USDA30:manual@usda502+usdaStreamlinedRefi",
        "USDA30:manual@usda502+usdaStreamline",
    ] {
        let row = outcome(&report, key)
            .unwrap_or_else(|| panic!("{key} missing; keys {}", result_keys(&report).join(",")));
        for path in [
            "transaction.usdaRefinanceType",
            "borrower.amiRatio",
            "existingLoan.paymentHistory.latePayments180Days",
        ] {
            assert!(
                row["requiredInputs"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|input| input["path"] == path),
                "{key} missing conditional input {path}: {row}"
            );
        }
    }

    let assist_missing_type = outcome(&report, "USDA30:manual@usda502+usdaStreamline").unwrap();
    assert!(!assist_missing_type["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["path"] == "loan.housingExpenseRatio"));
    let nonstreamlined_missing_type =
        outcome(&report, "USDA30:manual@usda502+usdaNonStreamlinedRefi").unwrap();
    assert!(nonstreamlined_missing_type["requiredInputs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|input| input["path"] == "loan.housingExpenseRatio"));

    refinance["borrower"]["amiRatio"] = json!(100.0);
    refinance["transaction"]["usdaRefinanceType"] = json!("streamlinedAssist");
    refinance["existingLoan"]["paymentHistory"]["latePayments180Days"] = json!(0);
    refinance["existingLoan"]["paymentHistory"]["latePayments12Months"] = json!(0);
    let mut request = search_request_v2(refinance);
    request["mode"] = json!("conditional");
    request["constraints"] = json!({"products": ["USDA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let assist = outcome(&report, "USDA30:manual@usda502+usdaStreamline").unwrap();
    assert_eq!(
        assist["status"], "eligible",
        "complete streamlined-assist facts should be eligible: {assist}"
    );
    for key in [
        "USDA30:manual@usda502+usdaNonStreamlinedRefi",
        "USDA30:manual@usda502+usdaStreamlinedRefi",
    ] {
        let row = outcome(&report, key).unwrap();
        assert!(row["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "refinance.type.mismatch"));
    }
}

#[tokio::test]
async fn investor_constraint_selects_representative_harborview_catalog() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"]["amount"] = json!(900000);
    facts["loan"]["baseAmount"] = json!(900000);
    facts["loan"]["termMonths"] = json!(360);
    let mut request = search_request(facts);
    request["constraints"] = json!({"investors": ["harborview-financial"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert!(report["results"].as_array().unwrap().iter().all(|row| {
        row["dimensions"]["investor"] == "harborview-financial"
            && row["dimensions"]["investorContentClass"] == "representative"
    }));
    assert!(report["groups"]["byInvestor"]["harborview-financial"]
        .as_array()
        .unwrap()
        .iter()
        .any(|key| key == "HVJ30:manual"));
    let row = outcome(&report, "HVJ30:manual").unwrap_or_else(|| {
        panic!(
            "HVJ30:manual missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(
        row["status"], "eligible",
        "representative fixed jumbo: {row}"
    );
    assert_eq!(row["dimensions"]["agency"], "non-agency");
    assert_eq!(row["dimensions"]["rateSheetKey"], "HV-JUMBO-CORE");
    assert!(row["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(|overlay| overlay["code"] == "hvCoreAssumptions" && overlay["layer"] == "investor"));
    assert!(
        row.get("programs").is_none(),
        "investor overlays must not appear as shopper programs: {row}"
    );

    let arm = outcome(&report, "HVJ7ARM:manual").unwrap();
    assert_eq!(arm["status"], "eligible", "representative ARM jumbo: {arm}");
    assert_eq!(arm["dimensions"]["armIndex"], "SOFR");
    assert_eq!(arm["dimensions"]["armCapFamily"], "2/2/5");

    let interest_only = outcome(&report, "HVJ30IO:manual").unwrap();
    assert_eq!(
        interest_only["status"], "eligible",
        "representative interest-only jumbo: {interest_only}"
    );
    assert!(interest_only["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |overlay| overlay["code"] == "hvInterestOnlyFeature" && overlay["layer"] == "investor"
        ));
    assert!(!row["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(|overlay| overlay["code"] == "hvInterestOnlyFeature"));
}

#[tokio::test]
async fn harborview_overlay_assumptions_fail_closed_without_universal_jumbo_claims() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"]["amount"] = json!(900000);
    facts["borrower"]["creditScore"] = json!(699);
    let mut request = search_request(facts);
    request["constraints"] = json!({"products": ["HVJ30"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let row = outcome(&report, "HVJ30:manual").unwrap();
    assert_eq!(row["status"], "ineligible");
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason["id"] == "investor.fico.min"
            && reason["source"] == "investor:hvCoreAssumptions"));
}

fn second_investor_overlay_spec() -> Value {
    json!({
        "code": "tinvCore",
        "name": "Test Investor Core Overlay",
        "kind": "investor",
        "appliesTo": {"loanTypes": ["jumbo"], "agencies": ["non-agency"], "investors": ["test-investor-overlay"]},
        "attachment": {"mode": "auto", "autoWhen": "true"},
        "variant": {"attachment": "mandatory", "behavior": "alwaysApplied"},
        "eligibility": {
            "additionalRules": [{
                "when": "borrower.creditScore != null and borrower.creditScore < 720",
                "reasonId": "investor.fico.min",
                "message": "test investor requires credit score of at least 720"
            }]
        }
    })
}

async fn insert_second_investor_fixture(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO investors (code,name,kind,owner,content_class,active,notes,metadata)
         VALUES ('test-investor-overlay','Test Investor Overlay','investor','platform','synthetic',true,'test fixture','{}'::jsonb)
         ON CONFLICT (code) DO UPDATE SET active=true",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ('TINV30') ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ('TINV30', 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'Test Investor Jumbo 30',
             'loanType', 'jumbo',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', 'investor overlay fixture',
             'eligibilityBase', 'eligibility.base.nonagency.jumbo',
             'agency', 'non-agency',
             'executionPaths', '[\"manual\"]'::jsonb,
             'productFamily', 'jumbo',
             'investor', 'test-investor-overlay',
             'catalogLane', 'test',
             'rateSheetKey', 'HV-JUMBO-CORE'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO programs (key,status,spec) VALUES ('tinvCore','draft',$1)
         ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec",
    )
    .bind(second_investor_overlay_spec())
    .execute(pool)
    .await
    .unwrap();
}

async fn cleanup_second_investor_fixture(pool: &PgPool) {
    sqlx::query("DELETE FROM programs WHERE key='tinvCore' AND status='draft'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code='TINV30')",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM products WHERE code='TINV30'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM investors WHERE code='test-investor-overlay'")
        .execute(pool)
        .await
        .unwrap();
}

/// Phase 6 scaling fixtures (MPE-447): three mirror investor executions that
/// share the same non-agency jumbo eligibility base and product shape as HVJ30,
/// differing only through a small investor overlay. The benchmark uses them to
/// prove that adding an investor execution costs zero additional main-rule
/// invocations.
const SCALING_INVESTOR_COUNT: usize = 3;

fn scaling_investor_overlay_spec(n: usize) -> Value {
    json!({
        "code": format!("scaleInv{n}Core"),
        "name": format!("Scaling Investor {n} Core Overlay"),
        "kind": "investor",
        "appliesTo": {"loanTypes": ["jumbo"], "agencies": ["non-agency"], "investors": [format!("scale-inv-{n}")]},
        "attachment": {"mode": "auto", "autoWhen": "true"},
        "variant": {"attachment": "mandatory", "behavior": "alwaysApplied"},
        "eligibility": {
            "additionalRules": [{
                "when": "borrower.creditScore != null and borrower.creditScore < 720",
                "reasonId": format!("investor.scale{n}.fico.min"),
                "message": format!("scaling investor {n} requires credit score of at least 720")
            }]
        }
    })
}

async fn insert_scaling_investor_fixtures(pool: &PgPool) {
    for n in 1..=SCALING_INVESTOR_COUNT {
        sqlx::query(
            "INSERT INTO investors (code,name,kind,owner,content_class,active,notes,metadata)
             VALUES ($1,$2,'investor','platform','synthetic',true,'scaling fixture','{}'::jsonb)
             ON CONFLICT (code) DO UPDATE SET active=true",
        )
        .bind(format!("scale-inv-{n}"))
        .bind(format!("Scaling Investor {n}"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', $2,
             'loanType', 'jumbo',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', 'scaling mirror-investor fixture',
             'eligibilityBase', 'eligibility.base.nonagency.jumbo',
             'agency', 'non-agency',
             'executionPaths', '[\"manual\"]'::jsonb,
             'productFamily', 'jumbo',
             'investor', $3,
             'catalogLane', 'test',
             'rateSheetKey', 'HV-JUMBO-CORE'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
        )
        .bind(format!("SCINV{n}30"))
        .bind(format!("Scaling Investor {n} Jumbo 30"))
        .bind(format!("scale-inv-{n}"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO programs (key,status,spec) VALUES ($1,'draft',$2)
             ON CONFLICT (key) WHERE status='draft' DO UPDATE SET spec=EXCLUDED.spec",
        )
        .bind(format!("scaleInv{n}Core"))
        .bind(scaling_investor_overlay_spec(n))
        .execute(pool)
        .await
        .unwrap();
    }
}

async fn cleanup_scaling_investor_fixtures(pool: &PgPool) {
    for n in 1..=SCALING_INVESTOR_COUNT {
        sqlx::query("DELETE FROM programs WHERE key=$1 AND status='draft'")
            .bind(format!("scaleInv{n}Core"))
            .execute(pool)
            .await
            .unwrap();
        sqlx::query(
            "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code=$1)",
        )
        .bind(format!("SCINV{n}30"))
        .execute(pool)
        .await
        .unwrap();
        sqlx::query("DELETE FROM products WHERE code=$1")
            .bind(format!("SCINV{n}30"))
            .execute(pool)
            .await
            .unwrap();
        sqlx::query("DELETE FROM investors WHERE code=$1")
            .bind(format!("scale-inv-{n}"))
            .execute(pool)
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn second_investor_execution_reuses_shared_base_without_copying_it() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    insert_second_investor_fixture(&pool).await;

    let mut facts = common_refinance();
    facts["loan"]["type"] = json!("jumbo");
    facts["loan"]["amount"] = json!(900000);
    facts["loan"]["baseAmount"] = json!(900000);
    facts["loan"]["termMonths"] = json!(360);
    facts["borrower"]["creditScore"] = json!(710);
    let mut request = search_request(facts);
    request["constraints"] = json!({
        "products": ["HVJ30", "TINV30"],
        "executionPaths": ["manual"]
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert_eq!(report["summary"]["candidatesEvaluated"], json!(2));
    assert_eq!(
        report["summary"]["mainEvalInvocations"],
        json!(1),
        "the two executions share one static-safe base-rule invocation; investor overlays then apply per exact row: {report}"
    );
    assert_eq!(report["summary"]["sharingHits"], json!(1));
    assert_eq!(report["summary"]["unsharedRows"], json!(0));

    let harborview = outcome(&report, "HVJ30:manual").expect("HVJ30 row");
    let test_investor = outcome(&report, "TINV30:manual").expect("TINV30 row");
    assert_eq!(
        harborview["status"], "eligible",
        "Harborview row: {harborview}"
    );
    assert_eq!(
        test_investor["status"], "ineligible",
        "the second investor's overlay must still apply to its own row: {test_investor}"
    );
    assert!(test_investor["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| {
            reason["id"] == "investor.fico.min" && reason["source"] == "investor:tinvCore"
        }));
    assert_eq!(
        test_investor["investorOverlays"].as_array().unwrap()[0]["code"],
        "tinvCore"
    );
    assert_eq!(
        harborview["investorOverlays"].as_array().unwrap()[0]["code"],
        "hvCoreAssumptions"
    );

    cleanup_second_investor_fixture(&pool).await;
}

#[tokio::test]
async fn harborview_v2_variant_composition_is_deterministic() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"]["amount"] = json!(900000);
    facts["loan"]["baseAmount"] = json!(900000);
    facts["loan"]["termMonths"] = json!(360);
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"investors": ["harborview-financial"]});
    request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let fixed_key = "HVJ30:manual";
    let fixed = outcome(&report, fixed_key).unwrap_or_else(|| {
        panic!(
            "{fixed_key} missing; keys {}",
            result_keys(&report).join(",")
        )
    });
    assert_eq!(fixed["status"], "eligible", "fixed variant: {fixed}");
    assert_eq!(fixed["variant"]["programSet"], json!([]));
    assert!(fixed["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(|overlay| overlay["code"] == "hvCoreAssumptions" && overlay["layer"] == "investor"));

    let io_key = "HVJ30IO:manual";
    let interest_only = outcome(&report, io_key)
        .unwrap_or_else(|| panic!("{io_key} missing; keys {}", result_keys(&report).join(",")));
    assert_eq!(
        interest_only["status"], "eligible",
        "interest-only variant: {interest_only}"
    );
    assert_eq!(interest_only["variant"]["programSet"], json!([]));
    assert_eq!(interest_only["variant"]["mandatoryPrograms"], json!([]));
    let overlay_codes: Vec<&str> = interest_only["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|overlay| overlay["code"].as_str())
        .collect();
    assert!(overlay_codes.contains(&"hvCoreAssumptions"));
    assert!(overlay_codes.contains(&"hvInterestOnlyFeature"));

    let pricing = &interest_only["pricing"];
    assert_eq!(
        pricing["status"], "priced",
        "inline pricing: {interest_only}"
    );
    assert!(pricing["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |overlay| overlay["code"] == "hvInterestOnlyFeature" && overlay["layer"] == "investor"
        ));
    assert!(pricing["lines"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|line| line["adjustments"].as_array().unwrap().iter())
        .any(|adjustment| {
            adjustment["matrix"] == "llpa.hv.interestOnly"
                && adjustment["program"] == "investor:hvInterestOnlyFeature"
                && adjustment["activatedBy"]
                    == json!({
                        "layer": "investor",
                        "code": "hvInterestOnlyFeature",
                        "provenance": "investor:hvInterestOnlyFeature"
                    })
        }));
}

async fn insert_prevalidation_parity_fixtures(pool: &PgPool) {
    for (code, prevalidation) in [
        (
            "PVVA30",
            Some(json!({
                "version": 1,
                "source": {
                    "type": "test-fixture",
                    "document": "MPE-444 parity fixture mirroring the seeded VA occupancy test"
                },
                "rules": [
                    {
                        "id": "catalog.va.occupancy.nonprimary",
                        "path": "property.occupancy",
                        "op": "in",
                        "values": ["primary"],
                        "when": "loan.purpose != null and loan.purpose != 'streamlineRefi'",
                        "message": "VA test fixture requires primary residence occupancy"
                    }
                ]
            })),
        ),
        ("PVVA30C", None),
    ] {
        sqlx::query(
            r#"WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'MPE-444 prevalidation parity fixture',
             'loanType', 'va',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', 'test-only VA product fixture',
             'eligibilityBase', 'eligibility.base.va',
             'agency', 'gnma-va',
             'exactTermMonths', 360,
             'executionPaths', ('["manual"]')::jsonb,
             'productFamily', 'government',
             'catalogLane', 'test',
             'prevalidation', $2
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()"#,
        )
        .bind(code)
        .bind(prevalidation)
        .execute(pool)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn catalog_prevalidation_skips_impossible_va_coe_rows() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["borrower"]["va"] = json!({"coeStatus": "notConfirmed"});
    let mut request = search_request_v2(facts.clone());
    request["constraints"] = json!({"products": ["VA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let candidates = report["summary"]["candidatesEvaluated"].as_u64().unwrap();
    assert!(candidates > 0);
    assert_eq!(
        report["summary"]["catalogPrevalidatedRows"].as_u64(),
        Some(candidates),
        "every VA expansion should be rejected before evaluation: {report}"
    );
    assert_eq!(report["summary"]["engineCandidates"], 0);
    assert_eq!(report["summary"]["mainEvalInvocations"], 0);
    assert!(report["results"].as_array().unwrap().iter().all(|row| {
        row["status"] == "ineligible"
            && row["reasons"].as_array().unwrap().iter().any(|reason| {
                reason["source"] == "catalogPrevalidation"
                    && reason["catalogPrevalidation"]["owner"] == "product:VA30"
                    && reason["id"] == "catalog.va.coe.notconfirmed"
            })
    }));

    facts["borrower"]["va"] = json!({});
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"products": ["VA30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(report["summary"]["catalogPrevalidatedRows"], 0);
    assert_eq!(
        report["summary"]["engineCandidates"],
        report["summary"]["candidatesEvaluated"]
    );
    assert!(
        report["summary"]["mainEvalInvocations"].as_u64().unwrap() > 0,
        "absent COE evidence must still use the normal decision path: {report}"
    );
}

#[tokio::test]
async fn investor_overlay_prevalidation_skips_impossible_jumbo_rows() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["loan"]["amount"] = json!(2_100_000.0);
    facts["loan"]["baseAmount"] = json!(2_100_000.0);
    facts["borrower"]["creditScore"] = json!(760);
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"products": ["HVJ30"], "executionPaths": ["manual"]});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert_eq!(report["summary"]["engineCandidates"], 0);
    assert_eq!(report["summary"]["mainEvalInvocations"], 0);
    assert_eq!(
        report["summary"]["catalogPrevalidatedRows"],
        report["summary"]["candidatesEvaluated"]
    );
    assert!(report["results"].as_array().unwrap().iter().all(|row| {
        row["status"] == "ineligible"
            && row["reasons"].as_array().unwrap().iter().any(|reason| {
                reason["source"] == "catalogPrevalidation"
                    && reason["catalogPrevalidation"]["owner"] == "investor:hvCoreAssumptions"
                    && reason["id"] == "catalog.harborview.amount.max"
            })
    }));
}

#[tokio::test]
async fn overlay_rescinded_catalog_rules_do_not_prevalidate_exact_streamline_variants() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["property"]["occupancy"] = json!("investment");
    facts["loan"]["purpose"] = json!("rateTermRefi");
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({
        "products": ["FHA30"],
        "executionPaths": ["streamline"]
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;
    let rows = report["results"].as_array().unwrap();
    assert!(rows.len() > 1, "streamline variant rows missing: {report}");

    let without_streamline = rows
        .iter()
        .find(|row| {
            !row["variant"]["programSet"]
                .as_array()
                .unwrap()
                .iter()
                .any(|program| program == "fhaStreamline")
        })
        .expect("FHA row without fhaStreamline");
    assert!(without_streamline["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| {
            reason["source"] == "catalogPrevalidation"
                && reason["id"] == "catalog.fha.occupancy.primary"
        }));

    let streamline = rows
        .iter()
        .find(|row| {
            row["variant"]["programSet"]
                .as_array()
                .unwrap()
                .iter()
                .any(|program| program == "fhaStreamline")
        })
        .expect("fhaStreamline variant row");
    assert!(
        !streamline["reasons"].as_array().unwrap().iter().any(|reason| {
            reason["source"] == "catalogPrevalidation"
                && reason["id"] == "catalog.fha.occupancy.primary"
        }),
        "the overlay that suppresses occupancy.primary must disable its mirrored catalog rejection: {streamline}"
    );
    assert!(
        report["summary"]["engineCandidates"].as_u64().unwrap() > 0,
        "the rescinded streamline variant must reach normal evaluation: {report}"
    );
}

#[tokio::test]
async fn prevalidated_rows_are_omitted_before_evaluation_when_ineligibility_detail_is_unneeded() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["property"]["occupancy"] = json!("investment");
    facts["loan"]["purpose"] = json!("cashOutRefi");
    let mut included = search_request_v2(facts.clone());
    included["constraints"] = json!({
        "products": ["FHA30", "USDA30"],
        "executionPaths": ["manual"]
    });
    let (_, detailed_bytes, detailed_status, detailed_report) = post_measure(&app, included).await;
    assert_eq!(detailed_status, StatusCode::OK);

    let mut omitted = search_request_v2(facts);
    omitted["includeIneligible"] = json!(false);
    omitted["constraints"] = json!({
        "products": ["FHA30", "USDA30"],
        "executionPaths": ["manual"]
    });
    let (_, lean_bytes, lean_status, lean_report) = post_measure(&app, omitted).await;
    assert_eq!(lean_status, StatusCode::OK);

    // The exact fhaStreamline variant can rescind the mirrored occupancy
    // failure, so it must remain on the normal decision path even though its
    // own program rules ultimately reject this cash-out/manual scenario. All
    // other rows are conclusively catalog-rejected before evaluation.
    assert_eq!(detailed_report["summary"]["engineCandidates"], 1);
    assert_eq!(
        lean_report["summary"]["engineCandidates"],
        detailed_report["summary"]["engineCandidates"]
    );
    assert!(
        detailed_report["summary"]["catalogPrevalidatedRows"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(lean_report["summary"]["returned"], 0);
    assert_eq!(lean_report["results"].as_array().unwrap().len(), 0);
    assert!(
        lean_report["summary"]["ineligible"].as_u64().unwrap() > 0,
        "filtered catalog failures still count as ineligible candidates: {lean_report}"
    );
    assert_eq!(
        lean_report["summary"]["catalogPrevalidatedRows"],
        detailed_report["summary"]["catalogPrevalidatedRows"]
    );
    assert!(
        lean_bytes < detailed_bytes,
        "omitting detailed prevalidated rows should reduce response size ({} !< {})",
        lean_bytes,
        detailed_bytes
    );
}

#[tokio::test]
async fn strict_eligible_only_fast_fail_skips_product_evaluation_only_when_overlays_cannot_rescue()
{
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["borrower"]["creditScore"] = json!(500);
    let mut request = search_request(facts);
    request["includeIneligible"] = json!(false);
    request["constraints"] = json!({
        "products": ["FNMA30"],
        "executionPaths": ["manual"]
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert_eq!(report["summary"]["catalogPrevalidatedRows"], 0);
    assert_eq!(report["summary"]["engineCandidates"], 1);
    assert_eq!(
        report["summary"]["mainEvalInvocations"], 1,
        "the base decision still runs once: {report}"
    );
    assert_eq!(
        report["summary"]["fastFailProductSkips"], 1,
        "the already-proven product row should skip its product artifact in strict eligible-only mode: {report}"
    );
    assert_eq!(
        report["summary"]["decisionEvalInvocations"], 1,
        "one base invocation plus one skipped product should perform only one artifact evaluation: {report}"
    );
    assert_eq!(report["summary"]["returned"], 0);
}

#[tokio::test]
async fn strict_eligible_only_fast_fail_is_disabled_when_an_overlay_can_rescind_base_failure() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut facts = common_refinance();
    facts["loan"]["purpose"] = json!("streamlineRefi");
    facts["loan"]["ltv"] = json!(110.0);
    let mut request = search_request_v2(facts);
    request["includeIneligible"] = json!(false);
    request["constraints"] = json!({
        "products": ["FHA30"],
        "executionPaths": ["manual"]
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;

    assert!(
        report["summary"]["candidatesEvaluated"].as_u64().unwrap() > 0,
        "FHA streamline variants should still expand: {report}"
    );
    assert_eq!(
        report["summary"]["fastFailProductSkips"], 0,
        "an overlay that suppresses ltv.max makes group-level fast-fail unsafe: {report}"
    );
    assert!(
        report["summary"]["decisionEvalInvocations"]
            .as_u64()
            .unwrap()
            > report["summary"]["mainEvalInvocations"].as_u64().unwrap(),
        "base plus product artifacts must still execute when rescue is possible: {report}"
    );
}

#[tokio::test]
async fn prevalidation_is_conservative_and_matches_unoptimized_rows_in_strict_and_conditional_modes(
) {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    insert_prevalidation_parity_fixtures(&pool).await;

    let mut facts = common_refinance();
    facts["loan"]["purpose"] = json!("purchase");
    facts["property"]["occupancy"] = json!("secondHome");
    let constraints = json!({
        "products": ["PVVA30", "PVVA30C"],
        "executionPaths": ["manual"]
    });

    for mode in ["strict", "conditional"] {
        let mut request = search_request_v2(facts.clone());
        request["mode"] = json!(mode);
        request["constraints"] = constraints.clone();
        let report = post(&app, "/api/evaluate/product-search", request).await;
        let rows = report["results"].as_array().unwrap();
        let prevalidated = rows
            .iter()
            .filter(|row| row["product"]["code"] == "PVVA30")
            .collect::<Vec<_>>();
        let control = rows
            .iter()
            .filter(|row| row["product"]["code"] == "PVVA30C")
            .collect::<Vec<_>>();
        assert_eq!(prevalidated.len(), control.len());
        assert!(prevalidated.iter().all(|row| {
            row["status"] == "ineligible"
                && row["reasons"].as_array().unwrap().iter().any(|reason| {
                    reason["source"] == "catalogPrevalidation"
                        && reason["catalogPrevalidation"]["owner"] == "product:PVVA30"
                        && reason["id"] == "catalog.va.occupancy.nonprimary"
                })
        }));
        assert!(control.iter().all(|row| row["status"] == "ineligible"));
        assert_eq!(
            report["summary"]["catalogPrevalidatedRows"].as_u64(),
            Some(prevalidated.len() as u64),
            "only the fixture carrying explicit metadata may be prevalidated in {mode}: {report}"
        );
        assert_eq!(
            report["summary"]["engineCandidates"].as_u64(),
            Some(control.len() as u64)
        );
    }

    facts["property"]
        .as_object_mut()
        .unwrap()
        .remove("occupancy");
    let mut request = search_request_v2(facts);
    request["mode"] = json!("conditional");
    request["constraints"] = constraints;
    let report = post(&app, "/api/evaluate/product-search", request).await;
    assert_eq!(report["summary"]["catalogPrevalidatedRows"], 0);
    assert_eq!(
        report["summary"]["engineCandidates"],
        report["summary"]["candidatesEvaluated"]
    );
    assert!(
        report["summary"]["mainEvalInvocations"].as_u64().unwrap() > 0,
        "missing occupancy must not be converted into a catalog failure: {report}"
    );
}

#[tokio::test]
async fn product_scoped_derivation_makes_payment_and_dti_term_dependent() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["loan"]["amount"] = json!(300000.0);
    facts["loan"].as_object_mut().unwrap().remove("totalDti");
    facts["loan"].as_object_mut().unwrap().remove("dti");
    facts["loan"]["noteRate"] = json!(6.5);
    facts["loan"]["additionalMonthlyHousingCost"] = json!(400.0);
    facts["borrower"]["monthlyIncome"] = json!(6500.0);
    facts["borrower"]["monthlyDebt"] = json!(800.0);
    facts["referenceData"] = json!({
        "source": "county-limit-service",
        "version": "2026-test",
        "countyLoanLimit": 832750.0
    });
    let mut request = search_request(facts);
    request["constraints"] = json!({"products": ["FNMA30", "FNMA15"], "executionPaths": ["du"]});
    request["factOverrides"] = json!({
        "byProduct": {
            "FNMA15": {"loan": {"additionalMonthlyHousingCost": 600.0}}
        }
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let thirty = outcome(&report, "FNMA30:du").expect("FNMA30 row");
    let fifteen = outcome(&report, "FNMA15:du").expect("FNMA15 row");
    let thirty_payment = thirty["executionContext"]["derived"]["principalInterestPayment"]
        .as_f64()
        .expect("30y derived payment");
    let fifteen_payment = fifteen["executionContext"]["derived"]["principalInterestPayment"]
        .as_f64()
        .expect("15y derived payment");
    assert!(fifteen_payment > thirty_payment);
    let thirty_dti = thirty["executionContext"]["derived"]["totalDti"]
        .as_f64()
        .expect("30y derived DTI");
    let fifteen_dti = fifteen["executionContext"]["derived"]["totalDti"]
        .as_f64()
        .expect("15y derived DTI");
    assert!(fifteen_dti > thirty_dti);
    assert!(
        thirty_dti < 50.0,
        "30y fixture should fit DU ratio boundary: {thirty}"
    );
    assert!(
        fifteen_dti > 50.0,
        "15y fixture should cross DU ratio boundary: {fifteen}"
    );
    assert_eq!(thirty["status"], "eligible", "30y row: {thirty}");
    assert_eq!(fifteen["status"], "ineligible", "15y row: {fifteen}");
    assert!(thirty["derivedFacts"]
        .as_array()
        .unwrap()
        .iter()
        .any(|fact| fact["path"] == "loan.totalDti" && fact["source"] == "derived.totalDti"));
    assert!(fifteen["factOverrides"]
        .as_array()
        .unwrap()
        .iter()
        .any(|override_row| override_row["scope"] == "product" && override_row["key"] == "FNMA15"));
    assert!(thirty["factOverrides"]
        .as_array()
        .is_none_or(|overrides| overrides.is_empty()));
    let fifteen_pi = fifteen["executionContext"]["derived"]["principalInterestPayment"]
        .as_f64()
        .unwrap();
    let fifteen_housing = fifteen["executionContext"]["derived"]["proposedHousingPayment"]
        .as_f64()
        .unwrap();
    assert!((fifteen_housing - fifteen_pi - 600.0).abs() < 0.01);
    assert_eq!(
        thirty["executionContext"]["referenceData"]["source"],
        "county-limit-service"
    );
}

#[tokio::test]
async fn structured_underwriting_results_distinguish_supplied_from_assumed() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut supplied = search_request(common_refinance());
    supplied["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    supplied["underwriting"]["byPath"]["du"] = json!({
        "result": {"system": "du", "recommendation": "approveEligible", "source": "supplied"}
    });
    let report = post(&app, "/api/evaluate/product-search", supplied).await;
    let row = outcome(&report, "FNMA30:du").expect("supplied-result row");
    assert_eq!(
        row["executionContext"]["underwriting"]["ausResultSource"],
        "supplied"
    );
    assert!(row["assumptions"].as_array().is_none_or(|assumptions| {
        !assumptions
            .iter()
            .any(|assumption| assumption["path"] == "underwriting.ausRecommendation")
    }));

    let mut assumed = search_request(common_refinance());
    assumed["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    let report = post(&app, "/api/evaluate/product-search", assumed).await;
    let row = outcome(&report, "FNMA30:du").expect("legacy assumed-result row");
    assert_eq!(
        row["executionContext"]["underwriting"]["ausResultSource"],
        "assumed"
    );
    assert!(row["assumptions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|assumption| assumption["path"] == "underwriting.ausRecommendation"));
}

#[tokio::test]
async fn program_fact_overrides_apply_only_to_matching_variant_rows() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut facts = common_refinance();
    facts["borrower"]["amiRatio"] = json!(100.0);
    let mut request = search_request_v2(facts);
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    request["factOverrides"] = json!({
        "byProgram": {
            "homeReady": {"borrower": {"amiRatio": 75.0}}
        }
    });
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let baseline = outcome(&report, "FNMA30:du").expect("baseline row");
    let home_ready = outcome(&report, "FNMA30:du@homeReady").expect("HomeReady row");
    assert!(baseline["factOverrides"]
        .as_array()
        .is_none_or(|overrides| overrides.is_empty()));
    assert!(home_ready["factOverrides"].as_array().unwrap().iter().any(
        |override_row| override_row["scope"] == "program" && override_row["key"] == "homeReady"
    ));
    assert_eq!(
        home_ready["status"], "eligible",
        "program-scoped AMI override must be visible to variant eligibility: {home_ready}"
    );
}

#[tokio::test]
async fn fact_overrides_cannot_rewrite_search_dimensions() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    for (override_value, expected) in [
        (json!({"loan": {"termMonths": 180}}), "termMonths"),
        (
            json!({"borrower": {"amiRatio": "75"}}),
            "invalid factOverrides.byProduct.FNMA30 loan model",
        ),
    ] {
        let mut request = search_request(common_refinance());
        request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
        request["factOverrides"] = json!({
            "byProduct": {"FNMA30": override_value}
        });
        let (status, body) = post_raw(&app, "/api/evaluate/product-search", request).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body["error"]
                .as_str()
                .unwrap_or_default()
                .contains(expected),
            "expected {expected} in {body}"
        );
    }
}

#[tokio::test]
async fn inline_pricing_unpriced_variant_does_not_fail_search() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    let mut request = search_request_v2(common_refinance());
    request["constraints"] = json!({"products": ["FNMA30"], "executionPaths": ["du"]});
    request["pricing"] = json!({"rate": 9.99, "lockTermDays": 30});
    let report = post(&app, "/api/evaluate/product-search", request).await;

    let row = outcome(&report, "FNMA30:du").expect("FNMA30 baseline row");
    assert_eq!(row["status"], "eligible");
    assert_eq!(row["pricing"]["status"], "unpriced");
    assert!(row["pricing"]["reason"]
        .as_str()
        .unwrap_or_default()
        .contains("not on sheet"));
    assert!(report["pricingSummary"]["unpriced"].as_u64().unwrap() >= 1);
}

#[tokio::test]
async fn shopping_profile_returns_compact_rows_and_preserves_audit_profile() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut shopping_request = search_request_v2(common_refinance());
    shopping_request["constraints"] = json!({
        "products": ["FNMA30", "FHLMC30"],
        "executionPaths": ["du", "lpa"]
    });
    shopping_request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    shopping_request["responseProfile"] = json!("shopping");
    shopping_request
        .as_object_mut()
        .unwrap()
        .remove("includeIneligible");
    let shopping = post(
        &app,
        "/api/evaluate/product-search",
        shopping_request.clone(),
    )
    .await;

    assert_eq!(shopping["responseProfile"], "shopping");
    assert_eq!(shopping["executionReduction"], "none");
    assert!(
        shopping.get("groups").is_none(),
        "shopping must omit bulky server groups"
    );
    assert!(
        shopping["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["status"] != "ineligible"),
        "shopping defaults to useful eligible/conditional rows"
    );
    let row = outcome(&shopping, "FNMA30:du").expect("FNMA baseline shopping row");
    assert_eq!(row["product"]["code"], "FNMA30");
    assert_eq!(row["dimensions"]["executionPath"], "du");
    assert!(
        row["variant"].is_object(),
        "exact v2 variant identity remains"
    );
    assert!(
        row["executionContext"].is_object(),
        "exact compact context remains"
    );
    assert_eq!(row["drilldown"]["key"], "FNMA30:du");
    assert_eq!(row["drilldown"]["product"], "FNMA30");
    assert_eq!(row["drilldown"]["executionPath"], "du");
    assert!(row["evidence"]["overlaySources"].as_array().unwrap().len() >= 2);
    assert!(
        row.get("assumptions").is_none(),
        "shopping omits bulky assumption values"
    );
    assert!(
        row.get("derivedFacts").is_none(),
        "shopping omits bulky derived-fact values"
    );
    assert!(row.get("trace").is_none(), "shopping list rows omit traces");
    let adjustments = row["pricing"]["lines"][0]["adjustments"]
        .as_array()
        .unwrap();
    assert!(!adjustments.is_empty());
    assert!(
        adjustments
            .iter()
            .all(|adjustment| adjustment.get("adjustments").is_none()),
        "shopping strips raw matched-cell arrays from the pricing waterfall"
    );
    assert!(
        adjustments
            .iter()
            .any(|adjustment| adjustment.get("matrix").is_some()),
        "matrix-level pricing provenance remains"
    );

    let mut audit_request = shopping_request.clone();
    audit_request["responseProfile"] = json!("audit");
    audit_request["includeIneligible"] = json!(false);
    let audit = post(&app, "/api/evaluate/product-search", audit_request).await;
    assert_eq!(audit["responseProfile"], "audit");
    assert!(
        audit.get("groups").is_some(),
        "audit preserves server groups"
    );
    let audit_row = outcome(&audit, "FNMA30:du").expect("FNMA baseline audit row");
    assert!(
        audit_row.get("assumptions").is_some(),
        "audit retains assumption evidence"
    );
    assert!(
        audit_row.get("evidence").is_none(),
        "compact evidence is shopping-only"
    );
    assert!(
        audit_row.get("drilldown").is_none(),
        "drilldown refs are shopping-only"
    );
    let audit_adjustments = audit_row["pricing"]["lines"][0]["adjustments"]
        .as_array()
        .unwrap();
    assert!(
        audit_adjustments
            .iter()
            .all(|adjustment| adjustment.get("adjustments").is_some()),
        "audit retains raw matched-cell arrays"
    );
    let shopping_len = serde_json::to_string(&shopping).unwrap().len();
    let audit_len = serde_json::to_string(&audit).unwrap().len();
    assert!(
        shopping_len < audit_len,
        "shopping profile should be smaller than audit for the same useful rows ({shopping_len} !< {audit_len})"
    );
}

#[tokio::test]
async fn shopping_best_execution_reduces_mirror_investors_deterministically() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut base_request = search_request_v2(common_refinance());
    base_request["constraints"] = json!({
        "products": ["FNMA30", "FHLMC30"],
        "executionPaths": ["du", "lpa"]
    });
    base_request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    base_request["includeIneligible"] = json!(false);

    let mut audit_request = base_request.clone();
    audit_request["responseProfile"] = json!("audit");
    let audit = post(&app, "/api/evaluate/product-search", audit_request).await;
    let baseline_rows: Vec<&Value> = audit["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            row["dimensions"]["termMonths"] == 360
                && row["dimensions"]["amortization"] == "fixed"
                && row["variant"]["programSet"]
                    .as_array()
                    .is_some_and(|set| set.is_empty())
        })
        .collect();
    assert_eq!(
        baseline_rows.len(),
        2,
        "expected FNMA/FHLMC mirror baseline rows"
    );
    let status_rank = |status: &str| match status {
        "eligible" => 0,
        "conditional" => 1,
        _ => 2,
    };
    let mut expected = baseline_rows[0];
    for row in baseline_rows.iter().skip(1) {
        let left = status_rank(row["status"].as_str().unwrap());
        let right = status_rank(expected["status"].as_str().unwrap());
        let row_price = row["pricing"]["lines"][0]["price"]
            .as_f64()
            .unwrap_or(f64::MIN);
        let expected_price = expected["pricing"]["lines"][0]["price"]
            .as_f64()
            .unwrap_or(f64::MIN);
        let row_wins = left < right
            || (left == right
                && (row_price > expected_price
                    || (row_price == expected_price
                        && row["key"].as_str().unwrap() < expected["key"].as_str().unwrap())));
        if row_wins {
            expected = row;
        }
    }

    let mut shopping_request = base_request.clone();
    shopping_request["responseProfile"] = json!("shopping");
    shopping_request["executionReduction"] = json!("bestExecution");
    let first = post(
        &app,
        "/api/evaluate/product-search",
        shopping_request.clone(),
    )
    .await;
    let second = post(&app, "/api/evaluate/product-search", shopping_request).await;

    assert_eq!(first["executionReduction"], "bestExecution");
    let before = first["summary"]["rowsBeforeExecutionReduction"]
        .as_u64()
        .unwrap();
    let drops = first["summary"]["executionReductionDrops"]
        .as_u64()
        .unwrap();
    let returned = first["summary"]["returned"].as_u64().unwrap();
    assert!(
        before > returned,
        "best execution should reduce comparable rows"
    );
    assert_eq!(before - returned, drops);
    assert!(drops >= 1);

    let empty_set_winners: Vec<&Value> = first["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| {
            row["dimensions"]["termMonths"] == 360
                && row["dimensions"]["amortization"] == "fixed"
                && row["variant"]["programSet"]
                    .as_array()
                    .is_some_and(|set| set.is_empty())
        })
        .collect();
    assert_eq!(
        empty_set_winners.len(),
        1,
        "mirror baseline group must have one winner"
    );
    assert_eq!(empty_set_winners[0]["key"], expected["key"]);
    assert_eq!(
        result_keys(&first),
        result_keys(&second),
        "winner selection must be deterministic"
    );
}

#[tokio::test]
async fn shopping_contract_rejects_miscombined_trace_and_reduction_options() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut audit_reduction = search_request_v2(common_refinance());
    audit_reduction["responseProfile"] = json!("audit");
    audit_reduction["executionReduction"] = json!("bestExecution");
    audit_reduction["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    let (status, body) = post_raw(&app, "/api/evaluate/product-search", audit_reduction).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let mut unpinned = search_request_v2(common_refinance());
    unpinned["responseProfile"] = json!("shopping");
    unpinned["executionReduction"] = json!("bestExecution");
    unpinned["pricing"] = json!({"lockTermDays": 30});
    let (status, body) = post_raw(&app, "/api/evaluate/product-search", unpinned).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");

    let mut traced = search_request_v2(common_refinance());
    traced["responseProfile"] = json!("shopping");
    traced["trace"] = json!(true);
    let (status, body) = post_raw(&app, "/api/evaluate/product-search", traced).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
}

#[tokio::test]
async fn product_search_row_drilldown_recomputes_exact_audit_row() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut shopping_request = search_request_v2(common_refinance());
    shopping_request["constraints"] = json!({
        "products": ["FNMA30"],
        "executionPaths": ["du"]
    });
    shopping_request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    shopping_request["responseProfile"] = json!("shopping");
    shopping_request["mode"] = json!("conditional");
    shopping_request["commonFacts"]["borrower"]["amiRatio"] = json!(75.0);
    shopping_request
        .as_object_mut()
        .unwrap()
        .remove("includeIneligible");
    let shopping = post(
        &app,
        "/api/evaluate/product-search",
        shopping_request.clone(),
    )
    .await;
    let key = shopping["results"][0]["key"]
        .as_str()
        .expect("shopping row key")
        .to_string();

    let detail = post(
        &app,
        "/api/evaluate/product-search/row",
        json!({
            "key": key,
            "search": shopping_request,
            "trace": false
        }),
    )
    .await;
    assert_eq!(detail["key"], key);
    assert_eq!(detail["responseProfile"], "audit");
    assert_eq!(detail["row"]["key"], key);
    assert!(detail["row"]["executionContext"].is_object());
    assert!(
        detail["row"].get("assumptions").is_some(),
        "drilldown restores audit evidence"
    );
    assert!(detail["row"].get("drilldown").is_none());
    assert!(detail["row"].get("evidence").is_none());

    let mut audit_request = shopping_request.clone();
    audit_request["responseProfile"] = json!("audit");
    audit_request["includeIneligible"] = json!(false);
    let audit = post(&app, "/api/evaluate/product-search", audit_request).await;
    let audit_row = outcome(&audit, &key).expect("matching audit row");
    fn without_timing_noise(mut value: Value) -> Value {
        if let Some(object) = value.as_object_mut() {
            object.remove("performance");
            for nested in object.values_mut() {
                let replaced = std::mem::take(nested);
                *nested = without_timing_noise(replaced);
            }
        } else if let Some(items) = value.as_array_mut() {
            for nested in items.iter_mut() {
                let replaced = std::mem::take(nested);
                *nested = without_timing_noise(replaced);
            }
        }
        value
    }
    assert_eq!(
        without_timing_noise(detail["row"].clone()),
        without_timing_noise(audit_row.clone()),
        "drilldown must reproduce the same exact audit row for the same revision/request"
    );

    let traced = post(
        &app,
        "/api/evaluate/product-search/row",
        json!({
            "key": key,
            "search": shopping_request,
            "trace": true
        }),
    )
    .await;
    assert!(
        traced["row"].get("trace").is_some(),
        "trace drilldown returns row trace evidence"
    );

    let variant_key = shopping["results"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|row| {
            let set = row["variant"]["programSet"].as_array()?;
            (!set.is_empty()).then(|| row["key"].as_str().unwrap().to_string())
        })
        .next()
        .expect("conditional shopping rows should include a non-empty program variant");
    assert!(variant_key.contains('@'), "variant key exercises @ parsing");
    let variant_detail = post(
        &app,
        "/api/evaluate/product-search/row",
        json!({
            "key": variant_key,
            "search": shopping_request,
            "trace": false
        }),
    )
    .await;
    assert_eq!(variant_detail["row"]["key"], variant_key);
    assert!(
        variant_detail["row"]["variant"]["programSet"]
            .as_array()
            .is_some_and(|set| !set.is_empty()),
        "variant drilldown preserves exact program-set identity"
    );
}

async fn post_measure(app: &Router, body: Value) -> (f64, usize, StatusCode, Value) {
    let started = std::time::Instant::now();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/evaluate/product-search")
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
    let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    let byte_len = bytes.len();
    let body = serde_json::from_slice(&bytes).unwrap();
    (elapsed_ms, byte_len, status, body)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    let index = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[index]
}

fn benchmark_request(mut request: Value, products: Option<&[&str]>) -> Value {
    request["mode"] = json!("strict");
    request["trace"] = json!(false);
    request["pricing"] = json!({"rate": 6.5, "lockTermDays": 30});
    if let Some(products) = products {
        request["constraints"] = json!({"products": products});
    }
    request
}

/// Phase 14 performance artifact: exercises the real v2 variant-expanded
/// workload rather than a synthetic single-decision loop. The test writes
/// machine-local measurements to target/benchmarks; it intentionally reports
/// rather than asserting wall-clock thresholds because CI hardware varies.
#[tokio::test]
async fn wide_open_variant_expanded_benchmark_artifact() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping product-search benchmark");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;
    insert_second_investor_fixture(&pool).await;

    let perf_products = [
        "FNMA30",
        "FNMA5ARM",
        "FHLMC30",
        "FHLMC5ARM",
        "HVJ30",
        "HVJ7ARM",
    ];
    let perf_request =
        benchmark_request(search_request_v2(common_refinance()), Some(&perf_products));

    // Snapshot/cache behavior: the first request resolves and compiles the
    // draft snapshot; repeated byte-identical requests reuse that warm snapshot.
    let (cold_ms, cold_bytes, cold_status, cold_report) =
        post_measure(&app, perf_request.clone()).await;
    assert_eq!(
        cold_status,
        StatusCode::OK,
        "cold benchmark failed: {cold_report}"
    );
    let mut warm_ms = Vec::new();
    for _ in 0..3 {
        let (ms, _, status, body) = post_measure(&app, perf_request.clone()).await;
        assert_eq!(status, StatusCode::OK, "warm benchmark failed: {body}");
        warm_ms.push(ms);
    }
    warm_ms.sort_by(f64::total_cmp);

    // Sequential latency on subtly varying but realistic requests.
    let mut sequential_ms = Vec::new();
    for i in 0..5 {
        let mut request = perf_request.clone();
        request["commonFacts"]["borrower"]["creditScore"] = json!(740 + i);
        let (ms, _, status, body) = post_measure(&app, request).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "sequential benchmark failed: {body}"
        );
        sequential_ms.push(ms);
    }
    sequential_ms.sort_by(f64::total_cmp);

    // Concurrent latency. The router futures are driven together; engine work
    // itself fans out onto blocking eval workers inside the service.
    let concurrent_started = std::time::Instant::now();
    let concurrent_results = futures::future::join_all((0..4).map(|i| {
        let mut request = perf_request.clone();
        request["commonFacts"]["borrower"]["creditScore"] = json!(740 + i);
        post_measure(&app, request)
    }))
    .await;
    let concurrent_batch_ms = concurrent_started.elapsed().as_secs_f64() * 1000.0;
    let mut concurrent_ms = Vec::new();
    for (ms, _, status, body) in concurrent_results {
        assert_eq!(
            status,
            StatusCode::OK,
            "concurrent benchmark failed: {body}"
        );
        concurrent_ms.push(ms);
    }
    concurrent_ms.sort_by(f64::total_cmp);

    // Variant-expansion cost: v1 keeps one row per product/path; v2 expands
    // compatible optional-program subsets on the same constrained catalog.
    let mut v1_request = perf_request.clone();
    v1_request["version"] = json!(1);
    let (v1_ms, v1_bytes, v1_status, v1_report) = post_measure(&app, v1_request).await;
    assert_eq!(
        v1_status,
        StatusCode::OK,
        "v1 comparison failed: {v1_report}"
    );
    let (v2_ms, v2_bytes, v2_status, v2_report) = post_measure(&app, perf_request.clone()).await;
    assert_eq!(
        v2_status,
        StatusCode::OK,
        "v2 comparison failed: {v2_report}"
    );

    // Response-size cost: compare eligibility-only, pinned-rate inline pricing,
    // and an unpinned single-product ladder without multiplying every wide-open
    // variant by every offered rate.
    let mut eligibility_only = perf_request.clone();
    eligibility_only.as_object_mut().unwrap().remove("pricing");
    let (_, eligibility_only_bytes, status, body) = post_measure(&app, eligibility_only).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "eligibility-only comparison failed: {body}"
    );
    let mut unpinned = benchmark_request(search_request_v2(common_refinance()), Some(&["FNMA30"]));
    unpinned["pricing"] = json!({"lockTermDays": 30});
    let (_, unpinned_single_product_bytes, status, body) = post_measure(&app, unpinned).await;
    assert_eq!(status, StatusCode::OK, "unpinned comparison failed: {body}");

    let mut scenarios = Vec::new();
    let wide_open = benchmark_request(search_request_v2(common_refinance()), None);
    let mut wide_open_filtered = wide_open.clone();
    wide_open_filtered["includeIneligible"] = json!(false);
    scenarios.push(("mixedAgencyConformingRefinanceWideOpen", wide_open));

    let fixed_arm = benchmark_request(
        search_request_v2(common_refinance()),
        Some(&["FNMA30", "FNMA5ARM", "FHLMC30", "FHLMC5ARM"]),
    );
    scenarios.push(("fixedAndArmProgramVariants", fixed_arm));

    let mut government_facts = common_refinance();
    government_facts["loan"]["purpose"] = json!("purchase");
    government_facts["loan"]["baseAmount"] = json!(450000.0);
    government_facts["loan"]["housingExpenseRatio"] = json!(29.0);
    government_facts["loan"]["residualIncome"] = json!(1500.0);
    government_facts["property"]["ruralEligible"] = json!(true);
    government_facts["borrower"]["householdSize"] = json!(4);
    government_facts["borrower"]["amiRatio"] = json!(100.0);
    government_facts["borrower"]["va"] = json!({
        "entitlementAmount": 766550.0,
        "entitlementUsed": 0.0,
        "coeStatus": "confirmed",
        "fundingFeeExempt": false,
        "fundingFeeFirstUse": true
    });
    government_facts["transaction"]["downPaymentPercent"] = json!(20.0);
    government_facts["transaction"]["vaFundingFeeFinanced"] = json!(true);
    government_facts["transaction"]["usdaGuaranteeFeeFinanced"] = json!(true);
    let mut government = benchmark_request(
        search_request_v2(government_facts),
        Some(&["FHA30", "FHA5ARM", "VA30", "VA5ARM", "USDA30"]),
    );
    government["underwriting"]["byPath"]["gus"] = json!({"ausRecommendation": "accept"});
    scenarios.push(("governmentProgramAndPathVariants", government));

    // Phase 3 scaling proof: categorical catalog evidence rejects these rows
    // before any main/product decision invocation. The scenario deliberately
    // mixes product-owned VA evidence with investor-owned Harborview evidence.
    let mut impossible_facts = common_refinance();
    impossible_facts["loan"]["amount"] = json!(2_100_000);
    impossible_facts["loan"]["baseAmount"] = json!(2_100_000);
    impossible_facts["borrower"]["va"] = json!({"coeStatus": "notConfirmed"});
    let impossible_prevalidated = benchmark_request(
        search_request_v2(impossible_facts),
        Some(&["VA30", "VA5ARM", "HVJ30"]),
    );
    let mut impossible_prevalidated_filtered = impossible_prevalidated.clone();
    impossible_prevalidated_filtered["includeIneligible"] = json!(false);
    scenarios.push((
        "catalogPrevalidatedImpossibleExecutions",
        impossible_prevalidated.clone(),
    ));

    let mut jumbo_facts = common_refinance();
    jumbo_facts["loan"]["amount"] = json!(1_200_000);
    jumbo_facts["borrower"]["creditScore"] = json!(760);
    let jumbo = benchmark_request(
        search_request_v2(jumbo_facts),
        Some(&["HVJ30", "HVJ7ARM", "HVJ30IO"]),
    );
    scenarios.push(("representativeInvestorJumboEconomics", jumbo));

    // Phase 2 scaling proof: TINV30 deliberately has the same nonvolatile
    // execution dimensions as HVJ30 but a different investor and overlay. The
    // shared-base main-rule input collapses to one invocation, while each row
    // still applies its own investor overlay afterward.
    let mut second_investor_facts = common_refinance();
    second_investor_facts["loan"]["type"] = json!("jumbo");
    second_investor_facts["loan"]["amount"] = json!(900000);
    second_investor_facts["loan"]["baseAmount"] = json!(900000);
    second_investor_facts["loan"]["termMonths"] = json!(360);
    second_investor_facts["borrower"]["creditScore"] = json!(710);
    let second_investor = benchmark_request(
        search_request_v2(second_investor_facts),
        Some(&["HVJ30", "TINV30"]),
    );
    scenarios.push(("sharedBaseSecondInvestorExecution", second_investor));

    let (wide_filtered_ms, wide_filtered_bytes, wide_filtered_status, wide_filtered_report) =
        post_measure(&app, wide_open_filtered.clone()).await;
    assert_eq!(
        wide_filtered_status,
        StatusCode::OK,
        "eligible-only wide-open benchmark failed: {wide_filtered_report}"
    );

    // Phase 5 scaling proof (MPE-446): shopping keeps the same evaluation work
    // and useful-row count as audit, but compacts row evidence before
    // serialization. Measure medians because wall time is machine-sensitive;
    // response bytes and row/reduction counters are the durable evidence.
    let mut wide_shopping = wide_open_filtered.clone();
    wide_shopping["responseProfile"] = json!("shopping");
    let mut wide_shopping_ms = Vec::new();
    let mut wide_shopping_bytes = 0usize;
    let mut wide_shopping_report = json!(null);
    for _ in 0..3 {
        let (ms, bytes, status, body) = post_measure(&app, wide_shopping.clone()).await;
        assert_eq!(status, StatusCode::OK, "shopping benchmark failed: {body}");
        wide_shopping_ms.push(ms);
        wide_shopping_bytes = bytes;
        wide_shopping_report = body;
    }
    wide_shopping_ms.sort_by(f64::total_cmp);
    assert_eq!(
        wide_shopping_report["summary"]["returned"], wide_filtered_report["summary"]["returned"],
        "shopping and audit must return the same useful rows before optional reduction"
    );
    assert!(
        wide_shopping_bytes <= 300 * 1024,
        "canonical wide-open shopping response must stay at or below 300 KiB, got {wide_shopping_bytes}"
    );
    assert!(
        wide_shopping_bytes < wide_filtered_bytes,
        "shopping response should shrink versus eligible-only audit ({} !< {})",
        wide_shopping_bytes,
        wide_filtered_bytes
    );

    let mut wide_reduction = wide_shopping.clone();
    wide_reduction["executionReduction"] = json!("bestExecution");
    let mut wide_reduction_ms = Vec::new();
    let mut wide_reduction_bytes = 0usize;
    let mut wide_reduction_report = json!(null);
    for _ in 0..3 {
        let (ms, bytes, status, body) = post_measure(&app, wide_reduction.clone()).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "best-execution benchmark failed: {body}"
        );
        wide_reduction_ms.push(ms);
        wide_reduction_bytes = bytes;
        wide_reduction_report = body;
    }
    wide_reduction_ms.sort_by(f64::total_cmp);
    let before_reduction = wide_reduction_report["summary"]["rowsBeforeExecutionReduction"]
        .as_u64()
        .expect("rowsBeforeExecutionReduction counter");
    let reduction_drops = wide_reduction_report["summary"]["executionReductionDrops"]
        .as_u64()
        .expect("executionReductionDrops counter");
    assert!(
        reduction_drops >= 1,
        "wide-open mirror-investor catalog should exercise deterministic reduction"
    );
    assert_eq!(
        before_reduction - reduction_drops,
        wide_reduction_report["summary"]["returned"]
            .as_u64()
            .expect("returned counter")
    );

    // Phase 4 scaling proof (MPE-445): the decision spine runs on bounded
    // workers with exactly one current-thread runtime per worker. Wide-open
    // search expands hundreds of rows but runtime creation must track host
    // parallelism, never the expanded row count.
    let host_parallelism = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let eval_workers = wide_filtered_report["summary"]["evalWorkers"]
        .as_u64()
        .expect("evalWorkers counter") as usize;
    let eval_runtimes = wide_filtered_report["summary"]["evalRuntimes"]
        .as_u64()
        .expect("evalRuntimes counter") as usize;
    let main_invocations = wide_filtered_report["summary"]["mainEvalInvocations"]
        .as_u64()
        .expect("mainEvalInvocations counter") as usize;
    assert!(
        main_invocations >= 20,
        "wide-open benchmark should still exercise many distinct rule inputs, got {main_invocations}"
    );
    assert_eq!(
        eval_workers, eval_runtimes,
        "exactly one runtime per worker: {eval_workers} workers vs {eval_runtimes} runtimes"
    );
    assert!(
        eval_runtimes <= host_parallelism,
        "runtimes bounded by host parallelism {host_parallelism}, got {eval_runtimes}"
    );
    assert!(
        eval_runtimes <= main_invocations,
        "runtimes ({eval_runtimes}) never exceed distinct rule inputs ({main_invocations})"
    );
    // Non-linear scaling proof: expanded engine rows outnumber distinct rule
    // inputs many times over in this catalog, and runtimes never exceed the
    // distinct-input count — so hundreds of expanded rows execute on at most
    // a few dozen runtimes regardless of row count growth.
    let engine_candidates = wide_filtered_report["summary"]["engineCandidates"]
        .as_u64()
        .expect("engineCandidates counter") as usize;
    assert!(
        engine_candidates >= main_invocations * 3,
        "wide-open engine rows ({engine_candidates}) should far exceed distinct rule inputs ({main_invocations}); \
         with runtimes capped at {eval_runtimes} the spine no longer scales linearly with rows"
    );

    // Measure the explicit catalog-prevalidation detailed/lean pair as a
    // median rather than relying on one noisy serialization sample. Both
    // shapes skip the decision spine; the lean shape additionally omits the
    // ineligible rows before materialization.
    let mut impossible_detailed_ms = Vec::new();
    let mut impossible_detailed_bytes = 0usize;
    let mut impossible_detailed_report = json!(null);
    for _ in 0..3 {
        let (ms, bytes, status, body) = post_measure(&app, impossible_prevalidated.clone()).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "detailed prevalidation benchmark failed: {body}"
        );
        impossible_detailed_ms.push(ms);
        impossible_detailed_bytes = bytes;
        impossible_detailed_report = body;
    }
    impossible_detailed_ms.sort_by(f64::total_cmp);
    let mut impossible_filtered_ms = Vec::new();
    let mut impossible_filtered_bytes = 0usize;
    let mut impossible_filtered_report = json!(null);
    for _ in 0..3 {
        let (ms, bytes, status, body) =
            post_measure(&app, impossible_prevalidated_filtered.clone()).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "eligible-only prevalidation benchmark failed: {body}"
        );
        impossible_filtered_ms.push(ms);
        impossible_filtered_bytes = bytes;
        impossible_filtered_report = body;
    }
    impossible_filtered_ms.sort_by(f64::total_cmp);
    assert_eq!(
        impossible_detailed_report["summary"]["catalogPrevalidatedRows"],
        impossible_detailed_report["summary"]["candidatesEvaluated"]
    );
    assert_eq!(
        impossible_filtered_report["summary"]["catalogPrevalidatedRows"],
        impossible_filtered_report["summary"]["candidatesEvaluated"]
    );
    assert_eq!(impossible_filtered_report["summary"]["returned"], 0);
    assert!(
        impossible_filtered_bytes < impossible_detailed_bytes,
        "eligible-only prevalidation bytes should shrink ({} !< {})",
        impossible_filtered_bytes,
        impossible_detailed_bytes
    );

    // Canonical matrix: constrained shopping. The perf catalog constraint is
    // the integration shape loan officers actually use; measure the lean
    // profile byte/latency cost against the audit default on identical work.
    let mut constrained_shopping = perf_request.clone();
    constrained_shopping["responseProfile"] = json!("shopping");
    let mut constrained_shopping_ms = Vec::new();
    let mut constrained_shopping_bytes = 0usize;
    let mut constrained_shopping_report = json!(null);
    for _ in 0..3 {
        let (ms, bytes, status, body) = post_measure(&app, constrained_shopping.clone()).await;
        assert_eq!(
            status,
            StatusCode::OK,
            "constrained shopping benchmark failed: {body}"
        );
        constrained_shopping_ms.push(ms);
        constrained_shopping_bytes = bytes;
        constrained_shopping_report = body;
    }
    constrained_shopping_ms.sort_by(f64::total_cmp);
    assert!(
        constrained_shopping_bytes < v2_bytes,
        "constrained shopping ({} bytes) should beat constrained audit ({} bytes)",
        constrained_shopping_bytes,
        v2_bytes
    );

    let mut scenario_measurements = Vec::new();
    for (name, request) in scenarios {
        let (ms, bytes, status, body) = post_measure(&app, request).await;
        assert_eq!(status, StatusCode::OK, "scenario {name} failed: {body}");
        scenario_measurements.push(json!({
            "name": name,
            "wallMs": ms,
            "responseBytes": bytes,
            "candidatesEvaluated": body["summary"]["candidatesEvaluated"],
            "mainEvalInvocations": body["summary"]["mainEvalInvocations"],
            "sharingHits": body["summary"]["sharingHits"],
            "sharingMisses": body["summary"]["sharingMisses"],
            "unsharedRows": body["summary"]["unsharedRows"],
            "catalogPrevalidatedRows": body["summary"]["catalogPrevalidatedRows"],
            "engineCandidates": body["summary"]["engineCandidates"],
            "decisionEvalInvocations": body["summary"]["decisionEvalInvocations"],
            "fastFailProductSkips": body["summary"]["fastFailProductSkips"],
            "evalWorkers": body["summary"]["evalWorkers"],
            "evalRuntimes": body["summary"]["evalRuntimes"],
            "returnedRows": body["summary"]["returned"],
            "eligible": body["summary"]["eligible"],
            "conditional": body["summary"]["conditional"],
            "ineligible": body["summary"]["ineligible"],
            "pricing": body["pricingSummary"],
        }));
    }

    // Phase 6 marginal-cost scaling proof (MPE-447). The pre-scaling
    // architecture charged every expanded row a full explained rule pass on
    // its own runtime. These measurements demonstrate the diminishing marginal
    // cost of the three catalog growth shapes operators actually add:
    // mirror-investor executions, identical-input program variants, and
    // categorically impossible rows. Fixtures insert after every wide-open
    // measurement so catalog counts above stay comparable across phases.

    // (a) Variant scaling curve: rows grow with products x program-variant
    // subsets, but invocations grow only with distinct main-rule inputs.
    let mut variant_curve = Vec::new();
    for products in [
        vec!["FNMA30"],
        vec!["FNMA30", "FNMA5ARM"],
        vec!["FNMA30", "FNMA5ARM", "FHLMC30", "FHLMC5ARM"],
    ] {
        let request = benchmark_request(search_request_v2(common_refinance()), Some(&products));
        let (_, _, status, body) = post_measure(&app, request).await;
        assert_eq!(status, StatusCode::OK, "variant curve failed: {body}");
        variant_curve.push(json!({
            "products": products,
            "rows": body["summary"]["candidatesEvaluated"],
            "mainEvalInvocations": body["summary"]["mainEvalInvocations"],
            "sharingHits": body["summary"]["sharingHits"],
        }));
    }

    // (b) Mirror-investor marginal cost: one investor execution sharing the
    // non-agency jumbo base costs one invocation; adding three more executions
    // with only small investor overlays adds zero invocations.
    let mut mirror_facts = common_refinance();
    mirror_facts["loan"]["type"] = json!("jumbo");
    mirror_facts["loan"]["amount"] = json!(900000);
    mirror_facts["loan"]["baseAmount"] = json!(900000);
    mirror_facts["loan"]["termMonths"] = json!(360);
    mirror_facts["borrower"]["creditScore"] = json!(730);
    let mirror_single =
        benchmark_request(search_request_v2(mirror_facts.clone()), Some(&["HVJ30"]));
    let (_, _, status, mirror_single_report) = post_measure(&app, mirror_single).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "single-investor marginal benchmark failed: {mirror_single_report}"
    );

    insert_scaling_investor_fixtures(&pool).await;
    let mirror_quad = benchmark_request(
        search_request_v2(mirror_facts),
        Some(&["HVJ30", "SCINV130", "SCINV230", "SCINV330"]),
    );
    let (_, _, status, mirror_quad_report) = post_measure(&app, mirror_quad).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "mirror-investor marginal benchmark failed: {mirror_quad_report}"
    );
    let single_rows = mirror_single_report["summary"]["candidatesEvaluated"]
        .as_u64()
        .expect("single rows");
    let single_invocations = mirror_single_report["summary"]["mainEvalInvocations"]
        .as_u64()
        .expect("single invocations");
    let quad_rows = mirror_quad_report["summary"]["candidatesEvaluated"]
        .as_u64()
        .expect("quad rows");
    let quad_invocations = mirror_quad_report["summary"]["mainEvalInvocations"]
        .as_u64()
        .expect("quad invocations");
    assert_eq!(
        single_rows, 1,
        "single-investor rows: {mirror_single_report}"
    );
    assert_eq!(
        quad_rows,
        single_rows + SCALING_INVESTOR_COUNT as u64,
        "mirror-investor rows must grow by exactly the added executions: {mirror_quad_report}"
    );
    assert_eq!(
        quad_invocations, single_invocations,
        "adding mirror investor executions must not add main-rule invocations ({single_invocations} -> {quad_invocations}): {mirror_quad_report}"
    );

    let artifact = json!({
        "schema": "mpex.product-search-benchmark.v2",
        "buildProfile": if cfg!(debug_assertions) { "debug" } else { "release" },
        "workload": {
            "revision": "draft",
            "mode": "strict",
            "pricing": {"rate": 6.5, "lockTermDays": 30},
            "perfProducts": perf_products,
            "notes": "v2 product/path/variant-expanded search with inline exact-context pricing"
        },
        "snapshotCache": {
            "coldMs": cold_ms,
            "coldBytes": cold_bytes,
            "warmMedianMs": percentile(&warm_ms, 0.5),
            "warmP95Ms": percentile(&warm_ms, 0.95)
        },
        "sequential": {
            "iterations": sequential_ms.len(),
            "minMs": sequential_ms[0],
            "medianMs": percentile(&sequential_ms, 0.5),
            "p95Ms": percentile(&sequential_ms, 0.95)
        },
        "concurrent": {
            "requests": concurrent_ms.len(),
            "batchWallMs": concurrent_batch_ms,
            "medianRequestMs": percentile(&concurrent_ms, 0.5),
            "p95RequestMs": percentile(&concurrent_ms, 0.95)
        },
        "variantExpansion": {
            "v1Ms": v1_ms,
            "v1Bytes": v1_bytes,
            "v1Candidates": v1_report["summary"]["candidatesEvaluated"],
            "v1MainEvalInvocations": v1_report["summary"]["mainEvalInvocations"],
            "v1SharingHits": v1_report["summary"]["sharingHits"],
            "v1SharingMisses": v1_report["summary"]["sharingMisses"],
            "v1UnsharedRows": v1_report["summary"]["unsharedRows"],
            "v1CatalogPrevalidatedRows": v1_report["summary"]["catalogPrevalidatedRows"],
            "v1EngineCandidates": v1_report["summary"]["engineCandidates"],
            "v1DecisionEvalInvocations": v1_report["summary"]["decisionEvalInvocations"],
            "v1FastFailProductSkips": v1_report["summary"]["fastFailProductSkips"],
            "v1EvalWorkers": v1_report["summary"]["evalWorkers"],
            "v1EvalRuntimes": v1_report["summary"]["evalRuntimes"],
            "v2Ms": v2_ms,
            "v2Bytes": v2_bytes,
            "v2Candidates": v2_report["summary"]["candidatesEvaluated"],
            "v2MainEvalInvocations": v2_report["summary"]["mainEvalInvocations"],
            "v2SharingHits": v2_report["summary"]["sharingHits"],
            "v2SharingMisses": v2_report["summary"]["sharingMisses"],
            "v2UnsharedRows": v2_report["summary"]["unsharedRows"],
            "v2CatalogPrevalidatedRows": v2_report["summary"]["catalogPrevalidatedRows"],
            "v2EngineCandidates": v2_report["summary"]["engineCandidates"],
            "v2DecisionEvalInvocations": v2_report["summary"]["decisionEvalInvocations"],
            "v2FastFailProductSkips": v2_report["summary"]["fastFailProductSkips"],
            "v2EvalWorkers": v2_report["summary"]["evalWorkers"],
            "v2EvalRuntimes": v2_report["summary"]["evalRuntimes"]
        },
        "wideOpenEligibleOnly": {
            "wallMs": wide_filtered_ms,
            "responseBytes": wide_filtered_bytes,
            "candidatesEvaluated": wide_filtered_report["summary"]["candidatesEvaluated"],
            "catalogPrevalidatedRows": wide_filtered_report["summary"]["catalogPrevalidatedRows"],
            "engineCandidates": wide_filtered_report["summary"]["engineCandidates"],
            "mainEvalInvocations": wide_filtered_report["summary"]["mainEvalInvocations"],
            "decisionEvalInvocations": wide_filtered_report["summary"]["decisionEvalInvocations"],
            "fastFailProductSkips": wide_filtered_report["summary"]["fastFailProductSkips"],
            "evalWorkers": wide_filtered_report["summary"]["evalWorkers"],
            "evalRuntimes": wide_filtered_report["summary"]["evalRuntimes"],
            "returnedRows": wide_filtered_report["summary"]["returned"]
        },
        "wideOpenShopping": {
            "medianMs": percentile(&wide_shopping_ms, 0.5),
            "p95Ms": percentile(&wide_shopping_ms, 0.95),
            "responseBytes": wide_shopping_bytes,
            "returnedRows": wide_shopping_report["summary"]["returned"],
            "auditEligibleOnlyBytes": wide_filtered_bytes,
            "bytesSavedVsAudit": wide_filtered_bytes - wide_shopping_bytes,
            "candidatesEvaluated": wide_shopping_report["summary"]["candidatesEvaluated"],
            "engineCandidates": wide_shopping_report["summary"]["engineCandidates"]
        },
        "wideOpenBestExecution": {
            "medianMs": percentile(&wide_reduction_ms, 0.5),
            "p95Ms": percentile(&wide_reduction_ms, 0.95),
            "responseBytes": wide_reduction_bytes,
            "rowsBeforeExecutionReduction": before_reduction,
            "executionReductionDrops": reduction_drops,
            "returnedRows": wide_reduction_report["summary"]["returned"]
        },
        "catalogPrevalidatedEligibleOnly": {
            "detailedMedianMs": percentile(&impossible_detailed_ms, 0.5),
            "filteredMedianMs": percentile(&impossible_filtered_ms, 0.5),
            "wallDeltaMs": percentile(&impossible_detailed_ms, 0.5) - percentile(&impossible_filtered_ms, 0.5),
            "detailedBytes": impossible_detailed_bytes,
            "filteredBytes": impossible_filtered_bytes,
            "responseBytesDelta": impossible_detailed_bytes - impossible_filtered_bytes,
            "detailedReturnedRows": impossible_detailed_report["summary"]["returned"],
            "filteredReturnedRows": impossible_filtered_report["summary"]["returned"],
            "catalogPrevalidatedRows": impossible_filtered_report["summary"]["catalogPrevalidatedRows"],
            "engineCandidates": impossible_filtered_report["summary"]["engineCandidates"]
        },
        "responseSize": {
            "eligibilityOnlyBytes": eligibility_only_bytes,
            "pinnedInlinePricingBytes": v2_bytes,
            "unpinnedSingleProductBytes": unpinned_single_product_bytes
        },
        "constrainedShopping": {
            "medianMs": percentile(&constrained_shopping_ms, 0.5),
            "p95Ms": percentile(&constrained_shopping_ms, 0.95),
            "responseBytes": constrained_shopping_bytes,
            "auditBytes": v2_bytes,
            "bytesSavedVsAudit": v2_bytes - constrained_shopping_bytes,
            "returnedRows": constrained_shopping_report["summary"]["returned"]
        },
        "marginalCost": {
            "mirrorInvestorExecution": {
                "singleInvestorRows": single_rows,
                "singleInvestorInvocations": single_invocations,
                "fourInvestorRows": quad_rows,
                "fourInvestorInvocations": quad_invocations,
                "addedExecutions": SCALING_INVESTOR_COUNT,
                "addedInvocations": quad_invocations - single_invocations,
                "sharingHits": mirror_quad_report["summary"]["sharingHits"]
            },
            "identicalInputProgramVariants": variant_curve,
            "categoricallyImpossibleRows": {
                "candidatesEvaluated": impossible_filtered_report["summary"]["candidatesEvaluated"],
                "catalogPrevalidatedRows": impossible_filtered_report["summary"]["catalogPrevalidatedRows"],
                "engineCandidates": impossible_filtered_report["summary"]["engineCandidates"],
                "mainEvalInvocations": impossible_filtered_report["summary"]["mainEvalInvocations"],
                "evalRuntimes": impossible_filtered_report["summary"]["evalRuntimes"]
            }
        },
        "baseline": {
            "provenance": "docs/benchmarks/product-search-phase14.json as committed in cc4b0e6 (pre-megaplan, before Phases 1-5); counters did not exist pre-scaling, so invocation/runtime figures are structural inferences",
            "workload": "same canonical wide-open mixed-agency refinance, draft snapshot, strict mode, inline pricing 6.5/30",
            "wideOpen": {
                "wallMs": 353.7548,
                "responseBytes": 1111918,
                "candidatesEvaluated": 408,
                "returnedRows": 408,
                "inferredMainEvalInvocations": 408,
                "inferredEvalRuntimes": 408,
                "inferenceNote": "every expanded row ran its own fully explained rule pass on its own current-thread runtime; no sharing, no prevalidation, no bounded workers"
            },
            "constrainedV2": {
                "wallMs": 61.2472,
                "responseBytes": 195626,
                "candidatesEvaluated": 66
            },
            "sequential": {"medianMs": 59.7028, "p95Ms": 60.3665},
            "concurrent": {"batchWallMs": 307.5865, "medianRequestMs": 278.7179}
        },
        "scenarios": scenario_measurements
    });
    let dir = std::path::Path::new("target/benchmarks");
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(
        dir.join("product-search-scaling.json"),
        serde_json::to_string_pretty(&artifact).unwrap(),
    )
    .unwrap();
    eprintln!(
        "product-search benchmark: sequential median {:.2} ms p95 {:.2} ms; concurrent batch {:.2} ms; artifact target/benchmarks/product-search-scaling.json",
        percentile(&sequential_ms, 0.5),
        percentile(&sequential_ms, 0.95),
        concurrent_batch_ms
    );
    cleanup_scaling_investor_fixtures(&pool).await;
    cleanup_second_investor_fixture(&pool).await;
}
