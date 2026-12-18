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
                 "termMonths": 360, "amortization": "fixed", "ltv": 96.0, "dti": 36, "totalDti": 36, "housingExpenseRatio": 24, "units": 1},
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
        "SELECT count(*) FROM product_versions WHERE status = 'draft' AND spec->>'agency' IN ('fnma','fhlmc','gnma-fha','gnma-va','gnma-usda')",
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
        "fha247",
        "fha248",
        "vaStandard",
        "vaIrrrl",
        "vaEem",
        "usda502",
        "usdaStreamline",
        "usdaNonStreamlinedRefi",
        "usdaStreamlinedRefi",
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

// ---------------------------------------------------------------------------
// MPE-420 Phase 8: Freddie Mac Exhibit 19/19A pricing goldens.
// Sources: Exhibit 19, Credit Fees (settlement dates on/after 2026-10-01,
// Bulletin 2026-15); Exhibit 19A, Credit Fee Cap Eligibility Criteria.

fn fhlmc_price_loan(purpose: &str) -> Value {
    json!({
        "loan": {"purpose": purpose, "type": "conventional", "amount": 350000,
                 "termMonths": 360, "amortization": "fixed", "ltv": 80.0, "cltv": 80.0,
                 "tltv": 80.0, "hcltv": 80.0, "dti": 36, "totalDti": 36, "units": 1},
        "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
        "borrower": {"creditScore": 740, "amiRatio": 105, "firstTimeBuyer": false},
        "scenario": {"lockTermDays": 30}
    })
}

#[tokio::test]
async fn fhlmc_credit_ltv_pricing_matches_exhibit_19_base_grids() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Purchase base grid bands (Exhibit 19 page 4).
    for (credit_score, ltv, expected_fee) in [
        (740, 80.0, -0.875),
        (780, 80.0, -0.375),
        (640, 95.0, -1.875),
    ] {
        let mut facts = fhlmc_price_loan("purchase");
        facts["borrower"]["creditScore"] = json!(credit_score);
        facts["loan"]["ltv"] = json!(ltv);
        facts["loan"]["cltv"] = json!(ltv);
        facts["loan"]["tltv"] = json!(ltv);
        facts["loan"]["hcltv"] = json!(ltv);
        let report = price_fnma(&app, facts, &["FHLMC30"]).await;
        let line = priced_line(&report, "FHLMC30");
        assert_eq!(
            matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["value"],
            json!(expected_fee)
        );
        assert_close(
            line["price"].as_f64().unwrap(),
            99.0 + expected_fee,
            "purchase price",
        );
    }

    // Mortgages without an Indicator Score are charged the <640 base grid fee.
    let mut no_score = fhlmc_price_loan("purchase");
    no_score["borrower"]
        .as_object_mut()
        .unwrap()
        .remove("creditScore");
    let report = price_fnma(&app, no_score, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["value"],
        json!(-2.75)
    );
    assert_close(line["price"].as_f64().unwrap(), 96.25, "no-score price");

    // The purchase base grid exception is by product type: 10/15-year fixed-rate
    // mortgages are exempt, but a 20-year fixed is chargeable.
    let mut twenty_year = fhlmc_price_loan("purchase");
    twenty_year["loan"]["termMonths"] = json!(240);
    let report = price_fnma(&app, twenty_year, &["FHLMC20"]).await;
    let line = priced_line(&report, "FHLMC20");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["value"],
        json!(-0.875)
    );

    let mut fifteen_year = fhlmc_price_loan("purchase");
    fifteen_year["loan"]["termMonths"] = json!(180);
    let report = price_fnma(&app, fifteen_year, &["FHLMC15"]).await;
    let line = priced_line(&report, "FHLMC15");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["value"],
        json!(0.0)
    );
    assert_close(line["price"].as_f64().unwrap(), 99.0, "15-year price");

    // No cash-out uses its own grid: at 740/80 the fee is 1.125, not the
    // purchase grid's 0.875.
    let report = price_fnma(&app, fhlmc_price_loan("rateTermRefi"), &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.noCashOut")["value"],
        json!(-1.125)
    );
    assert_close(line["price"].as_f64().unwrap(), 97.875, "no cash-out price");

    // Cash-out grid: 740/80 is 2.375 and — unlike purchase/no-cash-out — the
    // grid has no 10/15-year fixed exception.
    let report = price_fnma(&app, fhlmc_price_loan("cashOutRefi"), &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.cashOut")["value"],
        json!(-2.375)
    );

    let mut short_cashout = fhlmc_price_loan("cashOutRefi");
    short_cashout["loan"]["termMonths"] = json!(180);
    let report = price_fnma(&app, short_cashout, &["FHLMC15"]).await;
    let line = priced_line(&report, "FHLMC15");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.cashOut")["value"],
        json!(-2.375)
    );

    // The first cash-out column is explicitly <=30%: exactly 30% prices the
    // first column while 30.01% prices the second.
    let mut boundary = fhlmc_price_loan("cashOutRefi");
    boundary["borrower"]["creditScore"] = json!(720);
    boundary["loan"]["ltv"] = json!(30.0);
    boundary["loan"]["cltv"] = json!(30.0);
    boundary["loan"]["tltv"] = json!(30.0);
    boundary["loan"]["hcltv"] = json!(30.0);
    let report = price_fnma(&app, boundary.clone(), &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.cashOut")["value"],
        json!(-0.375)
    );
    boundary["loan"]["ltv"] = json!(30.01);
    boundary["loan"]["cltv"] = json!(30.01);
    boundary["loan"]["tltv"] = json!(30.01);
    boundary["loan"]["hcltv"] = json!(30.01);
    let report = price_fnma(&app, boundary, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.cashOut")["value"],
        json!(-0.5)
    );
}

