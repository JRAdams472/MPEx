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
        "fnmaFirstTimeHomebuyerLlpaWaiver",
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

fn fnma_price_loan(purpose: &str) -> Value {
    json!({
        "loan": {"purpose": purpose, "type": "conventional", "amount": 350000,
                 "termMonths": 360, "amortization": "fixed", "ltv": 80.0, "cltv": 80.0,
                 "hcltv": 80.0, "dti": 36, "totalDti": 36, "units": 1},
        "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
        "borrower": {"creditScore": 740, "amiRatio": 90, "firstTimeBuyer": false},
        "scenario": {"lockTermDays": 30}
    })
}

async fn price_fnma(app: &Router, loan: Value, products: &[&str]) -> Value {
    post(
        app,
        "/api/evaluate/pricing",
        json!({"loan": loan, "products": products, "rate": 6.5, "asOf": "draft"}),
    )
    .await
}

fn priced_line<'a>(report: &'a Value, product: &str) -> &'a Value {
    &report["priced"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["product"]["code"] == json!(product))
        .unwrap_or_else(|| panic!("missing priced product {product}: {report}"))["lines"][0]
}

fn matrix_line<'a>(line: &'a Value, key: &str) -> &'a Value {
    line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["matrix"] == json!(key))
        .unwrap_or_else(|| panic!("missing matrix {key}: {line}"))
}

fn cost_line<'a>(line: &'a Value, key: &str) -> Option<&'a Value> {
    line["costComponents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["matrix"] == json!(key))
}

fn assert_close(actual: f64, expected: f64, label: &str) {
    assert!(
        (actual - expected).abs() < 1e-9,
        "{label}: expected {expected}, got {actual}"
    );
}

#[tokio::test]
async fn fnma_credit_ltv_pricing_matches_2026_09_30_matrix_bands() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    for (credit_score, ltv, expected_llpa) in [
        (740, 80.0, -0.875),
        (780, 80.0, -0.375),
        (640, 95.0, -1.875),
    ] {
        let mut facts = fnma_price_loan("purchase");
        facts["borrower"]["creditScore"] = json!(credit_score);
        facts["loan"]["ltv"] = json!(ltv);
        facts["loan"]["cltv"] = json!(ltv);
        facts["loan"]["hcltv"] = json!(ltv);
        let report = price_fnma(&app, facts, &["FNMA30"]).await;
        let line = priced_line(&report, "FNMA30");
        assert_eq!(
            matrix_line(line, "llpa.fnma.creditLtv.purchase")["value"],
            json!(expected_llpa)
        );
        assert_close(
            line["price"].as_f64().unwrap(),
            99.0 + expected_llpa,
            "purchase price",
        );
    }

    // Loans delivered without a credit score use the lowest credit-score row.
    let mut no_score = fnma_price_loan("purchase");
    no_score["borrower"]
        .as_object_mut()
        .unwrap()
        .remove("creditScore");
    let report = price_fnma(&app, no_score, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.purchase")["value"],
        json!(-2.75)
    );
    assert_close(line["price"].as_f64().unwrap(), 96.25, "no-score price");

    // The official credit-score/LTV grids apply only to terms greater than 15
    // years: a 20-year term is chargeable, while a 15-year term is not.
    let mut twenty_year = fnma_price_loan("purchase");
    twenty_year["loan"]["termMonths"] = json!(240);
    let report = price_fnma(&app, twenty_year, &["FNMA20"]).await;
    let line = priced_line(&report, "FNMA20");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.purchase")["value"],
        json!(-0.875)
    );
    assert_close(line["price"].as_f64().unwrap(), 98.125, "20-year price");

    let mut fifteen_year = fnma_price_loan("purchase");
    fifteen_year["loan"]["termMonths"] = json!(180);
    let report = price_fnma(&app, fifteen_year, &["FNMA15"]).await;
    let line = priced_line(&report, "FNMA15");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.purchase")["value"],
        json!(0.0)
    );
    assert_close(line["price"].as_f64().unwrap(), 99.0, "15-year price");

    let report = price_fnma(&app, fnma_price_loan("rateTermRefi"), &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.rateTerm")["value"],
        json!(-1.125)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        97.875,
        "limited cash-out price",
    );

    let mut short_rate_term = fnma_price_loan("rateTermRefi");
    short_rate_term["loan"]["termMonths"] = json!(180);
    let report = price_fnma(&app, short_rate_term, &["FNMA15"]).await;
    let line = priced_line(&report, "FNMA15");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.rateTerm")["value"],
        json!(0.0)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        99.0,
        "15-year limited cash-out price",
    );

    let report = price_fnma(&app, fnma_price_loan("cashOutRefi"), &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.cashOut")["value"],
        json!(-2.375)
    );
    assert_close(line["price"].as_f64().unwrap(), 96.625, "cash-out price");

    // The cash-out table's first column is explicitly <=30% (unlike the
    // purchase/limited-cash-out printed "<30%" boundary).
    let mut boundary = fnma_price_loan("cashOutRefi");
    boundary["borrower"]["creditScore"] = json!(720);
    boundary["loan"]["ltv"] = json!(30.0);
    boundary["loan"]["cltv"] = json!(30.0);
    boundary["loan"]["hcltv"] = json!(30.0);
    let report = price_fnma(&app, boundary, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.cashOut")["value"],
        json!(-0.375)
    );

    // Unlike purchase and limited cash-out grids, the official cash-out grid
    // applies to all amortization terms, including 15-year terms.
    let mut short_cashout = fnma_price_loan("cashOutRefi");
    short_cashout["loan"]["termMonths"] = json!(180);
    let report = price_fnma(&app, short_cashout, &["FNMA15"]).await;
    let line = priced_line(&report, "FNMA15");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.cashOut")["value"],
        json!(-2.375)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        96.625,
        "short-term cash-out price",
    );
}

