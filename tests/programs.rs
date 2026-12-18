//! Program/feature overlay tests (MPE-345): spec validation runs everywhere;
//! the acceptance scenarios are DB-gated on DATABASE_URL.
//!
//! Scenario (a): 96% LTV conventional purchase, AMI 75%, HomeReady-class
//! program requested — eligible where the base fails, no ficoLtv hits in
//! pricing, overlay cap matrix applied, full provenance.
//! Scenario (b): amount above the conforming limit — HighBalance-class
//! program auto-attaches with its adder matrix and auto provenance.

use serde_json::{json, Value};

use mpex::rules::program::ProgramSpec;

#[test]
fn program_spec_validation() {
    let valid = json!({
        "code": "x",
        "name": "X",
        "attachment": {"mode": "manual"},
    });
    assert!(
        ProgramSpec::parse(&valid, "x").is_ok(),
        "minimal spec parses"
    );
    assert!(
        ProgramSpec::parse(&valid, "y").is_err(),
        "code/key mismatch rejected"
    );

    let mut bad = valid.clone();
    bad["attachment"] = json!({"mode": "telepathic"});
    assert!(
        ProgramSpec::parse(&bad, "x").is_err(),
        "unknown mode rejected"
    );

    let mut bad = valid.clone();
    bad["attachment"] = json!({"mode": "auto"});
    assert!(
        ProgramSpec::parse(&bad, "x").is_err(),
        "auto without autoWhen rejected"
    );

    let mut bad = valid.clone();
    bad["attachment"] = json!({"mode": "auto", "autoWhen": "loan.ltv <="});
    assert!(
        ProgramSpec::parse(&bad, "x").is_err(),
        "broken autoWhen rejected"
    );
}

// ---------------------------------------------------------------------------
// DB-gated acceptance scenarios.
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

const PRODUCT: &str = "P45TEST";
const BASE_KEY: &str = "eligibility.base.p45test";
const READY: &str = "p45ready";
const HIGHBAL: &str = "p45highbal";
const INVESTOR: &str = "p45investor";
const INVESTOR_CORE: &str = "p45investorCore";

/// Serializes this file's DB-mutating tests against each other — publish
/// sweeps are global, so parallel mutation would interleave.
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

/// Minimal fail-condition decision in the composition shape: one LTV rule
/// emitting a structured base reason, verdict derived from reasons.
fn base_decision_jdm() -> Value {
    json!({
        "nodes": [
            {"id": "in", "type": "inputNode", "name": "Request"},
            {"id": "tbl", "type": "decisionTableNode", "name": "Rules",
             "content": {
                "hitPolicy": "first",
                "inputs": [{"id": "i1", "name": "LTV", "field": "loan.ltv"}],
                "outputs": [{"id": "o1", "name": "reason", "field": "reasons[]"}],
                "rules": [
                    {"_id": "r1", "i1": "> 95",
                     "o1": "{id: 'ltv.max', message: 'ltv exceeds 95%', source: 'base'}"}
                ]
             }},
            {"id": "fin", "type": "expressionNode", "name": "Verdict",
             "content": {"expressions": [
                {"id": "e1", "key": "eligible", "value": "len(reasons ?? []) == 0"},
                {"id": "e2", "key": "reasons", "value": "reasons ?? []"}
             ]}},
            {"id": "out", "type": "outputNode", "name": "Response"}
        ],
        "edges": [
            {"id": "e1", "sourceId": "in", "targetId": "tbl"},
            {"id": "e2", "sourceId": "tbl", "targetId": "fin"},
            {"id": "e3", "sourceId": "fin", "targetId": "out"}
        ]
    })
}

/// Thin product decision — no fail rules (always passes); composition with
/// the base is what matters.
fn product_decision_jdm() -> Value {
    json!({
        "nodes": [
            {"id": "in", "type": "inputNode", "name": "Request"},
            {"id": "fin", "type": "expressionNode", "name": "Verdict",
             "content": {"expressions": [
                {"id": "e1", "key": "eligible", "value": "true"},
                {"id": "e2", "key": "reasons", "value": "[]"},
                {"id": "e3", "key": "product", "value": format!("'{PRODUCT}'")}
             ]}},
            {"id": "out", "type": "outputNode", "name": "Response"}
        ],
        "edges": [
            {"id": "e1", "sourceId": "in", "targetId": "fin"},
            {"id": "e2", "sourceId": "fin", "targetId": "out"}
        ]
    })
}

