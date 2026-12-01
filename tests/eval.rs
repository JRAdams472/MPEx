//! Engine-level tests: the Zen spine end-to-end without Postgres
//! (MemoryLoader), plus a gated integration test against a live DB
//! (runs in CI where DATABASE_URL is set, skips locally otherwise).

use serde_json::json;
use zen_engine::loader::MemoryLoader;
use zen_engine::model::DecisionContent;
use zen_engine::{DecisionEngine, EvaluationSerializedOptions, EvaluationTraceKind, Variable};

fn eligibility_jdm(fail_expr: &str, reason: &str) -> serde_json::Value {
    json!({
        "nodes": [
            {"id": "in", "type": "inputNode", "name": "Request"},
            {"id": "tbl", "type": "decisionTableNode", "name": "Rules",
             "content": {
                "hitPolicy": "first",
                "inputs": [{"id": "i1", "name": "LTV", "field": "loan.ltv"}],
                "outputs": [{"id": "o1", "name": "reason", "field": "reasons[]"}],
                "rules": [{"_id": "r1", "i1": fail_expr, "o1": reason}]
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

#[tokio::test]
async fn eligibility_collects_fail_reasons() {
    let loader = MemoryLoader::default();
    // Structured reason contract (MPE-341): output cells emit object literals
    // `{id, message, source}` — this also proves ZEN cells support objects.
    let jdm = eligibility_jdm(
        "> 80",
        "{id: 'ltv.max', message: 'ltv exceeds 80%', source: 'product'}",
    );
    loader.add(
        "eligibility.TEST",
        DecisionContent::from(
            serde_json::from_value::<zen_engine::model::GraphContent>(jdm).unwrap(),
        ),
    );
    let engine = DecisionEngine::default().with_loader(std::sync::Arc::new(loader));

    let ok: Variable = json!({ "loan": { "ltv": 75 } }).into();
    let res = engine
        .evaluate_serialized("eligibility.TEST", ok, Default::default())
        .await
        .unwrap();
    assert_eq!(res["result"]["eligible"], json!(true));
    assert_eq!(res["result"]["reasons"], json!([]));

    let bad: Variable = json!({ "loan": { "ltv": 90 } }).into();
    let res = engine
        .evaluate_serialized("eligibility.TEST", bad, Default::default())
        .await
        .unwrap();
    assert_eq!(res["result"]["eligible"], json!(false));
    assert_eq!(
        res["result"]["reasons"],
        json!([{"id": "ltv.max", "message": "ltv exceeds 80%", "source": "product"}])
    );
}

#[tokio::test]
async fn first_hit_collect_outputs_gather_all_matching_fail_rows() {
    let loader = MemoryLoader::default();
    let mut jdm = eligibility_jdm(
        "> 80",
        "{id: 'ltv.max', message: 'ltv exceeds 80%', source: 'product'}",
    );
    jdm.pointer_mut("/nodes/1/content/rules")
        .and_then(|rules| rules.as_array_mut())
        .unwrap()
        .push(json!({
            "_id": "r2",
            "i1": "< 95",
            "o1": "{id: 'ltv.highbalance', message: 'ltv requires high-balance review', source: 'product'}"
        }));
    loader.add(
        "eligibility.TEST",
        DecisionContent::from(
            serde_json::from_value::<zen_engine::model::GraphContent>(jdm).unwrap(),
        ),
    );
    let engine = DecisionEngine::default().with_loader(std::sync::Arc::new(loader));

    let res = engine
        .evaluate_serialized(
            "eligibility.TEST",
            json!({ "loan": { "ltv": 90 } }).into(),
            Default::default(),
        )
        .await
        .unwrap();
    assert_eq!(res["result"]["eligible"], json!(false));
    assert_eq!(
        res["result"]["reasons"],
        json!([
            {"id": "ltv.max", "message": "ltv exceeds 80%", "source": "product"},
            {"id": "ltv.highbalance", "message": "ltv requires high-balance review", "source": "product"}
        ])
    );
}

#[tokio::test]
async fn canonical_agency_inputs_are_visible_to_rules() {
    let loader = MemoryLoader::default();
    let jdm = json!({
        "nodes": [
            {"id": "in", "type": "inputNode", "name": "Request"},
            {"id": "fin", "type": "expressionNode", "name": "Echo",
             "content": {"expressions": [
                {"id": "e1", "key": "eligible", "value": "true"},
                {"id": "e2", "key": "reasons", "value": "[]"},
                {"id": "e3", "key": "minimumDecisionCreditScore", "value": "borrower.minimumDecisionCreditScore"},
                {"id": "e4", "key": "residualIncome", "value": "loan.residualIncome"},
                {"id": "e5", "key": "underwritingPath", "value": "underwriting.path"},
                {"id": "e6", "key": "monthsSeasoned", "value": "existingLoan.monthsSeasoned"},
                {"id": "e7", "key": "ruralEligible", "value": "property.ruralEligible"},
                {"id": "e8", "key": "vaCoeStatus", "value": "borrower.va.coeStatus"}
             ]}},
            {"id": "out", "type": "outputNode", "name": "Response"}
        ],
        "edges": [
            {"id": "e1", "sourceId": "in", "targetId": "fin"},
            {"id": "e2", "sourceId": "fin", "targetId": "out"}
        ]
    });
    loader.add(
        "eligibility.AGENCY_INPUTS",
        DecisionContent::from(
            serde_json::from_value::<zen_engine::model::GraphContent>(jdm).unwrap(),
        ),
    );
    let engine = DecisionEngine::default().with_loader(std::sync::Arc::new(loader));
    let loan: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/canonical_agency_loan.json")).unwrap();
    let res = engine
        .evaluate_serialized("eligibility.AGENCY_INPUTS", loan.into(), Default::default())
        .await
        .unwrap();
    assert_eq!(res["result"]["minimumDecisionCreditScore"], json!(720));
    assert_eq!(res["result"]["residualIncome"], json!(2450));
    assert_eq!(res["result"]["underwritingPath"], json!("du"));
    assert_eq!(res["result"]["monthsSeasoned"], json!(18));
    assert_eq!(res["result"]["ruralEligible"], json!(true));
    assert_eq!(res["result"]["vaCoeStatus"], json!("confirmed"));
}

#[tokio::test]
async fn trace_is_returned_when_requested() {
    let loader = MemoryLoader::default();
    let jdm = eligibility_jdm("> 80", "'ltv exceeds 80%'");
    loader.add(
        "eligibility.TEST",
        DecisionContent::from(
            serde_json::from_value::<zen_engine::model::GraphContent>(jdm).unwrap(),
        ),
    );
    let engine = DecisionEngine::default().with_loader(std::sync::Arc::new(loader));
    let ctx: Variable = json!({ "loan": { "ltv": 90 } }).into();
    let res = engine
        .evaluate_serialized(
            "eligibility.TEST",
            ctx,
            EvaluationSerializedOptions {
                trace: EvaluationTraceKind::Default,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert!(res.get("trace").is_some(), "trace should be present");
}

#[tokio::test]
async fn live_api_smoke() {
    let Ok(base) = std::env::var("MPEX_API_URL") else {
        eprintln!("MPEX_API_URL unset — skipping live smoke test");
        return;
    };
    let client = reqwest::Client::new();
    // Eval routes require auth: mint a service token via client-credentials
    // (dev defaults for URL/client-id match the compose dex).
    let token_url = std::env::var("MPEX_TOKEN_URL")
        .unwrap_or_else(|_| "http://localhost:5556/dex/token".into());
    let client_id = std::env::var("MPEX_CLIENT_ID").unwrap_or_else(|_| "mpex-svc".into());
    // No dev-secret default — secrets never live in tracked files. The live
    // smoke test is opt-in, so requiring the env is the right failure mode.
    let client_secret =
        std::env::var("MPEX_CLIENT_SECRET").expect("MPEX_CLIENT_SECRET is required for live smoke");
    let token: String = client
        .post(&token_url)
        .basic_auth(client_id, Some(client_secret))
        .form(&[("grant_type", "client_credentials"), ("scope", "openid")])
        .send()
        .await
        .unwrap()
        .json::<serde_json::Value>()
        .await
        .unwrap()["access_token"]
        .as_str()
        .unwrap()
        .to_string();
    let loan = json!({
        "loan": {"purpose": "purchase", "type": "conventional", "amount": 450000,
                 "termMonths": 360, "amortization": "fixed", "ltv": 80.0, "dti": 36, "units": 1},
        "property": {"type": "sfr", "occupancy": "primary", "state": "TX"},
        "borrower": {"creditScore": 740},
        "scenario": {"lockTermDays": 30}
    });
    let res: serde_json::Value = client
        .post(format!("{base}/api/evaluate/eligibility"))
        .bearer_auth(token)
        .json(&json!({ "loan": loan }))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let codes: Vec<_> = res["eligible"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["product"]["code"].as_str())
        .collect();
    assert!(
        codes.contains(&"CONV30"),
        "CONV30 should be eligible: {res}"
    );
}