#[tokio::test]
async fn fnma_feature_arm_and_high_balance_llpas_are_cumulative() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Condo at 75.01-80% adds 0.750 to the 0.875 credit/LTV LLPA.
    let mut condo = fnma_price_loan("purchase");
    condo["property"]["type"] = json!("condo");
    let report = price_fnma(&app, condo, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.features.standard")["value"],
        json!(-0.75)
    );
    assert_close(
        line["adjustmentTotal"].as_f64().unwrap(),
        -1.625,
        "condo total",
    );
    assert_close(line["price"].as_f64().unwrap(), 97.375, "condo price");

    // Investment and second-home rows use the same 3.375 value at 75.01-80%.
    for occupancy in ["investment", "secondHome"] {
        let mut facts = fnma_price_loan("purchase");
        facts["property"]["occupancy"] = json!(occupancy);
        let report = price_fnma(&app, facts, &["FNMA30"]).await;
        let line = priced_line(&report, "FNMA30");
        assert_eq!(
            matrix_line(line, "llpa.fnma.features.standard")["value"],
            json!(-3.375)
        );
        assert_close(line["price"].as_f64().unwrap(), 94.75, occupancy);
    }

    // Cash-out uses its own published feature table rather than the purchase/
    // limited-cash-out table.
    let mut cashout_condo = fnma_price_loan("cashOutRefi");
    cashout_condo["property"]["type"] = json!("condo");
    let report = price_fnma(&app, cashout_condo, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.features.cashOut")["value"],
        json!(-0.75)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        95.875,
        "cash-out condo price",
    );

    // Two-to-four-unit and subordinate-financing rows are cumulative with credit/LTV.
    let mut units = fnma_price_loan("purchase");
    units["loan"]["units"] = json!(2);
    let report = price_fnma(&app, units, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.features.standard")["value"],
        json!(-0.625)
    );
    assert_close(line["price"].as_f64().unwrap(), 97.5, "two-unit price");

    let mut subordinate = fnma_price_loan("purchase");
    subordinate["loan"]["cltv"] = json!(85.0);
    subordinate["loan"]["hcltv"] = json!(85.0);
    let report = price_fnma(&app, subordinate, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.features.standard")["value"],
        json!(-1.125)
    );
    assert_close(line["price"].as_f64().unwrap(), 97.0, "subordinate price");

    // The ARM feature is product-derived: at 90.01-95% it adds 0.250 to the
    // 0.500 credit/LTV cell for a 740 score, while the fixed product does not.
    let mut arm_facts = fnma_price_loan("purchase");
    arm_facts["loan"]["ltv"] = json!(95.0);
    arm_facts["loan"]["cltv"] = json!(95.0);
    arm_facts["loan"]["hcltv"] = json!(95.0);
    let report = price_fnma(&app, arm_facts, &["FNMA30", "FNMA7ARM"]).await;
    let fixed = priced_line(&report, "FNMA30");
    let arm = priced_line(&report, "FNMA7ARM");
    assert_close(fixed["price"].as_f64().unwrap(), 98.375, "fixed 95% price");
    assert_eq!(
        matrix_line(arm, "llpa.fnma.features.standard")["value"],
        json!(-0.25)
    );
    assert_close(arm["price"].as_f64().unwrap(), 98.125, "ARM 95% price");

    // High-balance is a mandatory overlay matrix. At 75.01-80% the official
    // fixed adder is 1.000 and the ARM adder is 2.500.
    let mut high_balance = fnma_price_loan("purchase");
    high_balance["loan"]["amount"] = json!(850000);
    let report = price_fnma(&app, high_balance, &["FNMA30", "FNMA7ARM"]).await;
    let fixed = priced_line(&report, "FNMA30");
    let arm = priced_line(&report, "FNMA7ARM");
    assert_eq!(
        matrix_line(fixed, "llpa.fnma.highBalance.adder")["value"],
        json!(-1.0)
    );
    assert_eq!(
        matrix_line(fixed, "llpa.fnma.highBalance.adder")["program"],
        json!("program:fnmaHighBalance")
    );
    assert_close(
        fixed["price"].as_f64().unwrap(),
        97.125,
        "high-balance fixed price",
    );
    assert_eq!(
        matrix_line(arm, "llpa.fnma.highBalance.adder")["value"],
        json!(-2.5)
    );
    assert_close(
        arm["price"].as_f64().unwrap(),
        95.625,
        "high-balance ARM price",
    );

    // Cash-out high-balance uses the distinct cash-out fixed adder (1.750 at
    // 75.01-80%) on top of the cash-out credit/LTV grid.
    let mut cashout_high_balance = fnma_price_loan("cashOutRefi");
    cashout_high_balance["loan"]["amount"] = json!(850000);
    let report = price_fnma(&app, cashout_high_balance, &["FNMA30"]).await;
    let fixed = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(fixed, "llpa.fnma.highBalance.adder")["value"],
        json!(-1.75)
    );
    assert_close(
        fixed["price"].as_f64().unwrap(),
        94.875,
        "cash-out high-balance price",
    );
}

