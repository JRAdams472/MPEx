//! Governed product catalog create/edit integration tests (MPE-449 phase 7):
//! validation, referential integrity, role gating, audit evidence,
//! deactivation semantics, and next-request visibility to product search.
//! Gated on DATABASE_URL (set in CI).

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::rules::snapshot::SnapshotStore;

/// These tests create/mutate shared catalog rows keyed by fixed fixture
/// codes, so they must not run concurrently with each other.
static LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    mpex::seed::run(&pool, "seed").await.unwrap();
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

/// Valid write payload for the PADM* fixture family. Defaults bind the
/// seeded shared conventional base and the harborview investor; tests
/// override individual fields to probe validation.
fn valid_write() -> Value {
    json!({
        "name": "Admin fixture product",
        "description": "product_admin integration fixture",
        "loanType": "conventional",
        "amortization": "fixed",
        "termMonths": 360,
        "exactTermMonths": 360,
        "armInitialFixedMonths": null,
        "interestOnly": "none",
        "agency": "non-agency",
        "investor": "harborview-financial",
        "executionPaths": ["manual"],
        "productFamily": "non-agency",
        "eligibilityBase": "eligibility.base.conventionalFixed",
        "rateSheetKey": null,
        "catalogLane": "test",
        "active": true,
        "prevalidation": null,
        "armIndex": null,
        "armMargin": null,
        "armCapFamily": null
    })
}

async fn cleanup(pool: &PgPool) {
    sqlx::query("DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code IN ('PADMNEW','PADMEDIT','PADMBAD','PADMEVAL'))")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM products WHERE code IN ('PADMNEW','PADMEDIT','PADMBAD','PADMEVAL')")
        .execute(pool)
        .await
        .unwrap();
}

#[tokio::test]
async fn create_product_persists_and_audits() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let mut body = valid_write();
    body["code"] = json!("PADMNEW");
    let (status, res) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{res}");
    assert_eq!(res["product"]["code"], json!("PADMNEW"));
    assert_eq!(res["product"]["productFamily"], json!("non-agency"));
    assert_eq!(res["product"]["executionPaths"], json!(["manual"]));

    // Visible on the shared read surface.
    let (status, list) = call(&app, "GET", "/api/products", Some(&token), None).await;
    assert_eq!(status, StatusCode::OK);
    let row = list["products"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["code"] == json!("PADMNEW"))
        .expect("created product listed");
    assert_eq!(row["loanType"], json!("conventional"));

    // Audit row carries the after-state.
    let detail: Value = sqlx::query_scalar(
        "SELECT detail FROM audit_events WHERE action = 'product.create' AND artifact_key = 'PADMNEW' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("product.create audit row");
    assert_eq!(detail["created"]["name"], json!("Admin fixture product"));
    assert_eq!(detail["created"]["agency"], json!("non-agency"));

    cleanup(&pool).await;
}

#[tokio::test]
async fn create_rejects_structural_errors_with_field_errors_and_writes_nothing() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let mut body = valid_write();
    body["code"] = json!("PADMBAD");
    body["loanType"] = json!("subprime");
    body["prevalidation"] = json!({"version": 1, "source": {}, "rules": []});
    let (status, res) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    let fields = res["fields"].as_object().expect("field-level errors");
    assert!(fields.contains_key("loanType"), "{fields:?}");
    assert!(fields.contains_key("prevalidation"), "{fields:?}");

    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM products WHERE code = 'PADMBAD')")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!exists, "invalid write must not persist anything");
}