#[tokio::test]
async fn fhlmc_special_attributes_cumulative_and_agency_scoped() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Condo at 75.01-80% adds 0.750 to the 0.875 base fee; fees are cumulative.
    let mut condo = fhlmc_price_loan("purchase");
    condo["property"]["type"] = json!("condo");
    let report = price_fnma(&app, condo, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.standard")["value"],
        json!(-0.75)
    );
    assert_close(
        line["adjustmentTotal"].as_f64().unwrap(),
        -1.625,
        "condo total",
    );
    assert_close(line["price"].as_f64().unwrap(), 97.375, "condo price");

    // Investment and second-home rows share the same LTV-graded grid.
    for occupancy in ["investment", "secondHome"] {
        let mut facts = fhlmc_price_loan("purchase");
        facts["property"]["occupancy"] = json!(occupancy);
        let report = price_fnma(&app, facts, &["FHLMC30"]).await;
        let line = priced_line(&report, "FHLMC30");
        assert_eq!(
            matrix_line(line, "llpa.fhlmc.features.standard")["value"],
            json!(-3.375)
        );
        assert_close(line["price"].as_f64().unwrap(), 94.75, occupancy);
    }

    // Freddie's investment/second-home rows are LTV-graded, unlike a flat fee:
    // at 60% the charge is 1.125, distinct from the 3.375 at 80%.
    let mut investment_low = fhlmc_price_loan("purchase");
    investment_low["property"]["occupancy"] = json!("investment");
    investment_low["loan"]["ltv"] = json!(60.0);
    investment_low["loan"]["cltv"] = json!(60.0);
    investment_low["loan"]["tltv"] = json!(60.0);
    investment_low["loan"]["hcltv"] = json!(60.0);
    let report = price_fnma(&app, investment_low, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.standard")["value"],
        json!(-1.125)
    );

    // Number of units > 1 adds 0.625 at 75.01-80%.
    let mut units = fhlmc_price_loan("purchase");
    units["loan"]["units"] = json!(2);
    let report = price_fnma(&app, units, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.standard")["value"],
        json!(-0.625)
    );

    // Secondary financing fires when TLTV/CLTV exceeds LTV and prices off LTV
    // (Bulletin 2023-1 re-based all credit fees to LTV).
    let mut secondary = fhlmc_price_loan("purchase");
    secondary["loan"]["tltv"] = json!(90.0);
    secondary["loan"]["cltv"] = json!(90.0);
    secondary["loan"]["hcltv"] = json!(90.0);
    let report = price_fnma(&app, secondary, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.standard")["value"],
        json!(-1.125)
    );

    // The ARM fee applies only above 85% LTV: 0.250 at 90.01-95, nothing at 80.
    let mut arm_facts = fhlmc_price_loan("purchase");
    arm_facts["loan"]["ltv"] = json!(95.0);
    arm_facts["loan"]["cltv"] = json!(95.0);
    arm_facts["loan"]["tltv"] = json!(95.0);
    arm_facts["loan"]["hcltv"] = json!(95.0);
    arm_facts["loan"]["amortization"] = json!("arm");
    arm_facts["loan"]["arm"] = json!({"index": "SOFR", "margin": 2.0});
    let report = price_fnma(&app, arm_facts, &["FHLMC5ARM"]).await;
    let line = priced_line(&report, "FHLMC5ARM");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.standard")["value"],
        json!(-0.25)
    );

    let report = price_fnma(&app, fhlmc_price_loan("purchase"), &["FHLMC5ARM"]).await;
    let line = priced_line(&report, "FHLMC5ARM");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.standard")["value"],
        json!(0.0)
    );

    // Cash-out special attributes come from the cash-out grid.
    let mut cashout_condo = fhlmc_price_loan("cashOutRefi");
    cashout_condo["property"]["type"] = json!("condo");
    let report = price_fnma(&app, cashout_condo, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.features.cashOut")["value"],
        json!(-0.75)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        95.875,
        "cash-out condo price",
    );

    // Agency scoping: Freddie matrices never touch FNMA products and vice versa.
    let report = price_fnma(&app, fhlmc_price_loan("purchase"), &["FHLMC30", "FNMA30"]).await;
    let fhlmc_line = priced_line(&report, "FHLMC30");
    let fnma_line = priced_line(&report, "FNMA30");
    // The waterfall lists every evaluated matrix, including inactive zero-value
    // rows; cross-agency scoping means the other agency's matrices never
    // contribute a nonzero value.
    assert!(fhlmc_line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["matrix"].as_str().unwrap_or("").starts_with("llpa.fnma."))
        .all(|a| a["value"].as_f64().unwrap_or(0.0) == 0.0));
    assert!(fnma_line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["matrix"]
            .as_str()
            .unwrap_or("")
            .starts_with("llpa.fhlmc."))
        .all(|a| a["value"].as_f64().unwrap_or(0.0) == 0.0));
    assert_eq!(
        matrix_line(fhlmc_line, "llpa.fhlmc.creditLtv.purchase")["value"],
        json!(-0.875)
    );
    assert_eq!(
        matrix_line(fnma_line, "llpa.fnma.creditLtv.purchase")["value"],
        json!(-0.875)
    );
}