#[tokio::test]
async fn fnma_manufactured_home_and_mh_advantage_use_real_suppression() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut manufactured = fnma_price_loan("purchase");
    manufactured["property"]["type"] = json!("manufactured");
    let report = price_fnma(&app, manufactured.clone(), &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.feature.manufacturedHome")["value"],
        json!(-0.5)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        97.625,
        "manufactured price",
    );

    manufactured["scenario"]["programs"] = json!(["mhAdvantage"]);
    let report = price_fnma(&app, manufactured, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    let matrix = matrix_line(line, "llpa.fnma.feature.manufacturedHome");
    assert_eq!(matrix["status"], json!("suppressed"));
    assert_eq!(matrix["suppressedBy"], json!("program:mhAdvantage"));
    assert_close(
        line["price"].as_f64().unwrap(),
        98.125,
        "MH Advantage price",
    );
}

#[tokio::test]
async fn fnma_waivers_and_fixed_dollar_credits_have_component_provenance() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // HomeReady suppresses the real standard LLPA groups. firstTimeBuyer is
    // false here so the independent first-time-buyer waiver cannot take priority.
    let mut home_ready = fnma_price_loan("purchase");
    home_ready["borrower"]["amiRatio"] = json!(75);
    home_ready["borrower"]["housingCounselingComplete"] = json!(true);
    let report = price_fnma(&app, home_ready, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert!(line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["matrix"] == json!("llpa.homeReady.cap"))
        .all(|a| a["status"] == json!("inactive") && a["value"] == json!(0.0)));
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.purchase")["status"],
        json!("suppressed")
    );
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.purchase")["suppressedBy"],
        json!("program:homeReady")
    );
    assert_eq!(
        matrix_line(line, "llpa.fnma.features.standard")["suppressedBy"],
        json!("program:homeReady")
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        99.0,
        "HomeReady waiver price",
    );
    let counseling = cost_line(line, "llpa.fnma.credit.homeReadyHousingCounseling")
        .expect("housing counseling credit");
    assert_eq!(counseling["type"], json!("credit"));
    assert_eq!(counseling["amountUsd"], json!(500.0));
    assert_eq!(counseling["program"], json!("program:homeReady"));

    // The very-low-income first-time-buyer benefit is a real fixed-dollar
    // investor credit. It is economics-only and does not change note price.
    let mut very_low_income = fnma_price_loan("purchase");
    very_low_income["borrower"]["amiRatio"] = json!(50);
    very_low_income["borrower"]["firstTimeBuyer"] = json!(true);
    let report = price_fnma(&app, very_low_income, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    let credit =
        cost_line(line, "llpa.fnma.credit.homeReadyVeryLowIncome").expect("very-low-income credit");
    assert_eq!(credit["amountUsd"], json!(2500.0));
    assert_eq!(credit["effect"], json!("credit"));
    assert_eq!(credit["program"], json!("program:homeReady"));
    assert_close(
        line["price"].as_f64().unwrap(),
        99.0,
        "very-low-income price",
    );

    // Outside HomeReady, the source's first-time-buyer waiver still suppresses
    // standard LLPAs and carries its own provenance.
    let mut first_time = fnma_price_loan("purchase");
    first_time["borrower"]["amiRatio"] = json!(95);
    first_time["borrower"]["firstTimeBuyer"] = json!(true);
    let report = price_fnma(&app, first_time, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    assert_eq!(
        matrix_line(line, "llpa.fnma.creditLtv.purchase")["suppressedBy"],
        json!("program:fnmaFirstTimeHomebuyerLlpaWaiver")
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        99.0,
        "first-time waiver price",
    );

    // HomeStyle Energy's $500 benefit is a fixed-dollar cost component, not a
    // price-point adjustment, and is scoped to the program variant.
    let mut energy = fnma_price_loan("purchase");
    energy["scenario"]["programs"] = json!(["homeStyleEnergy"]);
    let report = price_fnma(&app, energy, &["FNMA30"]).await;
    let line = priced_line(&report, "FNMA30");
    let energy_credit =
        cost_line(line, "llpa.fnma.credit.homeStyleEnergy").expect("HomeStyle Energy credit");
    assert_eq!(energy_credit["amountUsd"], json!(500.0));
    assert_eq!(energy_credit["program"], json!("program:homeStyleEnergy"));
    assert_close(
        line["price"].as_f64().unwrap(),
        98.125,
        "HomeStyle Energy price",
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
