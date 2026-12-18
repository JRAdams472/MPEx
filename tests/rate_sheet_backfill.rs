//! MPE-408 regression coverage for the sample-project legacy ladder backfill.
//! Gated on DATABASE_URL; skips locally otherwise.

use std::sync::Arc;

use axum::body::{to_bytes, Body};
use axum::http::{Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

use mpex::api::{self, AppState};
use mpex::auth::testkit;
use mpex::pricing::curve::{generate_ladder, CurveConfig};
use mpex::rate_index::backfill::backfill_legacy_ladders;
use mpex::rules::snapshot::SnapshotStore;

const BASE: &str = "BFBASE";
const DERIVED: &str = "BFDERIVED";
const MANUAL: &str = "BFMANUAL";
const AUDIT: &str = "BFAUDIT";
const TS: &str = "2025-11-01T00:00:00Z";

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

async fn call(app: &Router, body: Value) -> (StatusCode, Value) {
    let req = Request::builder()
        .method("POST")
        .uri("/api/evaluate/pricing")
        .header("content-type", "application/json")
        .header(
            "authorization",
            format!("Bearer {}", testkit::admin_token()),
        )
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let bytes = to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn seed_products(pool: &PgPool) {
    for (code, label, base, adj) in [
        (BASE, Some("30 Yr. Fixed"), None, 0.0),
        (DERIVED, None, Some(BASE), -0.25),
        (MANUAL, None, None, 0.0),
        (AUDIT, Some("30 Yr. Fixed"), None, 0.0),
    ] {
        sqlx::query(
            "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, published_at, spec)
         VALUES ($1, 'published', 'dev', '2025-11-01T00:00:00Z'::timestamptz,
                 jsonb_strip_nulls(jsonb_build_object(
             'name', $1,
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'description', '',
             'mndLabel', $2,
             'baseProductCode', $3,
             'rateAdjustment', $4,
             'catalogLane', 'test'
         )))",
        )
        .bind(code)
        .bind(label)
        .bind(base)
        .bind(adj)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn legacy_spec(rate: f64) -> Value {
    json!({
        "rates": [rate],
        "lockTerms": [30],
        "prices": { format!("{rate}:30"): 100.0 }
    })
}

async fn insert_publication(pool: &PgPool, label: &str) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO publications (label, published_at)
         VALUES ($1, '2025-11-01T00:00:00Z'::timestamptz) RETURNING id",
    )
    .bind(label)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn link_import(pool: &PgPool, publication_id: Uuid) {
    sqlx::query(
        "INSERT INTO rate_index_imports
             (fetched_at, source_url, content_hash, rates, imported_by, publication_id)
         VALUES ('2025-11-01T00:00:00Z'::timestamptz, 'https://example.invalid/mnd',
                 'bf-hash', '{}', 'bf-test', $1)",
    )
    .bind(publication_id)
    .execute(pool)
    .await
    .unwrap();
}

async fn insert_sheet(
    pool: &PgPool,
    key: &str,
    status: &str,
    rate: f64,
    publication_id: Option<Uuid>,
) {
    sqlx::query(
        "INSERT INTO rate_sheets (key, status, published_at, publication_id, spec)
         VALUES ($1, $2,
                 CASE WHEN $2 = 'published' THEN '2025-11-01T00:00:00Z'::timestamptz ELSE NULL END,
                 $3, $4)",
    )
    .bind(key)
    .bind(status)
    .bind(publication_id)
    .bind(legacy_spec(rate))
    .execute(pool)
    .await
    .unwrap();
}

async fn specs_for(pool: &PgPool, key: &str) -> Vec<(String, Value, Option<Value>, Option<Value>)> {
    sqlx::query_as::<_, (String, Value, Option<Value>, Option<Value>)>(
        "SELECT status, spec, generated_spec, generated_meta
         FROM rate_sheets WHERE key = $1 ORDER BY status",
    )
    .bind(key)
    .fetch_all(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn backfill_expands_legacy_import_rows_and_preserves_manual_sheets() {
    let Some(pool) = pool().await else {
        eprintln!("DATABASE_URL unset — skipping rate_sheet_backfill test");
        return;
    };
    seed_products(&pool).await;
    sqlx::query("DELETE FROM rate_sheets WHERE key IN ($1, $2, $3, $4)")
        .bind(BASE)
        .bind(DERIVED)
        .bind(MANUAL)
        .bind(AUDIT)
        .execute(&pool)
        .await
        .unwrap();

    let import_publication = insert_publication(&pool, "bf-import").await;
    link_import(&pool, import_publication).await;
    let audit_publication = insert_publication(&pool, "bf-unlinked-publication").await;

    insert_sheet(&pool, BASE, "published", 7.29, Some(import_publication)).await;
    insert_sheet(&pool, BASE, "draft", 7.29, None).await;
    // A publish/promotion copy of the imported row inherits the import's
    // provenance through the matching key+anchor and is backfilled too.
    insert_sheet(&pool, BASE, "published", 7.29, Some(audit_publication)).await;
    insert_sheet(&pool, DERIVED, "published", 7.04, Some(import_publication)).await;
    insert_sheet(&pool, MANUAL, "published", 6.99, Some(audit_publication)).await;
    insert_sheet(&pool, AUDIT, "published", 6.5, Some(audit_publication)).await;

    let first = backfill_legacy_ladders(&pool).await.unwrap();
    assert!(first.updated_keys.contains(&BASE.to_string()), "{first:?}");
    assert!(
        first.updated_keys.contains(&DERIVED.to_string()),
        "{first:?}"
    );
    assert!(
        !first.updated_keys.contains(&MANUAL.to_string()),
        "{first:?}"
    );
    assert!(
        !first.updated_keys.contains(&AUDIT.to_string()),
        "unlinked published artifact must not rewrite: {first:?}"
    );

    let expected_base = generate_ladder(7.29, 1.0, &CurveConfig::default()).unwrap();
    let expected_derived = generate_ladder(7.04, 1.0, &CurveConfig::default()).unwrap();

    let base_rows = specs_for(&pool, BASE).await;
    assert_eq!(base_rows.len(), 3);
    for (_, spec, generated, meta) in &base_rows {
        assert_eq!(spec, &expected_base);
        assert_eq!(generated.as_ref(), Some(&expected_base));
        let meta = meta.as_ref().expect("backfilled metadata");
        assert_eq!(meta["parRate"], json!(7.29));
        assert_eq!(meta["margin"], json!(1.0));
        assert_eq!(meta["source"], json!("index:30 Yr. Fixed"));
        assert_eq!(meta["backfilled"], json!(true));
    }

    let derived_rows = specs_for(&pool, DERIVED).await;
    assert_eq!(derived_rows.len(), 1);
    assert_eq!(derived_rows[0].1, expected_derived);
    assert_eq!(
        derived_rows[0].3.as_ref().unwrap()["source"],
        json!("base:BFBASE")
    );
    assert_eq!(
        derived_rows[0].3.as_ref().unwrap()["adjustment"],
        json!(-0.25)
    );

    let base_meta: Vec<_> = base_rows
        .iter()
        .map(|(status, _, _, meta)| (status.as_str(), meta.as_ref().unwrap()))
        .collect();
    let published_linked: Vec<_> = base_meta
        .iter()
        .filter(|(status, _)| *status == "published")
        .map(|(_, meta)| meta["importLinked"].clone())
        .collect();
    assert_eq!(published_linked.len(), 2);
    assert_eq!(
        published_linked
            .iter()
            .filter(|linked| **linked == json!(true))
            .count(),
        1
    );
    assert_eq!(
        base_meta
            .iter()
            .find(|(status, _)| *status == "draft")
            .unwrap()
            .1["importLinked"],
        json!(false)
    );
    assert!(base_rows.iter().any(|(_, _, _, meta)| meta
        .as_ref()
        .is_some_and(|m| m["provenance"] == json!("rate-index-copy"))));

    let manual_rows = specs_for(&pool, MANUAL).await;
    assert_eq!(manual_rows.len(), 1);
    assert_eq!(manual_rows[0].1, legacy_spec(6.99));
    assert_eq!(manual_rows[0].2, None);
    assert_eq!(manual_rows[0].3, None);

    let audit_rows = specs_for(&pool, AUDIT).await;
    assert_eq!(audit_rows.len(), 1);
    assert_eq!(audit_rows[0].1, legacy_spec(6.5));
    assert_eq!(audit_rows[0].2, None);
    assert_eq!(audit_rows[0].3, None);

    // Historic asOf pricing now sees a full ladder: off-grid versus the old
    // single rate, and a non-baseline lock term.
    let app = make_app(&pool);
    let (status, body) = call(
        &app,
        json!({
            "loan": {
                "loan": {"ltv": 80.0},
                "borrower": {"creditScore": 760},
                "scenario": {"lockTermDays": 60}
            },
            "products": [BASE],
            "rate": 7.25,
            "lockTermDays": 60,
            "asOf": TS
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let line = &body["priced"][0]["lines"][0];
    assert_eq!(line["rate"], json!(7.25));
    assert_eq!(line["lockTermDays"], json!(60));
    assert_eq!(line["basePrice"], expected_base["prices"]["7.25:60"]);

    // A copy inserted after the first pass still inherits provenance from
    // the already-backfilled import row. This exercises the resumable-anchor
    // path: the direct import row is no longer in the candidate scan because
    // it now has generated_spec.
    let late_publication = insert_publication(&pool, "bf-late-copy").await;
    insert_sheet(&pool, BASE, "published", 7.29, Some(late_publication)).await;
    let second = backfill_legacy_ladders(&pool).await.unwrap();
    assert_eq!(second.updated_rows, 1, "{second:?}");
    assert_eq!(second.updated_keys, vec![BASE.to_string()]);

    let third = backfill_legacy_ladders(&pool).await.unwrap();
    assert_eq!(third.updated_rows, 0, "third run is idempotent: {third:?}");
}