#[tokio::test]
async fn fhlmc_manufactured_choicehome_and_duty_to_serve_cap() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Above 100% AMI the manufactured-homes fee applies: flat 0.500 at any LTV.
    let mut manufactured = fhlmc_price_loan("purchase");
    manufactured["property"]["type"] = json!("manufactured");
    let report = price_fnma(&app, manufactured.clone(), &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.feature.manufacturedHome")["value"],
        json!(-0.5)
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        97.625,
        "manufactured price",
    );

    // CHOICEHome is exempt from the manufactured-homes fee (footnote 7).
    manufactured["scenario"]["programs"] = json!(["choiceHome"]);
    let report = price_fnma(&app, manufactured.clone(), &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    let matrix = matrix_line(line, "llpa.fhlmc.feature.manufacturedHome");
    assert_eq!(matrix["status"], json!("suppressed"));
    assert_eq!(matrix["suppressedBy"], json!("program:choiceHome"));
    assert_close(line["price"].as_f64().unwrap(), 98.125, "CHOICEHome price");

    // At or below 100% AMI a primary-residence manufactured purchase is Duty to
    // Serve cap-eligible: every in-price credit fee is capped at 0.000%.
    let mut dts = fhlmc_price_loan("purchase");
    dts["property"]["type"] = json!("manufactured");
    dts["borrower"]["amiRatio"] = json!(95);
    let report = price_fnma(&app, dts, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["suppressedBy"],
        json!("program:fhlmcDutyToServeCreditFeeCap")
    );
    assert_close(line["price"].as_f64().unwrap(), 99.0, "duty-to-serve price");
}

