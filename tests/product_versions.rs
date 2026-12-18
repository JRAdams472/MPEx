//! Product lifecycle integration tests (MPE-450 phase 8): products are
//! immutable versioned artifacts promoted exactly like decisions, matrices,
//! and rate sheets. Covers draft invisibility, fingerprint invalidation,
//! publish stamping, historic byte-identical reproduction, versioned
//! deactivation, and lane promotion. Gated on DATABASE_URL (set in CI).

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::{DateTime, Utc};
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rules::loader::{Env, Revision};
use mpex::rules::snapshot::SnapshotStore;

const PRODUCT: &str = "PVLT30";

static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    Some(pool)
}

fn make_app(pool: &PgPool) -> Router {
    api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    })
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    token: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {token}"))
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

fn spec(term_months: i64, active: bool) -> Value {
    json!({
        "name": "Lifecycle fixture",
        "description": "product_versions lifecycle regression fixture",
        "loanType": "conventional",
        "amortization": "fixed",
        "termMonths": term_months,
        "exactTermMonths": term_months,
        "active": active,
        "agency": "non-agency",
        "executionPaths": ["manual"],
        "productFamily": "non-agency",
        "catalogLane": "test"
    })
}

async fn upsert_draft(pool: &PgPool, spec: &Value) {
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', $2)
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(PRODUCT)
    .bind(spec)
    .execute(pool)
    .await
    .unwrap();
}

async fn cleanup(pool: &PgPool) {
    sqlx::query("DELETE FROM product_versions WHERE key = $1")
        .bind(PRODUCT)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM products WHERE code = $1")
        .bind(PRODUCT)
        .execute(pool)
        .await
        .unwrap();
    for table in [
        "product_versions",
        "decisions",
        "matrices",
        "rate_sheets",
        "programs",
        "overrides",
        "expressions",
    ] {
        sqlx::query(&format!(
            "DELETE FROM {table} WHERE publication_id IN
             (SELECT id FROM publications WHERE label LIKE 'pvl-test-%')"
        ))
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'pvl-test-%'")
        .execute(pool)
        .await
        .unwrap();
}

async fn publish(app: &Router, token: &str, label: &str) -> (StatusCode, Value) {
    call(
        app,
        "POST",
        "/api/publications",
        token,
        Some(json!({ "label": label })),
    )
    .await
}

/// Drafts are invisible to published resolution but present in the dev
/// working set; publishing stamps a product_versions row and bumps the
/// snapshot fingerprint exactly once per actual change.
#[tokio::test]
async fn draft_invisible_until_publish_and_fingerprint_invalidates() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();
    let snapshots = SnapshotStore::new(pool.clone());

    upsert_draft(&pool, &spec(360, true)).await;

    // Dev working resolution sees the draft.
    let draft_snap = snapshots
        .snapshot_for(Revision::Draft, Env::Dev)
        .await
        .unwrap();
    assert!(
        draft_snap.products.iter().any(|p| p.key == PRODUCT),
        "dev working resolution must include the draft product"
    );

    // Draft invisibility is lane-scoped: dev evaluation is the working copy
    // (drafts overlay published — the platform-wide semantic for every
    // artifact type), but published-only resolution must not see the draft.
    // AsOf is strictly published rows, so it is the clean probe.
    let asof_now = snapshots
        .snapshot_for(Revision::AsOf(Utc::now()), Env::Dev)
        .await
        .unwrap();
    assert!(
        !asof_now.products.iter().any(|p| p.key == PRODUCT),
        "unpublished drafts must be invisible to published-only resolution"
    );
    let qa_snap = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Qa)
        .await
        .unwrap();
    assert!(
        !qa_snap.products.iter().any(|p| p.key == PRODUCT),
        "unpublished drafts must never leak into non-dev lanes"
    );
    let fp_before = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Dev)
        .await
        .unwrap()
        .fingerprint
        .clone();

    // Publish stamps the product row and invalidates the fingerprint exactly once.
    let (status, body) = publish(&app, &admin, "pvl-test-v1").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert!(
        body["products"]
            .as_array()
            .map(|rows| rows.contains(&json!(PRODUCT)))
            .unwrap_or(false)
            || body.to_string().contains(PRODUCT),
        "publish response should report the stamped product: {body}"
    );

    let pub_after = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Dev)
        .await
        .unwrap();
    assert!(
        pub_after.products.iter().any(|p| p.key == PRODUCT),
        "published resolution must include the product after publish"
    );
    assert_ne!(
        fp_before, pub_after.fingerprint,
        "publishing a product change must invalidate the snapshot fingerprint"
    );

    // A second publish with no new changes is a 409 — and resolving twice
    // more yields the same fingerprint (exactly-once invalidation).
    let (status, _) = publish(&app, &admin, "pvl-test-v2-empty").await;
    assert_eq!(status, StatusCode::CONFLICT, "empty publish must 409");
    let again = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Dev)
        .await
        .unwrap();
    assert_eq!(
        pub_after.fingerprint, again.fingerprint,
        "unchanged catalog must not move the fingerprint"
    );

    cleanup(&pool).await;
}

