//! MND rate-index import integration tests (MPE-137): gating, preview,
//! import → draft upserts → rate-sheets-scoped publish → provenance +
//! audit, atomic failure on a changed page, and rate-config validation.
//! Gated on DATABASE_URL (set in CI); skips locally otherwise. The index
//! page is stubbed by a local axum server — tests never hit the network.

use std::sync::Arc;
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::response::Html;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rate_index::IndexSettings;
use mpex::rules::snapshot::SnapshotStore;

const FIXTURE: &str = include_str!("fixtures/mnd_rates.html");

/// Imports regenerate every product's sheet catalog-wide, so tests that
/// import must not interleave — a shifted-fixture reimport mid-flight would
/// rewrite the sheets another test is asserting on.
static IMPORT_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn make_app(pool: &PgPool, index_url: &str) -> Router {
    api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: Some(IndexSettings {
            url: index_url.into(),
            timeout: Duration::from_secs(10),
        }),
    })
}

/// Serves `html` for every path on an ephemeral port; returns the base URL.
async fn stub_index(html: &'static str) -> String {
    let app = Router::new().fallback(get(move || async move { Html(html) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    format!("http://{addr}/mortgage-rates/mnd")
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json");
    if let Some(t) = token {
        req = req.header("authorization", format!("Bearer {t}"));
    }
    let res = app
        .clone()
        .oneshot(
            req.body(match body {
                Some(b) => Body::from(serde_json::to_vec(&b).unwrap()),
                None => Body::empty(),
            })
            .unwrap(),
        )
        .await
        .unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    Some(pool)
}

/// Deterministic catalog for the resolve path: CONV30 base, DERV30 derived
/// (-0.25 off CONV30), MANUALX with no rate source. Idempotent upserts keep
/// the test stable on a shared dev database.
async fn seed_products(pool: &PgPool) {
    for (code, name, label, base, adj) in [
        ("CONV30", "Conventional 30", Some("30 Yr. Fixed"), None, 0.0),
        ("DERV30", "Derived 30", None, Some("CONV30"), -0.25),
        ("MANUALX", "Manual product", None, None, 0.0),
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
             'description', '',
             'mndLabel', $3,
             'baseProductCode', $4,
             'rateAdjustment', $5,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
        )
        .bind(code)
        .bind(name)
        .bind(label)
        .bind(base)
        .bind(adj)
        .execute(pool)
        .await
        .unwrap();
    }
}

/// Published sheet rate for a product, if any.
async fn published_rate(pool: &PgPool, code: &str) -> Option<f64> {
    sqlx::query_scalar::<_, Value>(
        "SELECT spec FROM rate_sheets
         WHERE key = $1 AND status = 'published'
         ORDER BY published_at DESC LIMIT 1",
    )
    .bind(code)
    .fetch_optional(pool)
    .await
    .unwrap()
    .and_then(|spec| spec["rates"].as_array()?.first()?.as_f64())
}

#[tokio::test]
async fn rate_index_gating() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_index test");
        return;
    };
    let url = stub_index(FIXTURE).await;
    let app = make_app(&pool, &url);

    // GET is viewer+ like the other admin reads.
    let viewer = testkit::token(testkit::SUB_VIEWER);
    let (status, body) = call(&app, "GET", "/api/rate-index", Some(&viewer), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["indexLabels"].as_array().unwrap().len(), 6);

    for (method, uri) in [
        ("POST", "/api/admin/rate-index/preview"),
        ("POST", "/api/admin/rate-index/import"),
    ] {
        let (status, _) = call(&app, method, uri, None, None).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {uri} no token");
        let pricer = testkit::token(testkit::SUB_PRICER);
        let (status, _) = call(&app, method, uri, Some(&pricer), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {uri} pricer");
    }
}

#[tokio::test]
async fn preview_resolves_without_writing() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_index test");
        return;
    };
    seed_products(&pool).await;
    let url = stub_index(FIXTURE).await;
    let app = make_app(&pool, &url);
    let admin = testkit::token(testkit::SUB_ADMIN);

    let (status, body) = call(
        &app,
        "POST",
        "/api/admin/rate-index/preview",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let labels: Vec<&str> = body["indexRates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["label"].as_str().unwrap())
        .collect();
    assert_eq!(labels.len(), 6);
    assert!(labels.contains(&"7/6 SOFR ARM"));

    let sheet = |code: &str| {
        body["sheets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["productCode"] == code)
            .cloned()
    };
    assert_eq!(sheet("CONV30").unwrap()["rate"], json!(7.29));
    assert_eq!(
        sheet("CONV30").unwrap()["source"],
        json!("index:30 Yr. Fixed")
    );
    // Derived: 7.29 - 0.25.
    assert_eq!(sheet("DERV30").unwrap()["rate"], json!(7.04));
    assert_eq!(sheet("DERV30").unwrap()["source"], json!("base:CONV30"));
    // VA30 arrives from the migration's index-label mapping.
    assert_eq!(sheet("VA30").unwrap()["rate"], json!(6.92));
    // Ladder preview: full eighths grid around par, 4 lock terms, margins
    // resolved (test products inherit the global default).
    let ladder = &sheet("CONV30").unwrap()["ladder"];
    assert_eq!(ladder["rateCount"], json!(24));
    assert_eq!(ladder["lockTerms"], json!([15, 30, 45, 60]));
    assert_eq!(ladder["cellCount"], json!(96));
    assert!(sheet("CONV30").unwrap()["margin"].as_f64().unwrap() > 0.0);
    // MANUALX has no rate source → skipped. `unmapped` lists index labels
    // with no product — env-dependent (a migration-only CI DB maps just
    // CONV30+VA30), so assert the invariant: mapped labels never appear
    // and every entry is a real index label.
    assert!(body["skipped"]
        .as_array()
        .unwrap()
        .contains(&json!("MANUALX")));
    let unmapped: Vec<String> = serde_json::from_value(body["unmapped"].clone()).unwrap();
    assert!(!unmapped.iter().any(|l| l == "30 Yr. Fixed"));
    assert!(!unmapped.iter().any(|l| l == "30 Yr. VA"));
    assert!(unmapped
        .iter()
        .all(|l| mpex::rate_index::parser::INDEX_LABELS.contains(&l.as_str())));

    // Preview wrote nothing — scoped to this stub's URL so parallel tests
    // importing through their own stubs don't race the assertion.
    let imports: i64 =
        sqlx::query_scalar("SELECT count(*) FROM rate_index_imports WHERE source_url = $1")
            .bind(&url)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(imports, 0);
}

#[tokio::test]
async fn import_writes_sheets_publishes_and_audits() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_index test");
        return;
    };
    let _guard = IMPORT_LOCK.lock().await;
    seed_products(&pool).await;
    let url = stub_index(FIXTURE).await;
    let app = make_app(&pool, &url);
    let admin = testkit::token(testkit::SUB_ADMIN);

    // An expression draft that must NOT be swept into the rate-sheet
    // publish. An expression (not a decision) so it stays eval-safe even if
    // a parallel test's catalog-wide eval touches it.
    sqlx::query(
        "INSERT INTO expressions (key, kind, expression, status)
         VALUES ('test.ri-scope', 'standard', '1', 'draft')
         ON CONFLICT DO NOTHING",
    )
    .execute(&pool)
    .await
    .unwrap();

    // Long-lived dev databases may carry a pre-existing manual sheet; capture
    // it so this test proves the import leaves MANUALX untouched without
    // deleting immutable artifact history.
    let manual_before = published_rate(&pool, "MANUALX").await;
    let (status, body) = call(
        &app,
        "POST",
        "/api/admin/rate-index/import",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // Full ladder sheets anchored at each product's par rate. MANUALX has no
    // rate source, so it is skipped and its prior sheet state is unchanged.
    assert!(body["skipped"]
        .as_array()
        .unwrap()
        .contains(&json!("MANUALX")));
    assert_eq!(published_rate(&pool, "MANUALX").await, manual_before);

    let spec: Value = sqlx::query_scalar(
        "SELECT spec FROM rate_sheets WHERE key = 'CONV30' AND status = 'published'
         ORDER BY published_at DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let parsed = mpex::rules::rate_sheet::RateSheetSpec::parse(&spec).expect("valid grid");
    // Par 7.29: absolute eighths within +/-1.5 -> 5.875..8.75 in 0.125 steps.
    assert_eq!(parsed.lock_terms, vec![15, 30, 45, 60]);
    assert_eq!(parsed.rates.len(), 24);
    assert_eq!(parsed.rates.first(), Some(&5.875));
    assert_eq!(parsed.rates.last(), Some(&8.75));
    assert_eq!(parsed.grid().len(), 96, "every rate offered at every term");
    // 7.25 is 0.32 of the first buydown step below par: 100 - 0.128 - 1.0 margin.
    assert!((parsed.price(7.25, 30).unwrap() - 98.872).abs() < 0.001);
    // Lock carry: 15d prices 0.125 richer, 60d 0.25 worse.
    assert!((parsed.price(7.25, 15).unwrap() - 98.997).abs() < 0.001);
    assert!((parsed.price(7.25, 60).unwrap() - 98.622).abs() < 0.001);

    // Generation-time provenance rides with the imported draft: the exact
    // par anchor can sit between eighth-grid rows, and current settings may
    // move on after the import.
    let generated_meta: Option<Value> = sqlx::query_scalar(
        "SELECT generated_meta FROM rate_sheets WHERE key = 'CONV30' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let generated_meta = generated_meta.expect("import writes generated provenance");
    assert_eq!(generated_meta["parRate"], json!(7.29));
    assert_eq!(generated_meta["source"], json!("index:30 Yr. Fixed"));
    assert_eq!(generated_meta["baselineLockTermDays"], json!(30));
    assert!(generated_meta["margin"].as_f64().unwrap() > 0.0);

    // Derived product anchors its ladder at 7.04 (7.29 - 0.25).
    let derv: Value = sqlx::query_scalar(
        "SELECT spec FROM rate_sheets WHERE key = 'DERV30' AND status = 'published'
         ORDER BY published_at DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let derv = mpex::rules::rate_sheet::RateSheetSpec::parse(&derv).expect("valid grid");
    assert_eq!(derv.rates.len(), 24);
    // 7.0 is 0.32 of a step below par 7.04: same curve shape, same margin.
    assert!((derv.price(7.0, 30).unwrap() - 98.872).abs() < 0.001);

    // Scoped publish: the stray expression draft is still a draft (publish
    // copies, never deletes — the draft row survives unrelated publishes).
    let expr_drafts: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM expressions WHERE key = 'test.ri-scope' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(expr_drafts, 1);

    // On a fresh test DB the import stamps a publication; on a dev DB where
    // these exact sheets already published, change-detection yields none —
    // either way `publication` and the import row's publication_id agree.
    // When a publication was stamped it must be sheet-scoped (0 expressions).
    if let Some(pub_id) = body["publication"]["id"].as_str() {
        let pub_expressions: i64 =
            sqlx::query_scalar("SELECT count(*) FROM expressions WHERE publication_id = $1")
                .bind(pub_id.parse::<uuid::Uuid>().unwrap())
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(pub_expressions, 0);
    }

    // Provenance + audit.
    let (imported_by, pub_id): (String, Option<uuid::Uuid>) =
        sqlx::query_as("SELECT imported_by, publication_id FROM rate_index_imports WHERE id = $1")
            .bind(
                body["importId"]
                    .as_str()
                    .unwrap()
                    .parse::<uuid::Uuid>()
                    .unwrap(),
            )
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(imported_by, testkit::SUB_ADMIN);
    match body["publication"]["id"].as_str() {
        Some(id) => assert_eq!(pub_id.map(|p| p.to_string()).as_deref(), Some(id)),
        None => assert!(pub_id.is_none()),
    }

    let (status, body) = call(
        &app,
        "GET",
        "/api/audit?action=rate_index.import&limit=5",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(
        body["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["actorSub"] == testkit::SUB_ADMIN
                && e["artifactTable"] == "rate_index_imports")
    );

    // Re-import with the same index: drafts identical → no new publication,
    // but the import is still recorded with a NULL publication_id.
    let (status, body) = call(
        &app,
        "POST",
        "/api/admin/rate-index/import",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(body["publication"].is_null(), "{body}");
    let reimport_pub: Option<uuid::Uuid> =
        sqlx::query_scalar("SELECT publication_id FROM rate_index_imports WHERE id = $1")
            .bind(
                body["importId"]
                    .as_str()
                    .unwrap()
                    .parse::<uuid::Uuid>()
                    .unwrap(),
            )
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(reimport_pub.is_none());
}

#[tokio::test]
async fn import_is_atomic_on_bad_index() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_index test");
        return;
    };
    // Jumbo row renamed → parser fails before the transaction opens, so
    // nothing writes. No products needed — the parse error comes first.
    let broken: &'static str = Box::leak(
        FIXTURE
            .replace("30 Yr. Jumbo", "30 Yr. Jmbo")
            .into_boxed_str(),
    );
    let url = stub_index(broken).await;
    let app = make_app(&pool, &url);
    let admin = testkit::token(testkit::SUB_ADMIN);

    let (status, body) = call(
        &app,
        "POST",
        "/api/admin/rate-index/import",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY, "{body}");

    // Scoped by this stub's URL — parallel tests' imports don't race.
    let imports: i64 =
        sqlx::query_scalar("SELECT count(*) FROM rate_index_imports WHERE source_url = $1")
            .bind(&url)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(imports, 0);
}

#[tokio::test]
async fn rate_config_validation_and_audit() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_index test");
        return;
    };
    seed_products(&pool).await;
    let url = stub_index(FIXTURE).await;
    let app = make_app(&pool, &url);
    let admin = testkit::token(testkit::SUB_ADMIN);
    let path = "/api/admin/products/DERV30/rate-config";

    for bad in [
        // Unknown index label.
        json!({"mndLabel": "10 Yr. Fixed"}),
        // Both source kinds at once.
        json!({"mndLabel": "30 Yr. Fixed", "baseProductCode": "CONV30"}),
        // Self-derivation.
        json!({"baseProductCode": "DERV30"}),
        // Base that isn't an index product.
        json!({"baseProductCode": "MANUALX"}),
        // Adjustment without a base.
        json!({"rateAdjustment": 0.5}),
        // Absurd adjustment.
        json!({"baseProductCode": "CONV30", "rateAdjustment": 9.0}),
    ] {
        let (status, body) = call(&app, "PUT", path, Some(&admin), Some(bad.clone())).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{bad} -> {body}");
    }

    let (status, _) = call(
        &app,
        "PUT",
        "/api/admin/products/NOPE/rate-config",
        Some(&admin),
        Some(json!({})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Valid: DERV30 derived from CONV30 at -0.25, audited.
    let (status, body) = call(
        &app,
        "PUT",
        path,
        Some(&admin),
        Some(json!({"baseProductCode": "CONV30", "rateAdjustment": -0.25})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["rateAdjustment"], json!(-0.25));

    let (status, body) = call(
        &app,
        "GET",
        "/api/audit?action=product.rate_config.put&limit=5",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body["events"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["artifactKey"] == "DERV30" && e["actorSub"] == testkit::SUB_ADMIN));
}

/// MPE-400: patch a cell -> re-import with a shifted index -> the override
/// is preserved at the correct delta; overrides whose rates fall out of the
/// shifted ladder are dropped and audit-logged. Uses dedicated products so
/// parallel tests importing CONV30/VA30 don't race sheet contents.
#[tokio::test]
async fn overrides_survive_reimport_at_delta() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_index test");
        return;
    };
    let _guard = IMPORT_LOCK.lock().await;
    // Dedicated product on the same index label — resolve() doesn't mind
    // shared labels, and no other test touches this sheet.
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ('OVRT30') ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ('OVRT30', 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'Override test 30',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', '',
             'mndLabel', '30 Yr. Fixed',
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM rate_sheet_cell_overrides WHERE product_code = 'OVRT30'")
        .execute(&pool)
        .await
        .unwrap();

    let url = stub_index(FIXTURE).await;
    let app = make_app(&pool, &url);
    let admin = testkit::token(testkit::SUB_ADMIN);

    // Baseline import at par 7.29.
    let (status, body) = call(
        &app,
        "POST",
        "/api/admin/rate-index/import",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // Generated price at 7.25:30 (par 7.29, margin 1.0) — the same math the
    // CONV30 assertions use.
    let generated_before: f64 = {
        let spec: Value = sqlx::query_scalar(
            "SELECT generated_spec FROM rate_sheets WHERE key = 'OVRT30' AND status = 'draft'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let parsed = mpex::rules::rate_sheet::RateSheetSpec::parse(&spec).unwrap();
        parsed.price(7.25, 30).expect("cell priced")
    };
    assert!((generated_before - 98.872).abs() < 0.001);

    // Patch two cells off-curve, one of which falls out of the ladder after
    // the shift (5.875 is the low edge of the par-7.29 window).
    let (status, body) = call(
        &app,
        "PATCH",
        "/api/rate-sheets/OVRT30/cells",
        Some(&admin),
        Some(json!({"cells": {"7.25:30": 98.5, "5.875:30": 97.0}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    let stored: Vec<(f64, i32, f64)> = sqlx::query_as(
        "SELECT rate, lock_term_days, delta FROM rate_sheet_cell_overrides
         WHERE product_code = 'OVRT30' ORDER BY rate",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(stored.len(), 2, "{stored:?}");
    // 98.5 - 98.872 = -0.372.
    let delta_725 = stored
        .iter()
        .find(|(r, t, _)| (*r, *t) == (7.25, 30))
        .unwrap()
        .2;
    assert!((delta_725 - (-0.372)).abs() < 0.001, "delta {delta_725}");

    // Reverting a cell to its curve price clears the override.
    let (status, _) = call(
        &app,
        "PATCH",
        "/api/rate-sheets/OVRT30/cells",
        Some(&admin),
        Some(json!({"cells": {"7.25:45": 99.0}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let gen_45: f64 = {
        let spec: Value = sqlx::query_scalar(
            "SELECT generated_spec FROM rate_sheets WHERE key = 'OVRT30' AND status = 'draft'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        mpex::rules::rate_sheet::RateSheetSpec::parse(&spec)
            .unwrap()
            .price(7.25, 45)
            .unwrap()
    };
    let (status, _) = call(
        &app,
        "PATCH",
        "/api/rate-sheets/OVRT30/cells",
        Some(&admin),
        Some(json!({"cells": {"7.25:45": gen_45}})),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rate_sheet_cell_overrides
         WHERE product_code = 'OVRT30' AND rate = 7.25 AND lock_term_days = 45",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(remaining, 0, "revert-to-curve clears the override");

    // The sheet detail endpoint exposes the overrides for the grid editor.
    let (status, body) = call(&app, "GET", "/api/rate-sheets/OVRT30", Some(&admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["overrides"].as_array().unwrap().len(), 2, "{body}");
    assert_eq!(
        body["draft"]["generatedMeta"]["parRate"],
        json!(7.29),
        "{body}"
    );
    assert_eq!(
        body["draft"]["generatedMeta"]["baselineLockTermDays"],
        json!(30),
        "{body}"
    );

    // Shifted index (+1.00 on the 30 Yr. Fixed) — new par 8.29, so the
    // ladder window moves up: 7.25 stays inside, 5.875 falls out.
    let shifted: &'static str = Box::leak(FIXTURE.replace("7.29%", "8.29%").into_boxed_str());
    let url2 = stub_index(shifted).await;
    let app2 = make_app(&pool, &url2);
    let (status, body) = call(
        &app2,
        "POST",
        "/api/admin/rate-index/import",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let import_id = body["importId"].as_str().unwrap().to_string();

    // 7.25:30 survived at exactly generated_new + delta.
    let (spec, generated): (Value, Value) = sqlx::query_as(
        "SELECT spec, generated_spec FROM rate_sheets WHERE key = 'OVRT30' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let spec = mpex::rules::rate_sheet::RateSheetSpec::parse(&spec).unwrap();
    let gen = mpex::rules::rate_sheet::RateSheetSpec::parse(&generated).unwrap();
    let expected = gen.price(7.25, 30).unwrap() + delta_725;
    assert!(
        (spec.price(7.25, 30).unwrap() - expected).abs() < 0.0005,
        "cell {} vs expected {expected}",
        spec.price(7.25, 30).unwrap()
    );
    // Untouched cells match the pure curve exactly.
    assert_eq!(spec.price(7.5, 30), gen.price(7.5, 30));

    // 5.875 fell out of the ladder: override row gone, drop audit-logged.
    let fallen: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM rate_sheet_cell_overrides
         WHERE product_code = 'OVRT30' AND rate = 5.875",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(fallen, 0, "fallen override dropped");
    assert!(
        spec.price(5.875, 30).is_none(),
        "5.875 not in shifted ladder"
    );

    let detail: Value = sqlx::query_scalar(
        "SELECT detail FROM audit_events
         WHERE action = 'rate_index.import' AND artifact_key = $1",
    )
    .bind(&import_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    let dropped = detail["overridesDropped"].as_array().unwrap();
    assert!(
        dropped
            .iter()
            .any(|d| d["productCode"] == "OVRT30" && d["rate"] == json!(5.875)),
        "dropped overrides reported: {dropped:?}"
    );
    assert!(detail["overridesApplied"].as_i64().unwrap() >= 1);

    // Cleanup so reruns stay deterministic.
    sqlx::query("DELETE FROM rate_sheet_cell_overrides WHERE product_code = 'OVRT30'")
        .execute(&pool)
        .await
        .unwrap();
}