#[tokio::test]
async fn fhlmc_caps_credits_and_super_conforming_provenance() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    // Home Possible: the 0.000% credit fee cap suppresses all in-price groups
    // with program provenance; firstTimeBuyer false so the FTHB cap cannot
    // take priority.
    let mut hp = fhlmc_price_loan("purchase");
    hp["borrower"]["amiRatio"] = json!(75);
    let report = price_fnma(&app, hp, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["status"],
        json!("suppressed")
    );
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["suppressedBy"],
        json!("program:homePossible")
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        99.0,
        "HomePossible cap price",
    );

    // The VLIP benefit is a fixed-dollar investor credit outside the cap; it
    // does not change note price.
    let mut vlip = fhlmc_price_loan("purchase");
    vlip["borrower"]["amiRatio"] = json!(50);
    vlip["borrower"]["firstTimeBuyer"] = json!(true);
    let report = price_fnma(&app, vlip, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    let credit = cost_line(line, "llpa.fhlmc.credit.homePossibleVlip").expect("VLIP credit");
    assert_eq!(credit["amountUsd"], json!(2500.0));
    assert_eq!(credit["effect"], json!("credit"));
    assert_eq!(credit["program"], json!("program:homePossible"));
    assert_close(line["price"].as_f64().unwrap(), 99.0, "VLIP price");

    // Outside Home Possible, a <=100% AMI first-time-buyer purchase gets the
    // first-time-homebuyer cap with its own provenance.
    let mut fthb = fhlmc_price_loan("purchase");
    fthb["borrower"]["amiRatio"] = json!(95);
    fthb["borrower"]["firstTimeBuyer"] = json!(true);
    let report = price_fnma(&app, fthb, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.purchase")["suppressedBy"],
        json!("program:fhlmcFirstTimeHomebuyerCreditFeeCap")
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        99.0,
        "first-time cap price",
    );

    // Refi Possible has NO credit fee cap in Exhibit 19/19A: standard credit
    // fees apply in full.
    let mut refi = fhlmc_price_loan("rateTermRefi");
    refi["borrower"]["amiRatio"] = json!(100);
    refi["existingLoan"] = json!({"agency": "fhlmc", "monthsSeasoned": 24});
    refi["transaction"]["refinanceBenefit"] =
        json!({"rateReductionPercent": 1.0, "paymentReductionAmount": 150});
    let report = price_fnma(&app, refi, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.creditLtv.noCashOut")["value"],
        json!(-1.125),
        "Refi Possible pays standard credit fees — no cap exists"
    );
    assert_close(
        line["price"].as_f64().unwrap(),
        97.875,
        "RefiPossible price",
    );

    // GreenCHOICE: the $500 credit is a fixed-dollar cost component outside
    // any cap, scoped to the program variant.
    let mut green = fhlmc_price_loan("rateTermRefi");
    green["scenario"]["programs"] = json!(["greenChoice"]);
    let report = price_fnma(&app, green, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    let green_credit =
        cost_line(line, "llpa.fhlmc.credit.greenChoice").expect("GreenCHOICE credit");
    assert_eq!(green_credit["amountUsd"], json!(500.0));
    assert_eq!(green_credit["program"], json!("program:greenChoice"));
    assert_close(line["price"].as_f64().unwrap(), 97.875, "GreenCHOICE price");

    // Super conforming: the real Exhibit 19 rows replace the legacy generic
    // adder. At 75.01-80% the fixed purchase adder is 1.000 and ARM is 2.500.
    let mut high_cost = fhlmc_price_loan("purchase");
    high_cost["loan"]["amount"] = json!(850000);
    let report = price_fnma(&app, high_cost.clone(), &["FHLMC30", "FHLMC7ARM"]).await;
    let fixed = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(fixed, "llpa.fhlmc.superConforming")["value"],
        json!(-1.0)
    );
    assert!(fixed["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .all(|a| a["matrix"] != json!("llpa.highBalance.adder")));
    assert_close(
        fixed["price"].as_f64().unwrap(),
        97.125,
        "super conforming fixed price",
    );

    // Cash-out super conforming uses the cash-out rows: 1.750 fixed at 80%.
    let mut cashout_high = fhlmc_price_loan("cashOutRefi");
    cashout_high["loan"]["amount"] = json!(850000);
    let report = price_fnma(&app, cashout_high, &["FHLMC30"]).await;
    let line = priced_line(&report, "FHLMC30");
    assert_eq!(
        matrix_line(line, "llpa.fhlmc.superConforming")["value"],
        json!(-1.75)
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
    l["transaction"] = json!({"refinanceBenefit": {"netTangibleBenefit": true}});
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
        "SELECT count(*) FROM product_versions WHERE status = 'draft' AND spec->>'agency'='gnma-usda' AND spec->>'amortization'='arm' AND COALESCE((spec->>'active')::boolean, true)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(usda_arm_count, 0, "no USDA ARM curve is seeded");
}

#[tokio::test]
async fn fha_identity_ratio_and_arm_variant_rules_are_source_aligned() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut l = loan("fha", "purchase");
    l["loan"]["ltv"] = json!(90.0);
    l["underwriting"] = json!({"identityOfInterest": true});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": l, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "FHA30").unwrap();
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ltv.max.identityofinterest"));

    let mut excepted = loan("fha", "purchase");
    excepted["loan"]["ltv"] = json!(90.0);
    excepted["underwriting"] =
        json!({"identityOfInterest": true, "identityOfInterestException": "tenantPurchase6Months"});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": excepted, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "FHA30").unwrap();
    assert!(!row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ltv.max.identityofinterest"));

    let mut ratio = loan("fha", "purchase");
    ratio["loan"]["housingExpenseRatio"] = json!(38.0);
    ratio["loan"]["totalDti"] = json!(36.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": ratio, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "FHA30").unwrap();
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ratio.pti.max"));

    let mut total = loan("fha", "purchase");
    total["loan"]["housingExpenseRatio"] = json!(38.0);
    total["underwriting"] = json!({"path": "total", "ausRecommendation": "accept"});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": total, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "FHA30").unwrap();
    assert!(!row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ratio.pti.max"));

    let mut arm = loan("fha", "purchase");
    arm["loan"]["amortization"] = json!("arm");
    arm["loan"]["arm"] = json!({"initialFixedMonths": 84, "index": "SOFR"});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": arm, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "FHA7ARM").unwrap();
    assert!(row["eligible"].as_bool().unwrap(), "FHA7ARM outcome: {row}");
    assert!(outcome(&report, "FHA5ARM").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "arm.fixedmonths"));
}

#[tokio::test]
async fn fha_mip_components_and_section_247_costs_are_transparent() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let report = price_fnma(&app, loan("fha", "purchase"), &["FHA30"]).await;
    let line = priced_line(&report, "FHA30");
    let ufmip = cost_line(line, "llpa.fha.ufmip").expect("ufmip");
    assert_eq!(ufmip["amount"], json!(1.75));
    assert_eq!(ufmip["amountUsd"], json!(6125.0));
    assert_eq!(ufmip["timing"], json!("financed"));
    let annual = cost_line(line, "llpa.fha.annualMipTerm").expect("term annual mip");
    assert_eq!(annual["amount"], json!(0.55));
    assert_close(
        annual["amountUsd"].as_f64().unwrap(),
        1925.0,
        "annual mip dollars",
    );
    assert_eq!(annual["timing"], json!("recurring"));
    assert_eq!(annual["recurrence"], json!("monthly"));

    let mut short = loan("fha", "purchase");
    short["loan"]["termMonths"] = json!(180);
    short["loan"]["ltv"] = json!(80.0);
    let report = price_fnma(&app, short, &["FHA15"]).await;
    let line = priced_line(&report, "FHA15");
    let annual = cost_line(line, "llpa.fha.annualMip11yr").expect("11-year annual mip");
    assert_eq!(annual["amount"], json!(0.15));
    assert_eq!(annual["amountUsd"], json!(525.0));

    let mut s247 = loan("fha", "purchase");
    s247["property"]["state"] = json!("HI");
    s247["property"]["leasehold"] = json!(true);
    s247["transaction"] = json!({"fhaUpfrontMipFinanced": true});
    s247["scenario"]["programs"] = json!(["fha247"]);
    let report = price_fnma(&app, s247, &["FHA30"]).await;
    let line = priced_line(&report, "FHA30");
    assert_eq!(
        matrix_line(line, "llpa.fha.ufmip")["status"],
        json!("suppressed")
    );
    assert!(cost_line(line, "llpa.fha.annualMipTerm").is_none());
    let premium = cost_line(line, "llpa.fha.s247.ufmip.financed").expect("section 247 premium");
    assert_eq!(premium["amount"], json!(3.8));
    assert_eq!(premium["amountUsd"], json!(13300.0));
}

fn va_complete(purpose: &str) -> Value {
    let mut l = loan("va", purpose);
    l["loan"]["baseAmount"] = json!(350000.0);
    l["loan"]["residualIncome"] = json!(1500.0);
    l["borrower"]["householdSize"] = json!(4);
    l["borrower"]["va"] = json!({
        "entitlementAmount": 766550.0,
        "entitlementUsed": 0.0,
        "coeStatus": "confirmed",
        "fundingFeeExempt": false,
        "fundingFeeFirstUse": true
    });
    l["transaction"] = json!({
        "downPaymentPercent": 4.0,
        "vaFundingFeeFinanced": true
    });
    l
}

#[tokio::test]
async fn va_residual_income_table_and_arm_variants_are_source_aligned() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": va_complete("purchase"), "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "VA30").expect("VA30 outcome");
    assert!(row["eligible"].as_bool().unwrap(), "complete VA30: {row}");
    assert!(row["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "vaStandard"));

    // 38 CFR 36.4340 high-balance/South/family-of-four guideline is $1,003.
    let mut short = va_complete("purchase");
    short["loan"]["residualIncome"] = json!(1000.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": short, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "VA30").unwrap();
    assert!(
        row["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == "residual.income.table"),
        "residual shortfall row: {row}"
    );

    // Family-of-one rows are exact table rows, not derived from the family-of-five
    // additional-member formula: high-balance/Northeast is $450.
    let mut single = va_complete("purchase");
    single["property"]["state"] = json!("NY");
    single["borrower"]["householdSize"] = json!(1);
    single["loan"]["residualIncome"] = json!(449.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": single.clone(), "asOf": "draft"}),
    )
    .await;
    assert!(outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "residual.income.table"));

    single["loan"]["residualIncome"] = json!(450.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": single, "asOf": "draft"}),
    )
    .await;
    assert!(!outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "residual.income.table"));

    // The low-balance table begins below $80,000: Northeast/family-of-one is
    // $390 rather than the high-balance $450.
    let mut low_balance = va_complete("purchase");
    low_balance["property"]["state"] = json!("NY");
    low_balance["borrower"]["householdSize"] = json!(1);
    low_balance["loan"]["amount"] = json!(79000.0);
    low_balance["loan"]["baseAmount"] = json!(79000.0);
    low_balance["loan"]["residualIncome"] = json!(389.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": low_balance.clone(), "asOf": "draft"}),
    )
    .await;
    assert!(outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "residual.income.table"));

    low_balance["loan"]["residualIncome"] = json!(390.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": low_balance, "asOf": "draft"}),
    )
    .await;
    assert!(!outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "residual.income.table"));

    // Family size is capped at seven; six in the West high-balance table is
    // $1,117 + $80 = $1,197.
    let mut west = va_complete("purchase");
    west["property"]["state"] = json!("CA");
    west["borrower"]["householdSize"] = json!(6);
    west["loan"]["residualIncome"] = json!(1196.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": west, "asOf": "draft"}),
    )
    .await;
    assert!(outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "residual.income.table"));

    let mut arm = va_complete("purchase");
    arm["loan"]["amortization"] = json!("arm");
    arm["loan"]["arm"] = json!({
        "initialFixedMonths": 84,
        "index": "CMT",
        "margin": 2.0,
        "adjustmentIntervalMonths": 12,
        "initialAdjustmentCapPercent": 2.0,
        "periodicAdjustmentCapPercent": 2.0,
        "lifetimeCapPercent": 6.0
    });
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": arm, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "VA7ARM").expect("VA7ARM outcome");
    assert!(row["eligible"].as_bool().unwrap(), "VA7ARM outcome: {row}");
    assert!(outcome(&report, "VA5ARM").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "arm.fixedmonths"));

    let mut bad_cap = va_complete("purchase");
    bad_cap["loan"]["amortization"] = json!("arm");
    bad_cap["loan"]["arm"] = json!({
        "initialFixedMonths": 36,
        "index": "CMT",
        "margin": 2.0,
        "adjustmentIntervalMonths": 12,
        "initialAdjustmentCapPercent": 2.0,
        "periodicAdjustmentCapPercent": 1.0,
        "lifetimeCapPercent": 5.0
    });
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": bad_cap, "asOf": "draft"}),
    )
    .await;
    assert!(outcome(&report, "VA3ARM").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "arm.initialcap"));
}