/// Phase 8 lifecycle: drafts may carry broken references — the catalog is a
/// working copy until publish. Publish-time referential validation rejects
/// the whole publication with product-scoped field errors and nothing stamps.
#[tokio::test]
async fn publish_rejects_invalid_product_references_with_field_errors() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let mut body = valid_write();
    body["code"] = json!("PADMBAD");
    body["investor"] = json!("no-such-investor");
    body["eligibilityBase"] = json!("eligibility.base.doesNotExist");
    body["rateSheetKey"] = json!("NOSUCHSHEET");
    let (status, res) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::CREATED,
        "structurally valid draft with broken references must persist: {res}"
    );

    let (status, res) = call(
        &app,
        "POST",
        "/api/publications",
        Some(&token),
        Some(json!({ "label": "padm-invalid-publish" })),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    let fields = res["fields"].as_object().expect("publish field errors");
    assert!(
        fields
            .keys()
            .any(|k| k.contains("PADMBAD") && k.contains("investor")),
        "{fields:?}"
    );
    assert!(
        fields.keys().any(|k| k.contains("eligibilityBase")),
        "{fields:?}"
    );
    assert!(
        fields.keys().any(|k| k.contains("rateSheetKey")),
        "{fields:?}"
    );

    // Nothing stamped: no publication row, no published product version.
    let pubs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM publications WHERE label = 'padm-invalid-publish'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(pubs, 0, "failed publish must roll back the publication row");
    let stamped: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM product_versions WHERE key = 'PADMBAD' AND status = 'published')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!stamped, "invalid product must never reach published state");

    cleanup(&pool).await;
}

#[tokio::test]
async fn create_conflict_on_existing_code() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let mut body = valid_write();
    body["code"] = json!("PADMNEW");
    let (status, _) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let (status, res) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{res}");

    cleanup(&pool).await;
}

#[tokio::test]
async fn validation_shape_rules_are_enforced() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    // ARM without the initial fixed period is rejected.
    let mut body = valid_write();
    body["code"] = json!("PADMBAD");
    body["amortization"] = json!("arm");
    body["armInitialFixedMonths"] = Value::Null;
    let (status, res) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    assert!(
        res["fields"]["armInitialFixedMonths"]
            .as_str()
            .unwrap()
            .contains("required"),
        "{res}"
    );

    // Duplicate execution paths and bad lane values are rejected.
    let mut body = valid_write();
    body["code"] = json!("PADMBAD");
    body["executionPaths"] = json!(["manual", "manual"]);
    body["catalogLane"] = json!("production");
    body["termMonths"] = json!(0);
    let (status, res) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{res}");
    let fields = res["fields"].as_object().unwrap();
    assert!(fields.contains_key("executionPaths"), "{fields:?}");
    assert!(fields.contains_key("catalogLane"), "{fields:?}");
    assert!(fields.contains_key("termMonths"), "{fields:?}");
}

#[tokio::test]
async fn update_replaces_catalog_fields_and_audits_before_after() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let mut body = valid_write();
    body["code"] = json!("PADMEDIT");
    let (status, _) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    let mut edit = valid_write();
    edit["name"] = json!("Admin fixture renamed");
    edit["interestOnly"] = json!("optional");
    edit["exactTermMonths"] = json!(300);
    let (status, res) = call(
        &app,
        "PUT",
        "/api/admin/products/PADMEDIT",
        Some(&token),
        Some(edit),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["product"]["name"], json!("Admin fixture renamed"));
    assert_eq!(res["product"]["interestOnly"], json!("optional"));
    assert_eq!(res["product"]["exactTermMonths"], json!(300));

    let detail: Value = sqlx::query_scalar(
        "SELECT detail FROM audit_events WHERE action = 'product.update' AND artifact_key = 'PADMEDIT' ORDER BY id DESC LIMIT 1",
    )
    .fetch_one(&pool)
    .await
    .expect("product.update audit row");
    assert_eq!(
        detail["changes"]["name"]["before"],
        json!("Admin fixture product")
    );
    assert_eq!(
        detail["changes"]["name"]["after"],
        json!("Admin fixture renamed")
    );
    assert_eq!(
        detail["changes"]["interestOnly"]["after"],
        json!("optional")
    );

    cleanup(&pool).await;
}

