//! Pricing pipeline tests: rate-sheet spec validation runs everywhere; the
//! end-to-end lifecycle (draft → publish → price at two asOf revisions,
//! products filter, memoization) is gated on DATABASE_URL.

use serde_json::{json, Value};

use mpex::rules::rate_sheet::RateSheetSpec;

fn demo_spec() -> Value {
    json!({
        "rates": [6.5, 6.75],
        "lockTerms": [30, 45],
        "prices": {
            "6.5:30": 100.0,
            "6.5:45": 99.75,
            "6.75:30": 99.5,
            "6.75:45": 99.25
        }
    })
}

#[test]
fn spec_parses_and_looks_up_prices() {
    let spec = RateSheetSpec::parse(&demo_spec()).unwrap();
    assert_eq!(spec.price(6.5, 30), Some(100.0));
    assert_eq!(spec.price(6.75, 45), Some(99.25));
    assert_eq!(spec.price(6.5, 60), None, "unlisted term");
    assert_eq!(spec.price(7.0, 30), None, "unlisted rate");
    // "6.50" and 6.5 are the same grid point.
    assert_eq!(spec.price(6.50, 30), Some(100.0));
    assert_eq!(spec.grid().len(), 4);
}

#[test]
fn spec_validation() {
    let mut bad = demo_spec();
    bad["rates"] = json!([]);
    assert!(RateSheetSpec::parse(&bad).is_err(), "empty rates must fail");

    let mut bad = demo_spec();
    bad["prices"]["9.9:30"] = json!(100.0);
    assert!(
        RateSheetSpec::parse(&bad).is_err(),
        "unlisted rate must fail"
    );

    let mut bad = demo_spec();
    bad["prices"]["6.5:7"] = json!(100.0);
    assert!(
        RateSheetSpec::parse(&bad).is_err(),
        "unlisted term must fail"
    );

    let mut bad = demo_spec();
    bad["prices"]["6.5:30"] = json!("par");
    assert!(
        RateSheetSpec::parse(&bad).is_err(),
        "non-numeric price must fail"
    );

    let mut bad = demo_spec();
    bad["prices"]["junk"] = json!(100.0);
    assert!(
        RateSheetSpec::parse(&bad).is_err(),
        "bad key shape must fail"
    );

    let mut bad = demo_spec();
    bad["rates"] = json!([6.5, 6.50]);
    assert!(RateSheetSpec::parse(&bad).is_err(), "dup rate must fail");
}

// ---------------------------------------------------------------------------
// DB-gated lifecycle.
// ---------------------------------------------------------------------------

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use sqlx::PgPool;
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rules::snapshot::SnapshotStore;

const PRODUCT: &str = "P4TEST";
const MATRIX_KEY: &str = "matrix.p4test.llpa";
const SHARED_KEY: &str = "matrix.p4test.shared";

/// Serializes the file's DB-mutating tests: the snapshot fingerprint covers
/// ALL artifact tables, so a parallel test's writes mid-run would invalidate
/// `pricing_lifecycle`'s byte-identical memoization assertion (same reason
/// hardening.rs uses SEED_LOCK).
static WRITE_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!("Bearer {}", testkit::admin_token()),
        )
        .body(match body {
            Some(b) => Body::from(serde_json::to_vec(&b).unwrap()),
            None => Body::empty(),
        })
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn loan() -> Value {
    json!({
        "loan": { "ltv": 81.0 },
        "borrower": { "creditScore": 760 },
        "scenario": { "lockTermDays": 30 }
    })
}

/// Shared LTV/FICO matrix: cells keyed on `loan.rate` prove pricing inputs
/// are injected into the eval context. `value` on the 6.5 line only.
fn llpa_spec(adj: f64) -> Value {
    json!({
        "rows": [{"id": "hi", "expr": "loan.ltv > 80"}],
        "cols": [{"id": "r65", "expr": "loan.rate == 6.5"}],
        "cells": { "hi:r65": adj },
        "op": "sum"
    })
}

/// Shared matrix (no productCode) that hits every priced line. Priority 50
/// + an exclusion group prove waterfall ordering/provenance (MPE-342): the
///   product matrix keeps the default 100, so shared applies first.
fn shared_spec(adj: f64) -> Value {
    json!({
        "rows": [{"id": "all", "expr": "loan.ltv > 0"}],
        "cols": [{"id": "all", "expr": "borrower.creditScore > 0"}],
        "cells": { "all:all": adj },
        "op": "sum",
        "priority": 50,
        "exclusionGroup": "ficoLtv"
    })
}

fn sheet_spec(price65: f64) -> Value {
    json!({
        "rates": [6.5, 6.75],
        "lockTerms": [30],
        "prices": { "6.5:30": price65, "6.75:30": 99.5 }
    })
}

async fn price(app: &Router, req: Value) -> (StatusCode, Value) {
    call(app, "POST", "/api/evaluate/pricing", Some(req)).await
}