#[tokio::test]
async fn va_funding_fee_scenarios_use_explicit_facts_and_base_amount() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let report = price_fnma(&app, va_complete("purchase"), &["VA30"]).await;
    let line = priced_line(&report, "VA30");
    let fee = cost_line(line, "llpa.va.fundingFee").expect("financed funding fee");
    assert_eq!(fee["amount"], json!(2.15));
    assert_eq!(fee["amountUsd"], json!(7525.0));
    assert_eq!(fee["timing"], json!("financed"));
    assert_eq!(fee["basis"], json!("baseLoanAmount"));
    assert!(cost_line(line, "llpa.va.fundingFee.upfront").is_none());

    let mut subsequent = va_complete("purchase");
    subsequent["borrower"]["va"]["fundingFeeFirstUse"] = json!(false);
    let report = price_fnma(&app, subsequent, &["VA30"]).await;
    let fee = cost_line(priced_line(&report, "VA30"), "llpa.va.fundingFee").unwrap();
    assert_eq!(fee["amount"], json!(3.3));
    assert_eq!(fee["amountUsd"], json!(11550.0));

    let mut mid_band = va_complete("purchase");
    mid_band["transaction"]["downPaymentPercent"] = json!(5.0);
    let report = price_fnma(&app, mid_band, &["VA30"]).await;
    assert_eq!(
        cost_line(priced_line(&report, "VA30"), "llpa.va.fundingFee").unwrap()["amount"],
        json!(1.5)
    );

    let mut upfront = va_complete("purchase");
    upfront["transaction"]["vaFundingFeeFinanced"] = json!(false);
    let report = price_fnma(&app, upfront, &["VA30"]).await;
    let line = priced_line(&report, "VA30");
    let fee = cost_line(line, "llpa.va.fundingFee.upfront").expect("upfront funding fee");
    assert_eq!(fee["amount"], json!(2.15));
    assert_eq!(fee["timing"], json!("upfront"));
    assert!(cost_line(line, "llpa.va.fundingFee").is_none());

    let mut exempt = va_complete("purchase");
    exempt["borrower"]["va"]["fundingFeeExempt"] = json!(true);
    exempt["borrower"]["va"]
        .as_object_mut()
        .unwrap()
        .remove("fundingFeeFirstUse");
    exempt["transaction"]
        .as_object_mut()
        .unwrap()
        .remove("downPaymentPercent");
    let report = price_fnma(&app, exempt, &["VA30"]).await;
    assert_eq!(
        cost_line(priced_line(&report, "VA30"), "llpa.va.fundingFee").unwrap()["amount"],
        json!(0.0)
    );

    let mut cashout = va_complete("cashOutRefi");
    cashout["borrower"]["va"]["fundingFeeFirstUse"] = json!(false);
    let report = price_fnma(&app, cashout, &["VA30"]).await;
    assert_eq!(
        cost_line(priced_line(&report, "VA30"), "llpa.va.fundingFee").unwrap()["amount"],
        json!(3.3)
    );

    let mut irrrl = va_complete("streamlineRefi");
    irrrl["existingLoan"] =
        json!({"agency": "va", "monthsSeasoned": 12, "paymentHistory": {"current": true}});
    irrrl["transaction"]["refinanceBenefit"] = json!({
        "netTangibleBenefit": true,
        "recoupmentMonths": 36,
        "rateReductionPercent": 0.75,
        "paymentReductionAmount": 150.0
    });
    let report = price_fnma(&app, irrrl, &["VA30"]).await;
    let fee = cost_line(priced_line(&report, "VA30"), "llpa.vaIrrrl.fundingFee")
        .expect("irrrl funding fee");
    assert_eq!(fee["amount"], json!(0.5));
    assert_eq!(fee["amountUsd"], json!(1750.0));
    assert_eq!(fee["basis"], json!("baseLoanAmount"));
}