/// HomeReady-class test program: waives the base LTV cap with a relaxation
/// re-check at 97%, requires AMI ≤ 80%, suppresses the ficoLtv group, and
/// activates its overlay cap matrix.
fn ready_spec() -> Value {
    json!({
        "code": READY,
        "name": "P45 Ready",
        "kind": "program",
        "appliesTo": {"loanTypes": ["conventional"], "amortization": ["fixed"]},
        "attachment": {
            "mode": "both",
            "autoWhen": "borrower.amiRatio <= 80 and loan.purpose == 'rateTermRefi'"
        },
        "eligibility": {
            "suppressReasons": ["ltv.max"],
            "relax": [
                {"reasonId": "ltv.max", "when": "loan.ltv > 97",
                 "message": "ltv exceeds 97% (ready cap)"}
            ],
            "additionalRules": [
                {"when": "borrower.amiRatio > 80", "reasonId": "ami.max",
                 "message": "requires AMI <= 80%"}
            ]
        },
        "pricing": {
            "suppressGroups": ["ficoLtv"],
            "matrices": ["llpa.p45ready.cap"]
        }
    })
}

fn highbal_spec() -> Value {
    json!({
        "code": HIGHBAL,
        "name": "P45 High Balance",
        "kind": "program",
        "appliesTo": {"loanTypes": ["conventional"]},
        "attachment": {
            "mode": "auto",
            "autoWhen": "loan.amount > limits.conforming"
        },
        "pricing": {
            "matrices": ["llpa.p45highbal.adder"]
        }
    })
}

fn investor_core_spec() -> Value {
    json!({
        "code": INVESTOR_CORE,
        "name": "P45 Test Investor Core",
        "kind": "investor",
        "appliesTo": {
            "loanTypes": ["conventional"],
            "amortization": ["fixed"],
            "investors": [INVESTOR]
        },
        "attachment": {"mode": "auto", "autoWhen": "true"},
        "variant": {"attachment": "mandatory", "behavior": "alwaysApplied"},
        "eligibility": {
            "suppressReasons": ["ltv.max"],
            "relax": [
                {"reasonId": "ltv.max", "when": "loan.ltv > 98",
                 "message": "ltv exceeds 98% (investor variance cap)"}
            ]
        }
    })
}

fn matrix_spec(rows: Value, cols: Value, cells: Value, op: &str, extra: Value) -> Value {
    let mut spec = json!({
        "rows": rows,
        "cols": cols,
        "cells": cells,
        "op": op
    });
    if let Some(obj) = extra.as_object() {
        for (k, v) in obj {
            spec[k] = v.clone();
        }
    }
    spec
}

fn sheet_spec() -> Value {
    json!({
        "rates": [6.5],
        "lockTerms": [30],
        "prices": { "6.5:30": 100.0 }
    })
}

fn loan96() -> Value {
    json!({
        "loan": {"type": "conventional", "purpose": "rateTermRefi", "ltv": 96.0,
                 "amount": 300000, "termMonths": 360, "amortization": "fixed"},
        "borrower": {"creditScore": 720, "amiRatio": 75},
        "property": {"state": "TX"},
        "scenario": {"lockTermDays": 30, "programs": [READY]}
    })
}

async fn setup_app(pool: &PgPool) -> Router {
    api::router(AppState {
        pool: pool.clone(),
        snapshots: Arc::new(SnapshotStore::new(pool.clone())),
        auth: Some(testkit::test_context(pool.clone())),
        rate_limits: None,
        rate_index: None,
    })
}

