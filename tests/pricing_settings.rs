//! Lender margin configuration integration tests (MPE-398): gating,
//! global settings round-trip, per-product override precedence, audit
//! rows, and validation. Gated on DATABASE_URL (set in CI).

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::pricing::settings::{margin_for, DEFAULT_MARGIN};
use mpex::rules::snapshot::SnapshotStore;

/// These tests mutate one shared global settings row, so they must not
/// run concurrently with each other.
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn make_app(pool: &PgPool) -> Router {
    api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    })
}

async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    Some(pool)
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

/// Deterministic product for margin tests.
async fn seed_product(pool: &PgPool) {
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ('MARGINTEST') ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ('MARGINTEST', 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'Margin test product',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', '',
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("UPDATE product_versions SET spec = spec - 'margin' WHERE key = 'MARGINTEST' AND status = 'draft'")
        .execute(pool)
        .await
        .unwrap();
}

async fn reset_global(pool: &PgPool) {
    sqlx::query(
        "INSERT INTO pricing_settings (key, value) VALUES ('lenderMargin', '1.0')
         ON CONFLICT (key) DO UPDATE SET value = '1.0'",
    )
    .execute(pool)
    .await
    .unwrap();
}

#[tokio::test]
async fn pricing_settings_gating() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping pricing_settings test");
        return;
    };
    let _guard = LOCK.lock().await;
    let app = make_app(&pool);

    let viewer = testkit::viewer_token();
    let pricer = testkit::pricer_token();
    for token in [None, Some(viewer.as_str()), Some(pricer.as_str())] {
        let (status, _) = call(
            &app,
            "PUT",
            "/api/admin/pricing-settings",
            token,
            Some(json!({ "lenderMargin": 1.25 })),
        )
        .await;
        assert!(
            matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN),
            "expected 401/403 for {token:?}, got {status}"
        );
    }
    let (status, _) = call(
        &app,
        "PUT",
        "/api/admin/pricing-settings",
        Some(&testkit::admin_token()),
        Some(json!({ "lenderMargin": 1.25 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    reset_global(&pool).await;
}

#[tokio::test]
async fn global_margin_roundtrip_and_audit() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping pricing_settings test");
        return;
    };
    let _guard = LOCK.lock().await;
    reset_global(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();

    let (status, body) = call(
        &app,
        "GET",
        "/api/admin/pricing-settings",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["lenderMargin"].as_f64().unwrap(), 1.0);

    let (status, _) = call(
        &app,
        "PUT",
        "/api/admin/pricing-settings",
        Some(&admin),
        Some(json!({ "lenderMargin": 1.375 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let (_, body) = call(
        &app,
        "GET",
        "/api/admin/pricing-settings",
        Some(&admin),
        None,
    )
    .await;
    assert_eq!(body["lenderMargin"].as_f64().unwrap(), 1.375);

    let audited: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM audit_events
         WHERE action = 'pricing_settings.put' AND artifact_key = 'lenderMargin')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(audited, "margin write must be audited");
    reset_global(&pool).await;
}

#[tokio::test]
async fn product_margin_overrides_global_then_inherits() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping pricing_settings test");
        return;
    };
    let _guard = LOCK.lock().await;
    reset_global(&pool).await;
    seed_product(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();

    // No override: inherits the global 1.0.
    assert_eq!(margin_for(&pool, "MARGINTEST").await.unwrap(), 1.0);

    // Set override 0.5: wins over the global.
    let (status, body) = call(
        &app,
        "PUT",
        "/api/admin/products/MARGINTEST/margin",
        Some(&admin),
        Some(json!({ "margin": 0.5 })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["effectiveMargin"].as_f64().unwrap(), 0.5);
    assert_eq!(margin_for(&pool, "MARGINTEST").await.unwrap(), 0.5);

    // Move the global: override still wins.
    sqlx::query("UPDATE pricing_settings SET value = '2.0' WHERE key = 'lenderMargin'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(margin_for(&pool, "MARGINTEST").await.unwrap(), 0.5);

    // Clear the override: inherits the moved global.
    let (status, body) = call(
        &app,
        "PUT",
        "/api/admin/products/MARGINTEST/margin",
        Some(&admin),
        Some(json!({ "margin": null })),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["effectiveMargin"].as_f64().unwrap(), 2.0);

    let audited: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM audit_events
         WHERE action = 'product.margin.put' AND artifact_key = 'MARGINTEST')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(audited, "product margin write must be audited");

    // Products list exposes the raw override field.
    let (_, body) = call(
        &app,
        "GET",
        "/api/products",
        Some(&testkit::viewer_token()),
        None,
    )
    .await;
    let row = body["products"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == "MARGINTEST")
        .expect("seeded product listed");
    assert!(row["margin"].is_null(), "cleared override lists as null");

    reset_global(&pool).await;
}

#[tokio::test]
async fn margin_validation() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping pricing_settings test");
        return;
    };
    let _guard = LOCK.lock().await;
    seed_product(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();

    for bad in [
        json!({ "lenderMargin": 6.0 }),
        json!({ "lenderMargin": -6.0 }),
    ] {
        let (status, _) = call(
            &app,
            "PUT",
            "/api/admin/pricing-settings",
            Some(&admin),
            Some(bad),
        )
        .await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
    let (status, _) = call(
        &app,
        "PUT",
        "/api/admin/products/MARGINTEST/margin",
        Some(&admin),
        Some(json!({ "margin": 5.5 })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, _) = call(
        &app,
        "PUT",
        "/api/admin/products/NOSUCH/margin",
        Some(&admin),
        Some(json!({ "margin": 1.0 })),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn missing_settings_row_falls_back_to_default() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping pricing_settings test");
        return;
    };
    let _guard = LOCK.lock().await;
    sqlx::query("DELETE FROM pricing_settings WHERE key = 'lenderMargin'")
        .execute(&pool)
        .await
        .unwrap();
    seed_product(&pool).await;
    assert_eq!(
        margin_for(&pool, "MARGINTEST").await.unwrap(),
        DEFAULT_MARGIN
    );
    reset_global(&pool).await;
}