#[tokio::test]
async fn va_irrrl_and_eem_program_rules_are_explicit() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut irrrl = va_complete("streamlineRefi");
    irrrl["existingLoan"] =
        json!({"agency": "va", "monthsSeasoned": 12, "paymentHistory": {"current": true}});
    irrrl["transaction"]["refinanceBenefit"] = json!({
        "netTangibleBenefit": true,
        "recoupmentMonths": 24,
        "rateReductionPercent": 0.75,
        "paymentReductionAmount": 150.0
    });
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": irrrl, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "VA30").expect("IRRRL VA30 outcome");
    assert!(row["eligible"].as_bool().unwrap(), "complete IRRRL: {row}");
    assert!(row["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "vaIrrrl"));

    let mut missing_existing = va_complete("streamlineRefi");
    missing_existing["existingLoan"] = json!({});
    missing_existing["transaction"]["refinanceBenefit"] = json!({
        "netTangibleBenefit": true,
        "recoupmentMonths": 24,
        "rateReductionPercent": 0.75,
        "paymentReductionAmount": 150.0
    });
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": missing_existing, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "VA30").unwrap();
    for reason in [
        "input.required.existingloan.agency",
        "input.required.existingloan.monthsseasoned",
        "input.required.existingloan.paymenthistory.current",
    ] {
        assert!(
            row["reasons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["id"] == reason),
            "missing {reason}: {row}"
        );
    }
    for hard in [
        "existingloan.va",
        "refinance.seasoning",
        "refinance.paymenthistory",
    ] {
        assert!(
            !row["reasons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["id"] == hard),
            "unknown existing-loan fact hard-failed as {hard}: {row}"
        );
    }

    let mut bad_recoupment = va_complete("streamlineRefi");
    bad_recoupment["existingLoan"] =
        json!({"agency": "va", "monthsSeasoned": 12, "paymentHistory": {"current": true}});
    bad_recoupment["transaction"]["refinanceBenefit"] = json!({
        "netTangibleBenefit": true,
        "recoupmentMonths": 37,
        "rateReductionPercent": 0.75,
        "paymentReductionAmount": 150.0
    });
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": bad_recoupment, "asOf": "draft"}),
    )
    .await;
    assert!(outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "refinancebenefit.recoupment"));

    let mut eem = va_complete("purchase");
    eem["transaction"]["energyImprovementCost"] = json!(6000.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": eem, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "VA30").expect("EEM VA30 outcome");
    assert!(row["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "vaEem"));
    assert!(row["eligible"].as_bool().unwrap(), "complete EEM: {row}");

    let mut too_costly = va_complete("purchase");
    too_costly["transaction"]["energyImprovementCost"] = json!(6001.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": too_costly, "asOf": "draft"}),
    )
    .await;
    assert!(outcome(&report, "VA30").unwrap()["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "energy.cost.max"));
}

fn usda_complete(purpose: &str) -> Value {
    let mut l = loan("usda", purpose);
    l["loan"]["baseAmount"] = json!(350000.0);
    l["property"]["ruralEligible"] = json!(true);
    l["transaction"] = json!({"usdaGuaranteeFeeFinanced": true});
    l
}

#[tokio::test]
async fn usda_gus_purchase_and_fee_components_are_source_aligned() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut purchase = usda_complete("purchase");
    purchase["underwriting"] = json!({"path": "gus", "ausRecommendation": "accept"});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": purchase.clone(), "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(
        row["eligible"].as_bool().unwrap(),
        "complete GUS accept purchase should be eligible: {row}"
    );
    assert!(row["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "usda502"));

    let report = price_fnma(&app, purchase.clone(), &["USDA30"]).await;
    let line = priced_line(&report, "USDA30");
    let financed = cost_line(line, "llpa.usda.guaranteeFee").expect("financed guarantee fee");
    assert_eq!(financed["amount"], json!(1.0));
    assert_eq!(financed["amountUsd"], json!(3500.0));
    assert_eq!(financed["timing"], json!("financed"));
    assert_eq!(financed["basis"], json!("baseLoanAmount"));
    assert!(cost_line(line, "llpa.usda.guaranteeFee.upfront").is_none());
    let annual = cost_line(line, "llpa.usda.annualFee").expect("annual fee");
    assert_eq!(annual["amount"], json!(0.35));
    assert_close(
        annual["amountUsd"].as_f64().unwrap(),
        1225.0,
        "USDA annual fee dollars",
    );
    assert_eq!(annual["timing"], json!("recurring"));
    assert_eq!(annual["recurrence"], json!("monthly"));

    purchase["transaction"]["usdaGuaranteeFeeFinanced"] = json!(false);
    let report = price_fnma(&app, purchase.clone(), &["USDA30"]).await;
    let line = priced_line(&report, "USDA30");
    assert!(cost_line(line, "llpa.usda.guaranteeFee").is_none());
    let upfront = cost_line(line, "llpa.usda.guaranteeFee.upfront").expect("cash-paid upfront fee");
    assert_eq!(upfront["amount"], json!(1.0));
    assert_eq!(upfront["amountUsd"], json!(3500.0));
    assert_eq!(upfront["timing"], json!("upfront"));

    purchase["loan"]["ltv"] = json!(100.5);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": purchase.clone(), "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ltv.max"));
    purchase["transaction"]["usdaGuaranteeFeeFinanced"] = json!(true);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": purchase, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(
        row["eligible"].as_bool().unwrap(),
        "financed FY 2027 guarantee fee permits 100.5% ltv: {row}"
    );
}

#[tokio::test]
async fn usda_manual_ratio_waiver_boundaries_are_executable() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut manual = usda_complete("purchase");
    manual["underwriting"] = json!({"path": "manual"});
    manual["loan"]["housingExpenseRatio"] = json!(31.0);
    manual["loan"]["totalDti"] = json!(43.0);
    manual["borrower"]["creditScore"] = json!(680);
    manual["underwriting"]["usdaRatioWaiverApproved"] = json!(false);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": manual.clone(), "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    for reason in ["ratio.piti.waiver", "ratio.td.waiver"] {
        assert!(row["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == reason));
    }

    manual["underwriting"]["usdaRatioWaiverApproved"] = json!(true);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": manual.clone(), "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(
        row["eligible"].as_bool().unwrap(),
        "approved waiver should allow 31/43 at credit score 680: {row}"
    );

    manual["loan"]["housingExpenseRatio"] = json!(33.0);
    manual["loan"]["totalDti"] = json!(45.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": manual, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    for reason in ["ratio.piti.max", "ratio.td.max"] {
        assert!(row["reasons"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["id"] == reason));
    }
}

fn usda_refi(refi_type: &str) -> Value {
    let mut l = usda_complete("rateTermRefi");
    l["transaction"]["usdaRefinanceType"] = json!(refi_type);
    l["existingLoan"] = json!({
        "agency": "usda",
        "monthsSeasoned": 12,
        "paymentHistory": {"current": true, "latePayments180Days": 0, "latePayments12Months": 0}
    });
    l
}

#[tokio::test]
async fn usda_refinance_types_and_streamlined_assist_benefit_are_explicit() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    let app = app_with_seed(&pool).await;

    let mut assist = usda_refi("streamlinedAssist");
    assist["loan"]["ltv"] = json!(102.0);
    assist["transaction"]["refinanceBenefit"] =
        json!({"paymentReductionAmount": 50.0, "rateReductionPercent": 0.0});
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": assist.clone(), "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(
        row["eligible"].as_bool().unwrap(),
        "streamlined-assist suppresses ltv/ratio analysis when complete: {row}"
    );
    assert!(row["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|p| p["code"] == "usdaStreamline"));

    assist["transaction"]["refinanceBenefit"]["paymentReductionAmount"] = json!(49.99);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": assist, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "refinance.nettangiblebenefit"));

    let mut streamlined = usda_refi("streamlined");
    streamlined["loan"]["ltv"] = json!(102.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": streamlined, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(
        row["eligible"].as_bool().unwrap(),
        "streamlined refinance does not require a new appraisal/LTV: {row}"
    );

    let nonstreamlined = usda_refi("nonStreamlined");
    let mut high_ltv = nonstreamlined.clone();
    high_ltv["loan"]["ltv"] = json!(102.0);
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": high_ltv, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "ltv.max"));

    let mut non_usda = nonstreamlined;
    non_usda["existingLoan"]["agency"] = json!("fnma");
    let report = post(
        &app,
        "/api/evaluate/eligibility",
        json!({"loan": non_usda, "asOf": "draft"}),
    )
    .await;
    let row = outcome(&report, "USDA30").expect("USDA30 outcome");
    assert!(row["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["id"] == "existingloan.usda"));
}