#[tokio::test]
async fn pricing_lifecycle() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping pricing lifecycle test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;

    // Clean slate for this test's artifacts.
    for (table, key) in [
        ("matrices", MATRIX_KEY),
        ("matrices", SHARED_KEY),
        ("rate_sheets", PRODUCT),
    ] {
        sqlx::query(&format!("DELETE FROM {table} WHERE key = $1"))
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }
    for table in [
        "overrides",
        "decisions",
        "expressions",
        "matrices",
        "rate_sheets",
        "programs",
        "product_versions",
    ] {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE publication_id IN
             (SELECT id FROM publications WHERE label LIKE 'p4-test-%')"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'p4-test-%'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'P4 Test',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(PRODUCT)
    .execute(&pool)
    .await
    .unwrap();

    let app = api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    });

    // --- Rate sheet CRUD + validation ---------------------------------------
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{PRODUCT}"),
        Some(json!({ "spec": sheet_spec(100.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PUT rate sheet failed: {body}");
    assert_eq!(body["status"], "draft");

    let (status, _) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{PRODUCT}"),
        Some(json!({ "spec": { "rates": [6.5], "lockTerms": [30],
                               "prices": {"7.0:30": 99.0} } })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "bad spec accepted");

    let (status, _) = call(
        &app,
        "PUT",
        "/api/rate-sheets/NOSUCHPRODUCT",
        Some(json!({ "spec": sheet_spec(100.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "unknown product accepted");

    // --- Matrices: product-specific + shared --------------------------------
    let (status, _) = call(
        &app,
        "PUT",
        &format!("/api/matrices/{MATRIX_KEY}"),
        Some(json!({ "kind": "llpa", "productCode": PRODUCT, "spec": llpa_spec(0.25) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        "PUT",
        &format!("/api/matrices/{SHARED_KEY}"),
        Some(json!({ "kind": "llpa", "spec": shared_spec(-0.125) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // --- Publish v1 → price --------------------------------------------------
    let (status, pub_v1) = call(
        &app,
        "POST",
        "/api/publications",
        Some(json!({ "label": "p4-test-v1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "publish v1 failed: {pub_v1}");
    assert!(pub_v1["rateSheets"]
        .as_array()
        .unwrap()
        .contains(&json!(PRODUCT)));
    assert!(pub_v1["matrices"]
        .as_array()
        .unwrap()
        .contains(&json!(MATRIX_KEY)));
    let t1 = pub_v1["publishedAt"].as_str().unwrap().to_string();

    // All-rates pricing: two lines, waterfall = product matrix + shared matrix.
    let (status, body) = price(&app, json!({ "loan": loan(), "products": [PRODUCT] })).await;
    assert_eq!(status, StatusCode::OK, "pricing failed: {body}");
    let priced = body["priced"].as_array().unwrap();
    assert_eq!(priced.len(), 1);
    let lines = priced[0]["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2, "one line per offered rate: {lines:?}");

    // Waterfall values keyed by matrix — the dev DB may carry other shared
    // llpa matrices, so assert our entries plus internal consistency.
    let waterfall_sum = |line: &Value| -> f64 {
        line["adjustments"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|a| a["value"].as_f64())
            .sum()
    };
    let entry = |line: &Value, key: &str| -> Value {
        line["adjustments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["matrix"] == json!(key))
            .cloned()
            .unwrap_or_else(|| panic!("matrix {key} missing from waterfall: {line}"))
    };

    let l65 = lines.iter().find(|l| l["rate"] == json!(6.5)).unwrap();
    assert_eq!(l65["basePrice"], json!(100.0));
    assert_eq!(entry(l65, MATRIX_KEY)["value"], json!(0.25));
    assert_eq!(entry(l65, SHARED_KEY)["value"], json!(-0.125));

    // Waterfall ordering + provenance (MPE-342): shared (priority 50) sorts
    // before the product matrix (default 100); both matched → applied.
    let keys: Vec<&str> = l65["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|a| a["matrix"].as_str())
        .collect();
    let shared_pos = keys.iter().position(|k| *k == SHARED_KEY).unwrap();
    let prod_pos = keys.iter().position(|k| *k == MATRIX_KEY).unwrap();
    assert!(
        shared_pos < prod_pos,
        "priority 50 must apply before priority 100: {keys:?}"
    );
    assert_eq!(entry(l65, SHARED_KEY)["priority"], json!(50));
    assert_eq!(entry(l65, SHARED_KEY)["exclusionGroup"], json!("ficoLtv"));
    assert_eq!(entry(l65, SHARED_KEY)["status"], json!("applied"));
    assert_eq!(entry(l65, MATRIX_KEY)["status"], json!("applied"));
    assert_eq!(entry(l65, MATRIX_KEY)["priority"], json!(100));
    let total = l65["adjustmentTotal"].as_f64().unwrap();
    assert!((total - waterfall_sum(l65)).abs() < 1e-9);
    assert!((l65["price"].as_f64().unwrap() - (100.0 + total)).abs() < 1e-9);

    let l675 = lines.iter().find(|l| l["rate"] == json!(6.75)).unwrap();
    // rate==6.5 cell misses here → the product matrix contributes 0 and is
    // inactive in the waterfall; the shared matrix still applies.
    assert_eq!(entry(l675, MATRIX_KEY)["status"], json!("inactive"));
    assert_eq!(entry(l675, SHARED_KEY)["status"], json!("applied"));
    assert_eq!(entry(l675, MATRIX_KEY)["value"], json!(0.0));
    assert_eq!(entry(l675, SHARED_KEY)["value"], json!(-0.125));
    assert_eq!(l675["basePrice"], json!(99.5));

    // Pinned rate + unknown product in the same request.
    let (status, body) = price(
        &app,
        json!({ "loan": loan(), "products": [PRODUCT, "NOPE"], "rate": 6.5 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pricing failed: {body}");
    let priced = body["priced"].as_array().unwrap();
    assert_eq!(priced.len(), 1);
    assert_eq!(
        priced[0]["lines"].as_array().unwrap().len(),
        1,
        "rate pinned"
    );
    let unpriced = body["unpriced"].as_array().unwrap();
    assert_eq!(unpriced.len(), 1);
    assert_eq!(unpriced[0]["product"]["code"], json!("NOPE"));

    // Products filter: unlisted products are never priced.
    let (status, body) = price(&app, json!({ "loan": loan(), "products": [] })).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body["priced"].as_array().unwrap().is_empty());

    // Memoization: a repeat call returns the identical body (elapsedMs included).
    let req = json!({ "loan": loan(), "products": [PRODUCT], "rate": 6.75 });
    let (_, first) = price(&app, req.clone()).await;
    let (_, second) = price(&app, req).await;
    assert_eq!(first, second, "memoized response should be byte-identical");

    // --- Publish v2 → asOf sees the right revision ---------------------------
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    let (status, _) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{PRODUCT}"),
        Some(json!({ "spec": sheet_spec(99.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = call(
        &app,
        "PUT",
        &format!("/api/matrices/{MATRIX_KEY}"),
        Some(json!({ "kind": "llpa", "productCode": PRODUCT, "spec": llpa_spec(1.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, pub_v2) = call(
        &app,
        "POST",
        "/api/publications",
        Some(json!({ "label": "p4-test-v2" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "publish v2 failed: {pub_v2}");
    let t2 = pub_v2["publishedAt"].as_str().unwrap().to_string();

    // v2: base 99.0 on the sheet, product matrix now adjusts +1.0.
    let (status, body) = price(
        &app,
        json!({ "loan": loan(), "products": [PRODUCT], "rate": 6.5, "asOf": t2 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "asOf pricing failed: {body}");
    let line = &body["priced"][0]["lines"][0];
    assert_eq!(line["basePrice"], json!(99.0), "v2 sheet expected");
    assert_eq!(entry(line, MATRIX_KEY)["value"], json!(1.0));

    // Same request asOf t1 still prices the v1 artifacts.
    let (status, body) = price(
        &app,
        json!({ "loan": loan(), "products": [PRODUCT], "rate": 6.5, "asOf": t1 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let line = &body["priced"][0]["lines"][0];
    assert_eq!(line["basePrice"], json!(100.0), "v1 sheet expected");
    assert_eq!(entry(line, MATRIX_KEY)["value"], json!(0.25));

    // Draft edits never leak into asOf snapshots.
    let (status, _) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{PRODUCT}"),
        Some(json!({ "spec": sheet_spec(50.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let (status, body) = price(
        &app,
        json!({ "loan": loan(), "products": [PRODUCT], "rate": 6.5, "asOf": t2 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let line = &body["priced"][0]["lines"][0];
    assert_eq!(line["basePrice"], json!(99.0), "v2 sheet expected");
    assert_eq!(entry(line, MATRIX_KEY)["value"], json!(1.0));

    // Rate sheet detail: draft + published + history.
    let (status, detail) = call(&app, "GET", &format!("/api/rate-sheets/{PRODUCT}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(detail["draft"].is_object());
    assert_eq!(detail["history"].as_array().unwrap().len(), 2);

    // Draft delete leaves published history intact.
    let (status, _) = call(&app, "DELETE", &format!("/api/rate-sheets/{PRODUCT}"), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let (status, detail) = call(&app, "GET", &format!("/api/rate-sheets/{PRODUCT}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(detail["draft"].is_null());
    assert_eq!(detail["history"].as_array().unwrap().len(), 2);

    // End-of-test cleanup — don't leak fixtures into the dev catalog.
    for (table, key) in [
        ("matrices", MATRIX_KEY),
        ("matrices", SHARED_KEY),
        ("rate_sheets", PRODUCT),
    ] {
        sqlx::query(&format!("DELETE FROM {table} WHERE key = $1"))
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
    }
    for table in [
        "overrides",
        "decisions",
        "expressions",
        "matrices",
        "rate_sheets",
        "programs",
        "product_versions",
    ] {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE publication_id IN
             (SELECT id FROM publications WHERE label LIKE 'p4-test-%')"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'p4-test-%'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code = $1)",
    )
    .bind(PRODUCT)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM products WHERE code = $1")
        .bind(PRODUCT)
        .execute(&pool)
        .await
        .unwrap();
}

// ---------------------------------------------------------------------------
// MPE-416: pricing economics kernel golden waterfall — fixed-dollar credits,
// financed/recurring components, caps, rounding, suppression provenance, and
// program-scoped buydown subsidy activation.
// ---------------------------------------------------------------------------

const ECON_PRODUCT: &str = "P4ECON";
const ECON_PROGRAM: &str = "p4econBuydown";
const ECON_STANDARD: &str = "matrix.p4econ.standard";
const ECON_CAP: &str = "matrix.p4econ.cap";
const ECON_ROUND: &str = "matrix.p4econ.rounding";
const ECON_CREDIT: &str = "matrix.p4econ.credit";
const ECON_FINANCED: &str = "matrix.p4econ.financed";
const ECON_RECURRING: &str = "matrix.p4econ.recurring";
const ECON_BUYDOWN: &str = "matrix.p4econ.buydown";

fn econ_matrix(value: f64, priority: i32, extra: Value) -> Value {
    let mut spec = json!({
        "rows": [{"id": "match", "expr": "true"}],
        "cols": [{"id": "all", "expr": "true"}],
        "cells": {"match:all": value},
        "op": "sum",
        "priority": priority,
    });
    merge_json(&mut spec, extra);
    spec
}

fn merge_json(target: &mut Value, extra: Value) {
    if let (Some(target), Some(extra)) = (target.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
}

fn econ_component(
    component_type: &str,
    unit: &str,
    timing: &str,
    payer: &str,
    extra: Value,
) -> Value {
    let mut component = json!({
        "type": component_type,
        "unit": unit,
        "timing": timing,
        "payer": payer,
    });
    merge_json(&mut component, extra);
    json!({ "component": component })
}

async fn econ_cleanup(pool: &PgPool) {
    for key in [
        ECON_STANDARD,
        ECON_CAP,
        ECON_ROUND,
        ECON_CREDIT,
        ECON_FINANCED,
        ECON_RECURRING,
        ECON_BUYDOWN,
    ] {
        sqlx::query("DELETE FROM matrices WHERE key = $1")
            .bind(key)
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM rate_sheets WHERE key = $1")
        .bind(ECON_PRODUCT)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM programs WHERE key = $1")
        .bind(ECON_PROGRAM)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code = $1)",
    )
    .bind(ECON_PRODUCT)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM products WHERE code = $1")
        .bind(ECON_PRODUCT)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn pricing_economics_kernel_waterfall() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping pricing economics test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    econ_cleanup(&pool).await;
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'P4 Economics',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'agency', 'non-agency',
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(ECON_PRODUCT)
    .execute(&pool)
    .await
    .unwrap();

    let app = api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    });

    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{ECON_PRODUCT}"),
        Some(json!({ "spec": {
            "rates": [6.5], "lockTerms": [30], "prices": {"6.5:30": 100.0}
        }})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "rate sheet write failed: {body}");

    let matrices = [
        (
            ECON_STANDARD,
            econ_matrix(0.5, 40, json!({"exclusionGroup": "econStandard"})),
        ),
        (
            ECON_CAP,
            econ_matrix(1.2, 50, json!({"cap": {"max": 0.75}})),
        ),
        (
            ECON_ROUND,
            econ_matrix(
                0.32,
                55,
                json!({"rounding": {"increment": 0.125, "mode": "nearest"}}),
            ),
        ),
        (
            ECON_CREDIT,
            econ_matrix(
                750.0,
                60,
                econ_component("credit", "fixedDollar", "upfront", "lender", json!({})),
            ),
        ),
        (
            ECON_FINANCED,
            econ_matrix(
                1.25,
                65,
                econ_component(
                    "fundingFee",
                    "percentOfLoanAmount",
                    "financed",
                    "borrower",
                    json!({}),
                ),
            ),
        ),
        (
            ECON_RECURRING,
            econ_matrix(
                0.5,
                66,
                econ_component(
                    "mortgageInsurance",
                    "annualPercentOfLoanAmount",
                    "recurring",
                    "borrower",
                    json!({"recurrence": "annual"}),
                ),
            ),
        ),
        (
            ECON_BUYDOWN,
            econ_matrix(
                2400.0,
                70,
                econ_component(
                    "buydownSubsidy",
                    "fixedDollar",
                    "upfront",
                    "seller",
                    json!({"paymentEffect": "upstreamCalculator"}),
                ),
            ),
        ),
    ];
    for (key, spec) in matrices {
        let (status, body) = call(
            &app,
            "PUT",
            &format!("/api/matrices/{key}"),
            Some(json!({ "kind": "llpa", "spec": spec })),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "matrix {key} write failed: {body}");
    }
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/programs/{ECON_PROGRAM}"),
        Some(json!({ "spec": {
            "code": ECON_PROGRAM,
            "name": "P4 buydown",
            "kind": "program",
            "appliesTo": {"loanTypes": ["conventional"], "amortization": ["fixed"], "agencies": ["non-agency"]},
            "attachment": {"mode": "manual"},
            "pricing": {"suppressGroups": ["econStandard"], "matrices": [ECON_BUYDOWN]},
            "variant": {"attachment": "optional", "behavior": "alwaysApplied"}
        }})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "program write failed: {body}");

    let mut econ_loan = loan();
    econ_loan["loan"]["amount"] = json!(400000.0);
    econ_loan["loan"]["type"] = json!("conventional");
    econ_loan["transaction"] =
        json!({"temporaryBuydown": {"type": "2-1", "termMonths": 24, "fundingSource": "seller"}});
    let entry = |line: &Value, key: &str| -> Value {
        line["adjustments"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["matrix"] == json!(key))
            .cloned()
            .unwrap_or_else(|| panic!("matrix {key} missing: {line}"))
    };
    let component = |line: &Value, key: &str| -> Value {
        line["costComponents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["matrix"] == json!(key))
            .cloned()
            .unwrap_or_else(|| panic!("component {key} missing: {line}"))
    };

    // Unattached: overlay-scoped buydown is inactive; standard component applies.
    let (status, body) = price(
        &app,
        json!({"loan": econ_loan, "products": [ECON_PRODUCT], "rate": 6.5}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "unattached pricing failed: {body}");
    let line = body["priced"][0]["lines"][0].clone();
    assert_eq!(entry(&line, ECON_STANDARD)["status"], json!("applied"));
    assert!(line["costComponents"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c["matrix"] != json!(ECON_BUYDOWN)));
    assert_eq!(entry(&line, ECON_CAP)["economicsVersion"], json!(2));
    assert_eq!(entry(&line, ECON_CAP)["rawValue"], json!(1.2));
    assert_eq!(entry(&line, ECON_CAP)["value"], json!(0.75));
    assert_eq!(
        entry(&line, ECON_CAP)["transformations"][0]["type"],
        json!("cap")
    );
    assert_eq!(entry(&line, ECON_ROUND)["rawValue"], json!(0.32));
    assert_eq!(entry(&line, ECON_ROUND)["value"], json!(0.375));
    assert_eq!(
        entry(&line, ECON_ROUND)["transformations"][0]["type"],
        json!("rounding")
    );
    assert_eq!(line["adjustmentTotal"], json!(1.625));
    assert_eq!(line["price"], json!(101.625));
    assert_eq!(component(&line, ECON_CREDIT)["economicsVersion"], json!(2));
    assert_eq!(component(&line, ECON_CREDIT)["type"], json!("credit"));
    assert_eq!(component(&line, ECON_CREDIT)["amountUsd"], json!(750.0));
    assert_eq!(component(&line, ECON_FINANCED)["timing"], json!("financed"));
    assert_eq!(component(&line, ECON_FINANCED)["amountUsd"], json!(5000.0));
    assert_eq!(
        component(&line, ECON_RECURRING)["timing"],
        json!("recurring")
    );
    assert_eq!(component(&line, ECON_RECURRING)["amountUsd"], json!(2000.0));

    // Attached: waiver suppresses only its target group with provenance, and
    // the program-scoped buydown subsidy becomes a structured cost component.
    econ_loan["scenario"]["programs"] = json!([ECON_PROGRAM]);
    let (status, body) = price(
        &app,
        json!({"loan": econ_loan, "products": [ECON_PRODUCT], "rate": 6.5}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "attached pricing failed: {body}");
    let line = body["priced"][0]["lines"][0].clone();
    assert_eq!(entry(&line, ECON_STANDARD)["status"], json!("suppressed"));
    assert_eq!(
        entry(&line, ECON_STANDARD)["suppressedBy"],
        json!(format!("program:{ECON_PROGRAM}"))
    );
    assert_eq!(line["adjustmentTotal"], json!(1.125));
    assert_eq!(line["price"], json!(101.125));
    assert_eq!(
        component(&line, ECON_BUYDOWN)["program"],
        json!(format!("program:{ECON_PROGRAM}"))
    );
    assert_eq!(
        component(&line, ECON_BUYDOWN)["type"],
        json!("buydownSubsidy")
    );
    assert_eq!(
        component(&line, ECON_BUYDOWN)["paymentEffect"],
        json!("upstreamCalculator")
    );
    assert_eq!(component(&line, ECON_BUYDOWN)["amountUsd"], json!(2400.0));

    econ_cleanup(&pool).await;
}

// ---------------------------------------------------------------------------
// MPE-128: PATCH /api/rate-sheets/{key}/cells — sparse price edits on the
// draft, with rate-key normalization and publish/eval equivalence.
// ---------------------------------------------------------------------------

const PATCH_PRODUCT: &str = "P4PATCH";

async fn patch_cleanup(pool: &PgPool) {
    sqlx::query("DELETE FROM rate_sheets WHERE key = $1")
        .bind(PATCH_PRODUCT)
        .execute(pool)
        .await
        .unwrap();
    for table in [
        "overrides",
        "decisions",
        "expressions",
        "matrices",
        "rate_sheets",
        "programs",
        "product_versions",
    ] {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE publication_id IN
             (SELECT id FROM publications WHERE label LIKE 'p4-patch-%')"
        ))
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'p4-patch-%'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code = $1)",
    )
    .bind(PATCH_PRODUCT)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM products WHERE code = $1")
        .bind(PATCH_PRODUCT)
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn rate_sheet_cell_patch() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping rate-sheet patch test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    patch_cleanup(&pool).await;
    // Inactive product: pricing accepts it via products[] without leaking
    // into concurrent eligibility scans.
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'P4 Patch',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'active', false,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(PATCH_PRODUCT)
    .execute(&pool)
    .await
    .unwrap();

    let app = api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    });
    let uri = format!("/api/rate-sheets/{PATCH_PRODUCT}/cells");

    // Draft-only semantics: the product exists but has no draft → 404.
    let (status, _) = call(
        &app,
        "PATCH",
        &uri,
        Some(json!({ "cells": { "6.5:30": 99.0 } })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "no draft must 404");

    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{PATCH_PRODUCT}"),
        Some(json!({ "spec": sheet_spec(100.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PUT rate sheet failed: {body}");

    // Rejections — none may mutate the draft.
    for (patch, why) in [
        (json!({ "cells": {} }), "empty cells"),
        (json!({ "cells": { "7.0:30": 99.0 } }), "unlisted rate"),
        (json!({ "cells": { "6.5:60": 99.0 } }), "unlisted term"),
        (json!({ "cells": { "6.5:30": "par" } }), "non-numeric price"),
        (json!({ "cells": { "junk": 99.0 } }), "bad key shape"),
        (
            json!({ "cells": { "6.5:30": 99.0 }, "rates": [6.5] }),
            "structural",
        ),
    ] {
        let (status, body) = call(&app, "PATCH", &uri, Some(patch)).await;
        assert!(
            status.is_client_error(),
            "{why} must be rejected, got {status}: {body}"
        );
    }

    // Happy path + normalization: "6.50:30" must land on the canonical
    // "6.5:30" key price() lookups use — a raw insert would be unreachable.
    let (status, body) = call(
        &app,
        "PATCH",
        &uri,
        Some(json!({ "cells": { "6.50:30": 98.0 } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PATCH failed: {body}");
    let prices = body["spec"]["prices"].as_object().unwrap();
    assert_eq!(prices["6.5:30"], json!(98.0), "normalized key stores");
    assert!(!prices.contains_key("6.50:30"), "raw key must not persist");
    assert_eq!(prices["6.75:30"], json!(99.5), "untouched cells preserved");

    // Attribution: patch detail names the normalized cell ids.
    let row = sqlx::query(
        "SELECT actor_sub, detail FROM audit_events
         WHERE action = 'artifact.put' AND artifact_table = 'rate_sheets'
           AND artifact_key = $1
         ORDER BY id DESC LIMIT 1",
    )
    .bind(PATCH_PRODUCT)
    .fetch_one(&pool)
    .await
    .expect("patch audit row exists");
    {
        use sqlx::Row;
        assert_eq!(row.get::<String, _>("actor_sub"), testkit::SUB_ADMIN);
        let detail: Value = row.get("detail");
        assert_eq!(detail["patch"], json!(true), "detail flags a patch");
        assert!(
            detail["cells"]
                .as_array()
                .unwrap()
                .contains(&json!("6.5:30")),
            "detail lists normalized cells: {detail}"
        );
    }

    // Equivalence: scoped publish (POST /api/publications is global and
    // would race other tests) — pricing must see 98.0 on the 6.5 line,
    // exactly what a full PUT of the same spec produces.
    let pub_id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO publications (label) VALUES ('p4-patch-v1') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO rate_sheets (key, status, published_at, publication_id, spec)
         SELECT s.key, 'published', p.published_at, p.id, s.spec
         FROM rate_sheets s, publications p
         WHERE p.id = $2 AND s.key = $1 AND s.status = 'draft'",
    )
    .bind(PATCH_PRODUCT)
    .bind(pub_id)
    .execute(&pool)
    .await
    .unwrap();
    let (status, body) = price(
        &app,
        json!({ "loan": loan(), "products": [PATCH_PRODUCT], "rate": 6.5 }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pricing failed: {body}");
    assert_eq!(
        body["priced"][0]["lines"][0]["basePrice"],
        json!(98.0),
        "patched+published price must eval like the equivalent PUT"
    );

    // Null unoffers the combo.
    let (status, body) = call(
        &app,
        "PATCH",
        &uri,
        Some(json!({ "cells": { "6.5:30": null } })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "null patch failed: {body}");
    assert!(
        !body["spec"]["prices"]
            .as_object()
            .unwrap()
            .contains_key("6.5:30"),
        "null removes the price cell: {body}"
    );

    patch_cleanup(&pool).await;
}

/// Warm-path latency proof (MPE-152, Zara perf target): a published
/// catalog priced N times with loan variation defeating memoization must
/// stay under 15 ms per call. Reports min/median/p95 of both the
/// response's own `elapsedMs` (DB resolve + pure eval) and full-request
/// wall time through the router (auth + snapshot fingerprint + eval).
#[tokio::test]
async fn warm_path_pricing_under_15ms() {
    const BENCH_PRODUCT: &str = "P4BENCH";
    const BENCH_MATRIX: &str = "matrix.p4bench.shared";
    const N: usize = 50;

    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping warm-path benchmark");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;

    sqlx::query("DELETE FROM matrices WHERE key = $1")
        .bind(BENCH_MATRIX)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM rate_sheets WHERE key = $1")
        .bind(BENCH_PRODUCT)
        .execute(&pool)
        .await
        .unwrap();
    for table in [
        "overrides",
        "decisions",
        "expressions",
        "matrices",
        "rate_sheets",
        "programs",
        "product_versions",
    ] {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE publication_id IN
             (SELECT id FROM publications WHERE label LIKE 'p4-bench-%')"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'p4-bench-%'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'P4 Bench',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(BENCH_PRODUCT)
    .execute(&pool)
    .await
    .unwrap();

    let app = api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    });

    // Seed + publish: rate sheet, plus a shared matrix so each line runs a
    // real waterfall adjustment eval.
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/rate-sheets/{BENCH_PRODUCT}"),
        Some(json!({ "spec": sheet_spec(100.0) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bench sheet PUT failed: {body}");
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/matrices/{BENCH_MATRIX}"),
        Some(json!({ "kind": "llpa", "spec": shared_spec(-0.125) })),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "bench matrix PUT failed: {body}");

    // Scoped publish for JUST the bench keys: POST /api/publications stamps
    // every changed draft catalog-wide, which would steal a parallel test's
    // draft under a 'p4-bench-*' publication id. Stamping our two keys
    // directly is identical row-shape (append-only published copy) without
    // the cross-test side effect.
    let pub_id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO publications (label) VALUES ('p4-bench-v1') RETURNING id")
            .fetch_one(&pool)
            .await
            .unwrap();
    for (table, key, cols) in [
        ("rate_sheets", BENCH_PRODUCT, "spec"),
        ("matrices", BENCH_MATRIX, "kind, product_code, spec, jdm"),
    ] {
        let select_cols = cols
            .split(',')
            .map(|c| format!("s.{}", c.trim()))
            .collect::<Vec<_>>()
            .join(", ");
        sqlx::query(&format!(
            "INSERT INTO {table} (key, status, published_at, publication_id, {cols})
             SELECT s.key, 'published', p.published_at, p.id, {select_cols}
             FROM {table} s, publications p
             WHERE p.id = $2 AND s.key = $1 AND s.status = 'draft'"
        ))
        .bind(key)
        .bind(pub_id)
        .execute(&pool)
        .await
        .unwrap();
    }

    // Warm the path: snapshot fingerprint cache, CachedLoader graphs, and
    // the DB pool must all be hot before timing starts.
    for i in 0..5 {
        let (status, _) = price(
            &app,
            json!({
                "loan": { "loan": { "ltv": 80.0 + i as f64 * 0.1 },
                          "borrower": { "creditScore": 750 + i },
                          "scenario": { "lockTermDays": 30 } },
                "products": [BENCH_PRODUCT]
            }),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "warmup call failed");
    }

    let mut wall_ms = Vec::with_capacity(N);
    let mut eval_ms = Vec::with_capacity(N);
    for i in 0..N {
        // Loan variation defeats (fingerprint, loan, ...) memoization — every
        // call resolves the snapshot and runs the engine.
        let request = json!({
            "loan": { "loan": { "ltv": 78.0 + i as f64 * 0.05 },
                      "borrower": { "creditScore": 700 + i as u32 },
                      "scenario": { "lockTermDays": 30 } },
            "products": [BENCH_PRODUCT]
        });
        let t = std::time::Instant::now();
        let (status, body) = price(&app, request).await;
        wall_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(status, StatusCode::OK, "bench call {i} failed: {body}");
        eval_ms.push(body["elapsedMs"].as_f64().expect("elapsedMs missing"));
    }

    fn pct(v: &[f64], p: f64) -> f64 {
        let i = ((v.len() - 1) as f64 * p).round() as usize;
        v[i]
    }
    wall_ms.sort_by(f64::total_cmp);
    eval_ms.sort_by(f64::total_cmp);
    eprintln!(
        "warm-path pricing ({N} calls): \
         wall min={:.2} med={:.2} p95={:.2} ms | \
         eval elapsedMs min={:.2} med={:.2} p95={:.2} ms",
        wall_ms[0],
        pct(&wall_ms, 0.5),
        pct(&wall_ms, 0.95),
        eval_ms[0],
        pct(&eval_ms, 0.5),
        pct(&eval_ms, 0.95),
    );

    // The <15 ms target is eval latency — `elapsedMs` (DB resolve + pure
    // engine eval). Full-request wall time is reported for context but not
    // asserted: it includes JWT verification + middleware on a debug-build
    // oneshot, which isn't the measured surface in production.
    assert!(
        pct(&eval_ms, 0.95) < 15.0,
        "eval p95 {:.2} ms breaches the <15 ms warm-path target",
        pct(&eval_ms, 0.95)
    );

    // Cleanup — same lifecycle fixtures pattern.
    sqlx::query("DELETE FROM matrices WHERE key = $1")
        .bind(BENCH_MATRIX)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM rate_sheets WHERE key = $1")
        .bind(BENCH_PRODUCT)
        .execute(&pool)
        .await
        .unwrap();
    for table in [
        "overrides",
        "decisions",
        "expressions",
        "matrices",
        "rate_sheets",
        "programs",
        "product_versions",
    ] {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE publication_id IN
             (SELECT id FROM publications WHERE label LIKE 'p4-bench-%')"
        ))
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'p4-bench-%'")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code = $1)",
    )
    .bind(BENCH_PRODUCT)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM products WHERE code = $1")
        .bind(BENCH_PRODUCT)
        .execute(&pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn investor_shared_rate_sheet_and_investor_gated_matrix_price_harborview() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    mpex::seed::run(&pool, "seed").await.unwrap();
    testkit::ensure_grants(&pool).await;
    let app = api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    });

    let (status, investors) = call(&app, "GET", "/api/investors", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(investors["investors"]
        .as_array()
        .unwrap()
        .iter()
        .any(|investor| {
            investor["code"] == "harborview-financial"
                && investor["contentClass"] == "representative"
                && investor["owner"] == "platform"
        }));

    let (status, products) = call(&app, "GET", "/api/products", None).await;
    assert_eq!(status, StatusCode::OK);
    let catalog_hvj30 = products["products"]
        .as_array()
        .unwrap()
        .iter()
        .find(|product| product["code"] == "HVJ30")
        .expect("HVJ30 product row");
    assert_eq!(catalog_hvj30["investorKind"], "investor");
    assert_eq!(catalog_hvj30["investorContentClass"], "representative");
    assert_eq!(catalog_hvj30["effectiveRateSheetKey"], "HV-JUMBO-CORE");

    let loan = json!({
        "loan": {"type": "jumbo", "purpose": "purchase", "amount": 900000, "ltv": 80.0},
        "borrower": {"creditScore": 740},
        "property": {"occupancy": "primary"},
        "scenario": {"lockTermDays": 30}
    });
    let (status, body) = price(
        &app,
        json!({"loan": loan, "products": ["HVJ30", "HVJ30IO"], "rate": 6.5}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pricing failed: {body}");
    let priced = body["priced"].as_array().unwrap();
    assert_eq!(priced.len(), 2, "unpriced: {}", body["unpriced"]);
    let fixed = priced
        .iter()
        .find(|product| product["product"]["code"] == "HVJ30")
        .expect("HVJ30 priced row");
    let interest_only = priced
        .iter()
        .find(|product| product["product"]["code"] == "HVJ30IO")
        .expect("HVJ30IO priced row");
    for product in [fixed, interest_only] {
        assert_eq!(product["rateSheet"], "HV-JUMBO-CORE");
        assert!(product["investorOverlays"]
            .as_array()
            .unwrap()
            .iter()
            .any(
                |overlay| overlay["code"] == "hvCoreAssumptions" && overlay["layer"] == "investor"
            ));
        assert!(
            product.get("programs").is_none(),
            "investor overlays must not appear as shopper programs: {product}"
        );
    }
    let fixed_line = &fixed["lines"].as_array().unwrap()[0];
    assert!(
        fixed_line["adjustments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|adjustment| {
                adjustment["matrix"] == "llpa.hv.ficoLtv" && adjustment["value"] == -0.25
            }),
        "missing investor-gated grid: {fixed_line}"
    );
    assert!(!fixed_line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .any(|adjustment| adjustment["matrix"] == "llpa.hv.interestOnly"
            && adjustment["status"] == "applied"));
    let legacy = fixed_line["adjustments"]
        .as_array()
        .unwrap()
        .iter()
        .find(|adjustment| adjustment["matrix"] == "llpa.fico-ltv")
        .expect("legacy ficoLtv waterfall row");
    assert_eq!(legacy["status"], "suppressed");
    assert_eq!(legacy["suppressedBy"], "investor:hvCoreAssumptions");
    let io_line = &interest_only["lines"].as_array().unwrap()[0];
    assert!(
        io_line["adjustments"]
            .as_array()
            .unwrap()
            .iter()
            .any(|adjustment| {
                adjustment["matrix"] == "llpa.hv.interestOnly"
                    && adjustment["value"] == -0.375
                    && adjustment["program"] == "investor:hvInterestOnlyFeature"
                    && adjustment["activatedBy"]["layer"] == "investor"
                    && adjustment["activatedBy"]["code"] == "hvInterestOnlyFeature"
            }),
        "missing product-scoped interest-only feature grid: {io_line}"
    );
    assert!(interest_only["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(
            |overlay| overlay["code"] == "hvInterestOnlyFeature" && overlay["layer"] == "investor"
        ));
}