async fn clean(pool: &PgPool) {
    for (table, key) in [
        ("decisions", BASE_KEY),
        ("decisions", &format!("eligibility.{PRODUCT}")),
        ("matrices", "llpa.p45.fico"),
        ("matrices", "llpa.p45ready.cap"),
        ("matrices", "llpa.p45highbal.adder"),
        ("matrices", "limits.conforming"),
        ("rate_sheets", PRODUCT),
        ("programs", READY),
        ("programs", HIGHBAL),
        ("programs", INVESTOR_CORE),
    ] {
        sqlx::query(&format!("DELETE FROM {table} WHERE key = $1"))
            .bind(key)
            .execute(pool)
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
             (SELECT id FROM publications WHERE label LIKE 'p45-test-%')"
        ))
        .execute(pool)
        .await
        .unwrap();
    }
    sqlx::query("DELETE FROM publications WHERE label LIKE 'p45-test-%'")
        .execute(pool)
        .await
        .unwrap();
    sqlx::query(
        "DELETE FROM product_versions WHERE key IN (SELECT code FROM products WHERE code = $1)",
    )
    .bind(PRODUCT)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("DELETE FROM products WHERE code = $1")
        .bind(PRODUCT)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("DELETE FROM investors WHERE code = $1")
        .bind(INVESTOR)
        .execute(pool)
        .await
        .unwrap();
}