#[tokio::test]
async fn deactivate_hides_from_default_search_and_audits_deactivate() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let mut body = valid_write();
    body["code"] = json!("PADMEVAL");
    let (status, _) = call(
        &app,
        "POST",
        "/api/admin/products",
        Some(&token),
        Some(body),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);

    // Next-request visibility: the just-created product evaluates in product
    // search immediately, with no reseed or restart.
    let search = json!({
        "version": 1,
        "mode": "strict",
        "commonFacts": {
            "loan": {
                "purpose": "rateTermRefi", "amount": 450000, "ltv": 80.0,
                "cltv": 80.0, "hcltv": 80.0, "tltv": 80.0, "totalDti": 36.0, "units": 1
            },
            "property": {"type": "sfr", "occupancy": "primary", "state": "TX", "ruralEligible": false},
            "borrower": {"creditScore": 740, "minimumDecisionCreditScore": 740, "amiRatio": 105, "reservesMonths": 6},
            "existingLoan": {
                "agency": "non-agency", "type": "conventional", "monthsSeasoned": 24,
                "paymentHistory": {"current": true, "latePayments12Months": 0}
            }
        },
        "asOf": "draft",
        "includeIneligible": true,
        "constraints": {"products": ["PADMEVAL"], "catalogLane": "test"}
    });
    let (status, res) = call(
        &app,
        "POST",
        "/api/evaluate/product-search",
        Some(&token),
        Some(search.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert!(
        res["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["product"]["code"] == json!("PADMEVAL")),
        "created product visible to next-request evaluation: {res}"
    );

    // Deactivate through the write surface.
    let mut edit = valid_write();
    edit["active"] = json!(false);
    let (status, res) = call(
        &app,
        "PUT",
        "/api/admin/products/PADMEVAL",
        Some(&token),
        Some(edit),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["product"]["active"], json!(false));

    // Catalog row preserved, but hidden from evaluation even when directly
    // requested: the scan loads active rows only.
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM products WHERE code = 'PADMEVAL')")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(exists, "deactivation must not delete the catalog row");
    let (status, res) = call(
        &app,
        "POST",
        "/api/evaluate/product-search",
        Some(&token),
        Some(search),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert!(
        !res["results"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["product"]["code"] == json!("PADMEVAL")),
        "inactive product must not evaluate: {res}"
    );

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE artifact_key = 'PADMEVAL' ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(
        actions.contains(&"product.deactivate".to_string()),
        "{actions:?}"
    );

    cleanup(&pool).await;
}

#[tokio::test]
async fn role_gating_rejects_viewer_pricer_and_service() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    cleanup(&pool).await;
    let app = make_app(&pool);

    for token in [
        testkit::viewer_token(),
        testkit::pricer_token(),
        testkit::svc_token(),
    ] {
        let mut body = valid_write();
        body["code"] = json!("PADMNEW");
        let (status, _) = call(
            &app,
            "POST",
            "/api/admin/products",
            Some(&token),
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        let (status, _) = call(
            &app,
            "PUT",
            "/api/admin/products/PADMNEW",
            Some(&token),
            Some(valid_write()),
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
    }

    // No hard-delete route exists on the product surface at all.
    let token = testkit::admin_token();
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/admin/products/PADMNEW")
                .header("authorization", format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        res.status() == StatusCode::METHOD_NOT_ALLOWED || res.status() == StatusCode::NOT_FOUND,
        "no delete path may exist: {}",
        res.status()
    );
}

#[tokio::test]
async fn unknown_product_update_is_not_found() {
    let _guard = LOCK.lock().await;
    let Some(pool) = pool().await else { return };
    let app = make_app(&pool);
    let token = testkit::admin_token();

    let (status, _) = call(
        &app,
        "PUT",
        "/api/admin/products/NOSUCHPROD",
        Some(&token),
        Some(valid_write()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}
