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
        "INSERT INTO products (code, name, loan_type, amortization, term_months,
                               description, active, catalog_lane)
         VALUES ('LANETEST', 'Catalog lane fixture', 'conventional', 'fixed', 360,
                 'regression fixture', true, 'test')
         ON CONFLICT (code) DO UPDATE SET catalog_lane = 'test', active = true",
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