/// Full artifact setup: product + base/thin decisions + programs + matrices
/// + rate sheet, published so published-resolution paths exercise too.
async fn seed_artifacts(app: &Router, pool: &PgPool) {
    sqlx::query(
        "INSERT INTO investors (code,name,kind,owner,content_class,active,notes,metadata)
         VALUES ($1, 'P45 Test Investor', 'investor', 'platform', 'synthetic', true, 'program composition fixture', '{}'::jsonb)
         ON CONFLICT (code) DO UPDATE SET active = true",
    )
    .bind(INVESTOR)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ($1) ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ($1, 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'P45 Test',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'eligibilityBase', $2,
             'investor', $3,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .bind(PRODUCT)
    .bind(BASE_KEY)
    .bind(INVESTOR)
    .execute(pool)
    .await
    .unwrap();

    for (key, jdm) in [
        (BASE_KEY, base_decision_jdm()),
        (&format!("eligibility.{PRODUCT}"), product_decision_jdm()),
    ] {
        sqlx::query(
            "INSERT INTO decisions (key, kind, product_code, status, jdm)
             VALUES ($1, 'eligibility', NULL, 'draft', $2)",
        )
        .bind(key)
        .bind(&jdm)
        .execute(pool)
        .await
        .unwrap();
    }

    // Programs via the API — write-time validation is part of the surface.
    for (key, spec) in [(READY, ready_spec()), (HIGHBAL, highbal_spec())] {
        let (status, body) = call(
            app,
            "PUT",
            &format!("/api/programs/{key}"),
            Some(json!({"spec": spec})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "PUT program {key} failed: {body}");
    }

    // Matrices: always-on ficoLtv grid (exclusion group), overlay cap matrix,
    // high-balance adder, and the conforming-limit lookup.
    let fico = matrix_spec(
        json!([{"id": "any", "expr": "borrower.creditScore >= 620"}]),
        json!([{"id": "hi", "expr": "loan.ltv > 90"}]),
        json!({"any:hi": 0.5}),
        "sum",
        json!({"exclusionGroup": "ficoLtv"}),
    );
    let cap = matrix_spec(
        json!([{"id": "any", "expr": "loan.ltv > 90"}]),
        json!([{"id": "all", "expr": "true"}]),
        json!({"any:all": -0.5}),
        "sum",
        json!({}),
    );
    let adder = matrix_spec(
        json!([{"id": "any", "expr": "loan.amount > 0"}]),
        json!([{"id": "all", "expr": "true"}]),
        json!({"any:all": 0.375}),
        "sum",
        json!({}),
    );
    let limits = matrix_spec(
        json!([
            {"id": "base", "expr": "true"},
            {"id": "ca", "expr": "property.state == 'CA'"}
        ]),
        json!([{"id": "all", "expr": "true"}]),
        json!({"base:all": 766550, "ca:all": 1149825}),
        "max",
        json!({}),
    );
    for (key, spec) in [
        ("llpa.p45.fico", fico),
        ("llpa.p45ready.cap", cap),
        ("llpa.p45highbal.adder", adder),
        ("limits.conforming", limits),
    ] {
        let kind = if key == "limits.conforming" {
            "shared"
        } else {
            "llpa"
        };
        let (status, body) = call(
            app,
            "PUT",
            &format!("/api/matrices/{key}"),
            Some(json!({"spec": spec, "kind": kind})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "PUT matrix {key} failed: {body}");
    }

    let (status, body) = call(
        app,
        "PUT",
        &format!("/api/rate-sheets/{PRODUCT}"),
        Some(json!({"spec": sheet_spec()})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "PUT rate sheet failed: {body}");

    static LABEL: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = LABEL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let (status, body) = call(
        app,
        "POST",
        "/api/publications",
        Some(json!({"label": format!("p45-test-{n}")})),
    )
    .await;
    assert!(
        status == StatusCode::OK || status == StatusCode::CREATED,
        "publish failed: {body}"
    );
}

async fn eligibility(app: &Router, loan: &Value) -> Value {
    let (status, body) = call(
        app,
        "POST",
        "/api/evaluate/eligibility",
        Some(json!({"loan": loan, "asOf": "draft"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "eligibility failed: {body}");
    body
}

async fn pricing(app: &Router, loan: &Value) -> Value {
    let (status, body) = call(
        app,
        "POST",
        "/api/evaluate/pricing",
        Some(json!({"loan": loan, "products": [PRODUCT], "asOf": "draft"})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "pricing failed: {body}");
    body
}

fn outcome_for(report: &Value) -> &Value {
    report["eligible"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(report["ineligible"].as_array().into_iter().flatten())
        .find(|o| o["product"]["code"] == PRODUCT)
        .expect("product outcome present")
}

#[tokio::test]
async fn scenario_a_homeready_eligible_where_base_fails() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping programs acceptance test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    clean(&pool).await;
    let app = setup_app(&pool).await;
    seed_artifacts(&app, &pool).await;

    // (a) 96% LTV purchase, AMI 75%, program requested: base fails ltv.max
    // (96 > 95), the program waives it and the relaxed 97% cap passes.
    let report = eligibility(&app, &loan96()).await;
    let outcome = outcome_for(&report);
    assert_eq!(
        outcome["eligible"], true,
        "attached program should render the loan eligible: {outcome}"
    );
    let reasons = outcome["reasons"].as_array().unwrap();
    assert!(
        reasons.is_empty(),
        "no fail reasons survive suppression+relax: {reasons:?}"
    );
    let programs = outcome["programs"].as_array().unwrap();
    assert!(
        programs
            .iter()
            .any(|p| p["code"] == READY && p["source"] == "manual"),
        "manual attachment provenance: {programs:?}"
    );
    let preview = report["programAttachments"].as_array().unwrap();
    assert!(
        preview.iter().any(|p| {
            p["code"] == READY
                && p["source"] == "manual"
                && p["reason"] == "requested in scenario.programs"
        }),
        "loan-level attachment preview explains the manual request: {preview:?}"
    );

    // Control 1: no attachment (AMI 85 defeats autoWhen, nothing requested)
    // — the base verdict stands: ineligible on ltv.max with base provenance.
    let mut control = loan96();
    control["borrower"]["amiRatio"] = json!(85);
    control["scenario"]["programs"] = json!([]);
    let report = eligibility(&app, &control).await;
    let outcome = outcome_for(&report);
    assert_eq!(
        outcome["eligible"], false,
        "unattached base fails: {outcome}"
    );
    let ids: Vec<&str> = outcome["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r["id"].as_str())
        .collect();
    assert_eq!(ids, vec!["ltv.max"], "base reason only: {ids:?}");

    // Control 2: AMI 85 with the program manually requested — attaches but
    // the income rule fires with program provenance.
    let mut control = loan96();
    control["borrower"]["amiRatio"] = json!(85);
    let report = eligibility(&app, &control).await;
    let outcome = outcome_for(&report);
    assert_eq!(outcome["eligible"], false);
    let reasons = outcome["reasons"].as_array().unwrap();
    assert!(
        reasons
            .iter()
            .any(|r| r["id"] == "ami.max" && r["source"] == format!("program:{READY}")),
        "ami.max fires with program provenance: {reasons:?}"
    );
    assert!(
        !reasons.iter().any(|r| r["id"] == "ltv.max"),
        "ltv.max stays suppressed: {reasons:?}"
    );

    // Relaxation re-fire: 98% LTV exceeds even the relaxed cap — the reason
    // returns with program provenance rather than base.
    let mut over = loan96();
    over["loan"]["ltv"] = json!(98.0);
    let report = eligibility(&app, &over).await;
    let outcome = outcome_for(&report);
    assert_eq!(outcome["eligible"], false);
    let reasons = outcome["reasons"].as_array().unwrap();
    assert!(
        reasons
            .iter()
            .any(|r| r["id"] == "ltv.max" && r["source"] == format!("program:{READY}")),
        "relaxed rule re-fires with program provenance: {reasons:?}"
    );
    clean(&pool).await;
}

#[tokio::test]
async fn investor_overlay_composes_after_program_relaxation_with_exact_provenance() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping investor overlay composition test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    clean(&pool).await;
    let app = setup_app(&pool).await;
    seed_artifacts(&app, &pool).await;
    let (status, body) = call(
        &app,
        "PUT",
        &format!("/api/programs/{INVESTOR_CORE}"),
        Some(json!({"spec": investor_core_spec()})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "PUT investor overlay failed: {body}"
    );

    // At exactly 98% LTV the shopper program re-fires its relaxed 97% cap.
    // The investor layer runs afterward, waives that program-emitted reason as
    // a governed variance, and does not re-fire because its own cap is >98%.
    let mut at_variance_cap = loan96();
    at_variance_cap["loan"]["ltv"] = json!(98.0);
    let report = eligibility(&app, &at_variance_cap).await;
    let outcome = outcome_for(&report);
    assert_eq!(
        outcome["eligible"], true,
        "investor variance should waive the program relaxation exactly at its cap: {outcome}"
    );
    assert_eq!(outcome["reasons"], json!([]));
    assert!(outcome["programs"]
        .as_array()
        .unwrap()
        .iter()
        .any(|program| { program["code"] == READY && program["layer"] == "program" }));
    assert!(outcome["investorOverlays"]
        .as_array()
        .unwrap()
        .iter()
        .any(|overlay| overlay["code"] == INVESTOR_CORE && overlay["layer"] == "investor"));

    // Above the investor cap the same deterministic layering is visible in the
    // final evidence: the surviving relaxation reason belongs to the investor,
    // not to the base decision or shopper program.
    let mut above_variance_cap = loan96();
    above_variance_cap["loan"]["ltv"] = json!(98.5);
    let report = eligibility(&app, &above_variance_cap).await;
    let outcome = outcome_for(&report);
    assert_eq!(outcome["eligible"], false, "investor cap row: {outcome}");
    let reasons = outcome["reasons"].as_array().unwrap();
    assert_eq!(
        reasons.len(),
        1,
        "one surviving layered reason: {reasons:?}"
    );
    assert_eq!(reasons[0]["id"], "ltv.max");
    assert_eq!(
        reasons[0]["source"],
        format!("investor:{INVESTOR_CORE}"),
        "investor-layer relaxation provenance: {reasons:?}"
    );
    assert_eq!(
        reasons[0]["message"], "ltv exceeds 98% (investor variance cap)",
        "investor-layer relaxation message: {reasons:?}"
    );
    clean(&pool).await;
}

#[tokio::test]
async fn scenario_a_pricing_suppression_and_cap() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping programs acceptance test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    clean(&pool).await;
    let app = setup_app(&pool).await;
    seed_artifacts(&app, &pool).await;

    // Attached: ficoLtv matrix suppressed with provenance, cap matrix applied.
    let report = pricing(&app, &loan96()).await;
    let priced = &report["priced"][0];
    let programs = priced["programs"].as_array().unwrap();
    assert!(
        programs.iter().any(|p| p["code"] == READY),
        "pricing provenance lists the program: {programs:?}"
    );
    let lines = priced["lines"].as_array().unwrap();
    let adjustments = lines[0]["adjustments"].as_array().unwrap();
    let fico = adjustments
        .iter()
        .find(|a| a["matrix"] == "llpa.p45.fico")
        .expect("fico matrix row present");
    assert_eq!(fico["status"], "suppressed", "ficoLtv suppressed: {fico}");
    assert_eq!(
        fico["suppressedBy"],
        format!("program:{READY}"),
        "suppressedBy provenance: {fico}"
    );
    let cap = adjustments
        .iter()
        .find(|a| a["matrix"] == "llpa.p45ready.cap")
        .expect("cap matrix row present when attached");
    assert_eq!(cap["status"], "applied", "cap matrix applied: {cap}");
    assert_eq!(cap["value"], json!(-0.5));

    // Control: no attachment — fico applies normally, cap matrix absent.
    let mut control = loan96();
    control["borrower"]["amiRatio"] = json!(85);
    control["scenario"]["programs"] = json!([]);
    let report = pricing(&app, &control).await;
    let priced = &report["priced"][0];
    let lines = priced["lines"].as_array().unwrap();
    let adjustments = lines[0]["adjustments"].as_array().unwrap();
    let fico = adjustments
        .iter()
        .find(|a| a["matrix"] == "llpa.p45.fico")
        .expect("fico matrix row present");
    assert_eq!(fico["status"], "applied", "unattached fico applies: {fico}");
    assert!(
        !adjustments
            .iter()
            .any(|a| a["matrix"] == "llpa.p45ready.cap"),
        "overlay matrix never applies unattached: {adjustments:?}"
    );
    clean(&pool).await;
}

#[tokio::test]
async fn scenario_b_highbalance_auto_attach() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping programs acceptance test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    clean(&pool).await;
    let app = setup_app(&pool).await;
    seed_artifacts(&app, &pool).await;

    // (b) amount 800k exceeds the TX baseline limit (766550): auto-attach.
    let mut loan = loan96();
    loan["loan"]["amount"] = json!(800000);
    loan["loan"]["ltv"] = json!(80.0);
    loan["scenario"]["programs"] = json!([]);
    let report = pricing(&app, &loan).await;
    let priced = &report["priced"][0];
    let programs = priced["programs"].as_array().unwrap();
    assert!(
        programs
            .iter()
            .any(|p| p["code"] == HIGHBAL && p["source"] == "auto"),
        "auto attachment provenance: {programs:?}"
    );
    let lines = priced["lines"].as_array().unwrap();
    let adjustments = lines[0]["adjustments"].as_array().unwrap();
    let adder = adjustments
        .iter()
        .find(|a| a["matrix"] == "llpa.p45highbal.adder")
        .expect("high-balance adder applied when auto-attached");
    assert_eq!(adder["status"], "applied");
    assert_eq!(adder["value"], json!(0.375));

    // Control: amount under the limit — no attachment, no adder.
    let mut loan = loan96();
    loan["loan"]["amount"] = json!(700000);
    loan["loan"]["ltv"] = json!(80.0);
    loan["scenario"]["programs"] = json!([]);
    let report = pricing(&app, &loan).await;
    let priced = &report["priced"][0];
    assert!(
        !priced["programs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| p["code"] == HIGHBAL),
        "highBalance does not attach under the limit: {priced}"
    );
    let lines = priced["lines"].as_array().unwrap();
    let adjustments = lines[0]["adjustments"].as_array().unwrap();
    assert!(
        !adjustments
            .iter()
            .any(|a| a["matrix"] == "llpa.p45highbal.adder"),
        "adder absent under the limit: {adjustments:?}"
    );

    // CA high-cost limit: 800k is UNDER the CA limit (1149825) — no attach.
    let mut loan = loan96();
    loan["loan"]["amount"] = json!(800000);
    loan["loan"]["ltv"] = json!(80.0);
    loan["property"]["state"] = json!("CA");
    loan["scenario"]["programs"] = json!([]);
    let report = pricing(&app, &loan).await;
    let priced = &report["priced"][0];
    assert!(
        !priced["programs"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|p| p["code"] == HIGHBAL),
        "CA high-cost limit means 800k is conforming: {priced}"
    );
    clean(&pool).await;
}

#[tokio::test]
async fn programs_ride_the_artifact_pipeline() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        eprintln!("DATABASE_URL unset — skipping programs acceptance test");
        return;
    };
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    testkit::ensure_grants(&pool).await;
    let _guard = WRITE_LOCK.lock().await;
    clean(&pool).await;
    let app = setup_app(&pool).await;
    seed_artifacts(&app, &pool).await;

    // Publish stamped the programs — the response lists them, and publication
    // list/detail expose the program count and stamped keys for the admin UI.
    let (status, body) = call(&app, "GET", "/api/programs", None).await;
    assert_eq!(status, StatusCode::OK);
    let keys: Vec<&str> = body["programs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["key"].as_str())
        .collect();
    assert!(
        keys.contains(&READY) && keys.contains(&HIGHBAL),
        "drafts listed: {keys:?}"
    );
    let (status, pubs) = call(&app, "GET", "/api/publications", None).await;
    assert_eq!(status, StatusCode::OK);
    let publication = pubs["publications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| {
            p["label"]
                .as_str()
                .is_some_and(|label| label.starts_with("p45-test-"))
        })
        .expect("p45 publication listed");
    assert!(
        publication["programCount"].as_i64().unwrap_or(0) >= 2,
        "program count exposed: {publication}"
    );
    let (status, detail) = call(
        &app,
        "GET",
        &format!("/api/publications/{}", publication["id"].as_str().unwrap()),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let stamped: Vec<&str> = detail["programs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        stamped.contains(&READY) && stamped.contains(&HIGHBAL),
        "publication detail lists stamped programs: {stamped:?}"
    );

    // Detail resolution matches the other artifact types: draft + published
    // rows plus lane history for the admin editor.
    let (status, body) = call(&app, "GET", &format!("/api/programs/{READY}"), None).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["draft"]["spec"]["code"], READY);
    assert_eq!(body["published"]["spec"]["code"], READY);
    assert!(
        body["history"].as_array().is_some_and(|h| !h.is_empty()),
        "published history present: {body}"
    );

    // Validation: bad specs 400.
    let (status, _) = call(
        &app,
        "PUT",
        "/api/programs/badprog",
        Some(json!({"spec": {"code": "different", "name": "x", "attachment": {"mode": "manual"}}})),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "code mismatch rejected");

    // Investor-overlay validation is write-time and layered: an execution
    // overlay without an investor scope is rejected, while a fully scoped
    // automatic mandatory overlay round-trips through the normal artifact API.
    let invalid_investor = json!({
        "code": "writeTestInvestor",
        "name": "Write test investor",
        "kind": "investor",
        "attachment": {"mode": "auto", "autoWhen": "true"},
        "variant": {"attachment": "mandatory", "behavior": "alwaysApplied"}
    });
    let (status, _) = call(
        &app,
        "PUT",
        "/api/programs/writeTestInvestor",
        Some(json!({"spec": invalid_investor})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "investor overlay without appliesTo.investors rejected"
    );
    let valid_investor = json!({
        "code": "writeTestInvestor",
        "name": "Write test investor",
        "kind": "investor",
        "appliesTo": {"investors": ["write-test-investor"]},
        "attachment": {"mode": "auto", "autoWhen": "false"},
        "variant": {"attachment": "mandatory", "behavior": "alwaysApplied"}
    });
    let (status, body) = call(
        &app,
        "PUT",
        "/api/programs/writeTestInvestor",
        Some(json!({"spec": valid_investor})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "valid investor overlay writes: {body}"
    );
    assert_eq!(body["spec"]["kind"], "investor");
    let (status, _) = call(&app, "DELETE", "/api/programs/writeTestInvestor", None).await;
    assert_eq!(status, StatusCode::OK, "write-test investor draft cleanup");

    // asOf resolution: before the seed publish the programs vanish.
    let report = eligibility(&app, &loan96()).await;
    let outcome = outcome_for(&report);
    assert_eq!(outcome["eligible"], true, "draft resolution sees programs");

    // Draft delete: removing the draft falls back to published, so the
    // program still evaluates (append-only published history).
    let (status, body) = call(&app, "DELETE", &format!("/api/programs/{READY}"), None).await;
    assert_eq!(status, StatusCode::OK, "delete draft: {body}");
    let report = eligibility(&app, &loan96()).await;
    let outcome = outcome_for(&report);
    // Draft resolution without a draft row: latest-published draft-fill is
    // a dev-lane behavior for LatestPublished; Draft revision strictly means
    // drafts, so the program no longer suppresses — base verdict returns.
    assert_eq!(
        outcome["eligible"], false,
        "draft revision without the draft program falls back to base behavior: {outcome}"
    );
    clean(&pool).await;
}