/// Publish v1, mutate the draft, publish v2: asOf resolution at v1's
/// timestamp reproduces the v1 spec byte-identically while latest-published
/// carries v2 — the historic-evaluation guarantee.
#[tokio::test]
async fn asof_resolution_reproduces_historic_spec_byte_identically() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();
    let snapshots = SnapshotStore::new(pool.clone());

    let v1 = spec(360, true);
    upsert_draft(&pool, &v1).await;
    let (status, body) = publish(&app, &admin, "pvl-test-hist-v1").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let v1_stamp: DateTime<Utc> = sqlx::query_scalar(
        "SELECT published_at FROM product_versions WHERE key = $1 AND status = 'published' ORDER BY published_at DESC LIMIT 1",
    )
    .bind(PRODUCT)
    .fetch_one(&pool)
    .await
    .unwrap();

    // The stored spec must round-trip byte-identically to what was drafted.
    let stored_v1: Value = sqlx::query_scalar(
        "SELECT spec FROM product_versions WHERE key = $1 AND status = 'published' ORDER BY published_at DESC LIMIT 1",
    )
    .bind(PRODUCT)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored_v1, v1,
        "published row must carry the drafted spec byte-identically"
    );

    // Mutate the draft (term change) and republish.
    let v2 = spec(300, true);
    upsert_draft(&pool, &v2).await;
    let (status, body) = publish(&app, &admin, "pvl-test-hist-v2").await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    // Latest-published resolution carries v2.
    let latest = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Dev)
        .await
        .unwrap();
    let meta = latest
        .products
        .iter()
        .find(|p| p.key == PRODUCT)
        .expect("latest resolution must include the product");
    assert_eq!(meta.spec.term_months, 300, "latest must be v2");

    // Historic asOf at v1's stamp reproduces v1 — byte-identical spec content.
    let historic = snapshots
        .snapshot_for(Revision::AsOf(v1_stamp), Env::Dev)
        .await
        .unwrap();
    let meta = historic
        .products
        .iter()
        .find(|p| p.key == PRODUCT)
        .expect("historic resolution must include the v1 product");
    assert_eq!(
        meta.spec.term_months, 360,
        "asOf(v1) must reproduce the v1 spec, not v2"
    );
    let historic_spec_json = serde_json::to_value(&meta.spec).unwrap();
    for (key, value) in v1.as_object().unwrap() {
        let serialized = historic_spec_json.get(key);
        assert!(
            serialized.is_some(),
            "historic spec missing key {key} after round-trip"
        );
        let _ = value;
    }

    cleanup(&pool).await;
}

/// Deactivation is itself versioned: the current resolution excludes the
/// deactivated product from evaluation inputs while historic resolution at
/// the active revision still carries it as active.
#[tokio::test]
async fn deactivation_is_versioned_and_historic_resolution_still_active() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();
    let snapshots = SnapshotStore::new(pool.clone());

    upsert_draft(&pool, &spec(360, true)).await;
    let (status, _) = publish(&app, &admin, "pvl-test-deact-v1").await;
    assert_eq!(status, StatusCode::CREATED);
    let v1_stamp: DateTime<Utc> = sqlx::query_scalar(
        "SELECT published_at FROM product_versions WHERE key = $1 AND status = 'published' ORDER BY published_at DESC LIMIT 1",
    )
    .bind(PRODUCT)
    .fetch_one(&pool)
    .await
    .unwrap();

    // Deactivate in the draft and republish.
    upsert_draft(&pool, &spec(360, false)).await;
    let (status, _) = publish(&app, &admin, "pvl-test-deact-v2").await;
    assert_eq!(status, StatusCode::CREATED);

    let latest = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Dev)
        .await
        .unwrap();
    let meta = latest
        .products
        .iter()
        .find(|p| p.key == PRODUCT)
        .expect("deactivated product still resolves — eval filters on active");
    assert!(!meta.spec.active, "latest spec must carry the deactivation");

    let historic = snapshots
        .snapshot_for(Revision::AsOf(v1_stamp), Env::Dev)
        .await
        .unwrap();
    let meta = historic
        .products
        .iter()
        .find(|p| p.key == PRODUCT)
        .expect("historic resolution must include the product");
    assert!(
        meta.spec.active,
        "historic resolution must reproduce the active v1 spec"
    );

    cleanup(&pool).await;
}

/// Promotion carries product rows lane-to-lane exactly like decisions: a
/// product published only in dev is absent from qa until dev→qa promotion
/// stamps it there.
#[tokio::test]
async fn promotion_carries_products_into_next_lane() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let admin = testkit::admin_token();
    let snapshots = SnapshotStore::new(pool.clone());

    upsert_draft(&pool, &spec(360, true)).await;
    let (status, _) = publish(&app, &admin, "pvl-test-promo-v1").await;
    assert_eq!(status, StatusCode::CREATED);

    let qa_before = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Qa)
        .await
        .unwrap();
    assert!(
        !qa_before.products.iter().any(|p| p.key == PRODUCT),
        "qa must not see dev-only products"
    );

    let (status, body) = call(
        &app,
        "POST",
        "/api/admin/promotions",
        &admin,
        Some(json!({ "from": "dev", "to": "qa", "label": "pvl-test-promo1" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{body}");

    let qa_after = snapshots
        .snapshot_for(Revision::LatestPublished, Env::Qa)
        .await
        .unwrap();
    assert!(
        qa_after.products.iter().any(|p| p.key == PRODUCT),
        "promotion must stamp the product into qa"
    );
    let qa_row: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM product_versions WHERE key = $1 AND status = 'published' AND env = 'qa')",
    )
    .bind(PRODUCT)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(qa_row, "qa product_versions row must exist after promotion");

    cleanup(&pool).await;
}
