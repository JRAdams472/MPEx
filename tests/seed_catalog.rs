//! MPE-415 catalog inventory guards: seeded realistic rows stay in the live
//! lane, legacy/demo rows stay in the test lane, and source-controlled program
//! overlays carry explicit provenance instead of anonymous content.

use sqlx::PgPool;

type InvestorProductRow = (
    String,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
);

async fn pool() -> Option<PgPool> {
    let url = std::env::var("DATABASE_URL").ok()?;
    let pool = PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();
    mpex::seed::run(&pool, "seed").await.unwrap();
    Some(pool)
}

#[tokio::test]
async fn seeded_catalog_lane_inventory_matches_release_dispositions() {
    let Some(pool) = pool().await else {
        return;
    };

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, COALESCE(spec->>'catalogLane', 'live') FROM product_versions
         WHERE status = 'draft' AND key IN ('CONV30','CONV15','CONV75ARM','JUMBO30','FHA30','VA30','USDA30','FNMA30','FHLMC30')",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let lane = |code: &str| {
        rows.iter()
            .find(|(c, _)| c == code)
            .map(|(_, lane)| lane.as_str())
            .unwrap_or("<missing>")
    };
    for code in ["CONV30", "CONV15", "CONV75ARM", "JUMBO30"] {
        assert_eq!(
            lane(code),
            "test",
            "{code} must remain a regression fixture"
        );
    }
    for code in ["FHA30", "VA30", "USDA30", "FNMA30", "FHLMC30"] {
        assert_eq!(
            lane(code),
            "live",
            "{code} must remain searchable live catalog"
        );
    }
}

#[tokio::test]
async fn seeded_program_inventory_has_explicit_source_provenance() {
    let Some(pool) = pool().await else {
        return;
    };

    let agency_programs = [
        "homeReady",
        "refiNow",
        "homeStyleRenovation",
        "homeStyleEnergy",
        "mhAdvantage",
        "fnmaFirstTimeHomebuyerLlpaWaiver",
        "fnmaHighBalance",
        "temporaryBuydown",
        "homePossible",
        "homeOne",
        "refiPossible",
        "choiceRenovation",
        "choiceHome",
        "greenChoice",
        "superConforming",
        "fhlmcTemporaryBuydown",
        "fhlmcFirstTimeHomebuyerCreditFeeCap",
        "fhlmcDutyToServeCreditFeeCap",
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
        "usdaNonStreamlinedRefi",
        "usdaStreamlinedRefi",
    ];
    for key in agency_programs {
        let (agency, document): (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT spec->'metadata'->'source'->>'agency', spec->'metadata'->'source'->>'document'
             FROM programs WHERE key = $1 AND status = 'draft'",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(
            agency.as_deref().is_some_and(|v| !v.is_empty()),
            "{key} missing metadata.source.agency"
        );
        assert!(
            document.as_deref().is_some_and(|v| !v.is_empty()),
            "{key} missing metadata.source.document"
        );
        let (spec,): (serde_json::Value,) =
            sqlx::query_as("SELECT spec FROM programs WHERE key = $1 AND status = 'draft'")
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap();
        mpex::rules::program::ProgramSpec::parse(&spec, key)
            .unwrap_or_else(|err| panic!("seeded program {key} does not validate: {err}"));
    }

    for key in [
        "homePossible",
        "homeOne",
        "refiPossible",
        "choiceRenovation",
        "choiceHome",
        "greenChoice",
        "superConforming",
        "fhlmcTemporaryBuydown",
        "fhlmcFirstTimeHomebuyerCreditFeeCap",
        "fhlmcDutyToServeCreditFeeCap",
    ] {
        let gap_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM programs p, jsonb_array_elements_text(p.spec->'metadata'->'inputGaps') gap
             WHERE p.key = $1 AND p.status = 'draft'",
        )
        .bind(key)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(
            gap_count > 0,
            "{key} must explicitly classify residual input gaps"
        );
    }

    let high_balance_type: Option<String> = sqlx::query_scalar(
        "SELECT spec->'metadata'->'source'->>'type'
         FROM programs WHERE key = 'highBalance' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(high_balance_type.as_deref(), Some("regression-fixture"));

    let tenant_synthetic: bool = sqlx::query_scalar(
        "SELECT COALESCE(bool_and((spec->'metadata'->>'synthetic')::boolean), false)
         FROM programs WHERE key LIKE 'tenantAlpha%' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(
        tenant_synthetic,
        "tenant demonstration overlays must stay marked synthetic"
    );
}

#[tokio::test]
async fn seeded_matrix_specs_validate_and_fee_artifacts_use_cost_components() {
    let Some(pool) = pool().await else {
        return;
    };

    let rows: Vec<(String, serde_json::Value)> =
        sqlx::query_as("SELECT key, spec FROM matrices WHERE status = 'draft' ORDER BY key")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(!rows.is_empty());
    for (key, spec) in &rows {
        mpex::rules::matrix::MatrixSpec::parse(spec)
            .unwrap_or_else(|err| panic!("seeded matrix {key} does not validate: {err}"));
    }
    let by_key = |key: &str| rows.iter().find(|(k, _)| k == key).map(|(_, spec)| spec);
    for (key, component_type) in [
        ("llpa.fha.ufmip", "mortgageInsurance"),
        ("llpa.va.fundingFee", "fundingFee"),
        ("llpa.vaIrrrl.fundingFee", "fundingFee"),
        ("llpa.usda.guaranteeFee", "guaranteeFee"),
    ] {
        let spec = by_key(key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(
            spec["component"]["type"],
            serde_json::json!(component_type),
            "{key} must be a structured cost component"
        );
        assert_eq!(spec["component"]["timing"], serde_json::json!("financed"));
    }
    let usda_upfront = by_key("llpa.usda.guaranteeFee.upfront")
        .unwrap_or_else(|| panic!("missing USDA upfront-fee matrix"));
    assert_eq!(
        usda_upfront["component"]["timing"],
        serde_json::json!("upfront")
    );
    assert_eq!(
        usda_upfront["component"]["basis"],
        serde_json::json!("baseLoanAmount")
    );
    let usda_annual =
        by_key("llpa.usda.annualFee").unwrap_or_else(|| panic!("missing USDA annual-fee matrix"));
    assert_eq!(
        usda_annual["component"]["timing"],
        serde_json::json!("recurring")
    );
    assert_eq!(
        usda_annual["component"]["recurrence"],
        serde_json::json!("monthly")
    );
    assert_eq!(
        usda_annual["component"]["unit"],
        serde_json::json!("annualPercentOfLoanAmount")
    );
    assert_eq!(
        usda_annual["metadata"]["source"]["published"],
        serde_json::json!("2026-09-16")
    );

    for key in [
        "llpa.fnma.creditLtv.purchase",
        "llpa.fnma.creditLtv.rateTerm",
        "llpa.fnma.creditLtv.cashOut",
        "llpa.fnma.features.standard",
        "llpa.fnma.features.cashOut",
        "llpa.fnma.feature.manufacturedHome",
        "llpa.fnma.highBalance.adder",
    ] {
        let spec = by_key(key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(
            spec["metadata"]["source"]["document"],
            serde_json::json!("Loan-Level Price Adjustment Matrix"),
            "{key} must carry LLPA matrix provenance"
        );
        assert_eq!(
            spec["metadata"]["source"]["published"],
            serde_json::json!("2026-09-30")
        );
        assert_eq!(
            spec["component"]["type"],
            serde_json::json!("priceAdjustment")
        );
    }
    for key in [
        "llpa.fnma.credit.homeReadyHousingCounseling",
        "llpa.fnma.credit.homeReadyVeryLowIncome",
        "llpa.fnma.credit.homeStyleEnergy",
    ] {
        let spec = by_key(key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(spec["component"]["type"], serde_json::json!("credit"));
        assert_eq!(spec["component"]["unit"], serde_json::json!("fixedDollar"));
        assert_eq!(spec["component"]["payer"], serde_json::json!("investor"));
    }

    for (key, purposes) in [
        (
            "llpa.fnma.creditLtv.purchase",
            serde_json::json!(["purchase"]),
        ),
        (
            "llpa.fnma.creditLtv.rateTerm",
            serde_json::json!(["rateTermRefi"]),
        ),
        (
            "llpa.fnma.creditLtv.cashOut",
            serde_json::json!(["cashOutRefi"]),
        ),
        (
            "llpa.fnma.features.standard",
            serde_json::json!(["purchase", "rateTermRefi"]),
        ),
        (
            "llpa.fnma.features.cashOut",
            serde_json::json!(["cashOutRefi"]),
        ),
        (
            "llpa.fhlmc.creditLtv.purchase",
            serde_json::json!(["purchase"]),
        ),
        (
            "llpa.fhlmc.creditLtv.noCashOut",
            serde_json::json!(["rateTermRefi"]),
        ),
        (
            "llpa.fhlmc.creditLtv.cashOut",
            serde_json::json!(["cashOutRefi"]),
        ),
        (
            "llpa.fhlmc.features.standard",
            serde_json::json!(["purchase", "rateTermRefi"]),
        ),
        (
            "llpa.fhlmc.features.cashOut",
            serde_json::json!(["cashOutRefi"]),
        ),
    ] {
        let spec = by_key(key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(
            spec["activation"]["purposes"], purposes,
            "{key} must declare its purpose activation gate"
        );
    }
    for (key, loan_type) in [
        ("llpa.fha.ufmip", "fha"),
        ("llpa.va.fundingFee", "va"),
        ("llpa.usda.guaranteeFee", "usda"),
        ("llpa.usda.guaranteeFee.upfront", "usda"),
        ("llpa.usda.annualFee", "usda"),
    ] {
        let spec = by_key(key).unwrap_or_else(|| panic!("missing {key}"));
        assert_eq!(
            spec["activation"]["loanTypes"],
            serde_json::json!([loan_type]),
            "{key} must declare its loan-type activation gate"
        );
    }

    for key in ["llpa.homeReady.cap", "llpa.homePossible.cap"] {
        let spec = by_key(key).unwrap_or_else(|| panic!("missing compatibility no-op {key}"));
        assert_eq!(
            spec["cells"],
            serde_json::json!({}),
            "{key} must stay neutralized; invented cap/credit economics must not remain active"
        );
    }
}

#[tokio::test]
async fn seeded_representative_investor_catalog_is_explicitly_governed() {
    let Some(pool) = pool().await else {
        return;
    };

    let (kind, owner, content_class): (String, String, String) = sqlx::query_as(
        "SELECT kind, owner, content_class FROM investors WHERE code = 'harborview-financial'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (kind.as_str(), owner.as_str(), content_class.as_str()),
        ("investor", "platform", "representative")
    );

    let rows: Vec<InvestorProductRow> = sqlx::query_as(
        "SELECT key, spec->>'investor', spec->>'rateSheetKey', spec->>'agency', spec->>'eligibilityBase' FROM product_versions
         WHERE status = 'draft' AND key IN ('HVJ30','HVJ15','HVJ7ARM','HVJ30IO') ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(rows.len(), 4);
    let (sheet_display,): (String,) =
        sqlx::query_as("SELECT display_name FROM rate_sheet_keys WHERE key = 'HV-JUMBO-CORE'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(sheet_display, "Harborview representative jumbo core sheet");
    for (code, investor, sheet_key, agency, eligibility_base) in rows {
        assert_eq!(investor.as_deref(), Some("harborview-financial"), "{code}");
        assert_eq!(sheet_key.as_deref(), Some("HV-JUMBO-CORE"), "{code}");
        assert_eq!(agency, "non-agency", "{code}");
        assert_eq!(
            eligibility_base.as_deref(),
            Some("eligibility.base.nonagency.jumbo"),
            "{code} must use the shared non-agency jumbo base; Harborview differences belong in investor overlays"
        );
    }

    let (shared_base,): (serde_json::Value,) = sqlx::query_as(
        "SELECT jdm FROM decisions WHERE key = 'eligibility.base.nonagency.jumbo' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let shared_base_text = shared_base.to_string();
    assert!(
        !shared_base_text.contains("Harborview"),
        "shared base must not embed one investor's identity or variance"
    );
    assert!(
        shared_base_text.contains("nonagency.loantype.mismatch"),
        "shared base owns structural non-agency eligibility"
    );

    for key in [
        "hvCoreAssumptions",
        "hvSecondHome",
        "hvInvestmentProperty",
        "hvInterestOnlyFeature",
    ] {
        let (spec,): (serde_json::Value,) =
            sqlx::query_as("SELECT spec FROM programs WHERE key = $1 AND status = 'draft'")
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap();
        let parsed = mpex::rules::program::ProgramSpec::parse(&spec, key)
            .unwrap_or_else(|err| panic!("{key} does not validate: {err}"));
        assert_eq!(
            parsed.kind, "investor",
            "{key} must be a first-class investor execution overlay"
        );
        assert_eq!(
            parsed
                .applies_to
                .as_ref()
                .and_then(|applies| applies.investors.as_ref())
                .map(|investors| investors
                    .iter()
                    .any(|investor| investor == "harborview-financial")),
            Some(true),
            "{key} must target the Harborview investor explicitly"
        );
        assert_eq!(
            spec["metadata"]["ownership"]["contentClass"],
            serde_json::json!("representative"),
            "{key} must stay labeled representative"
        );
    }
}

#[tokio::test]
async fn seeded_catalog_prevalidation_is_valid_source_traceable_and_mirrored() {
    let Some(pool) = pool().await else {
        return;
    };

    // Exact seed-owned inventory: reseeding must never stamp catalog evidence
    // onto tenant or test products, and adding a government product without its
    // prevalidation evidence must fail here rather than silently gap coverage.
    let products: Vec<(String, String, serde_json::Value)> = sqlx::query_as(
        "SELECT key, spec->>'eligibilityBase', spec->'prevalidation' FROM product_versions
         WHERE status = 'draft' AND spec ? 'prevalidation' AND COALESCE(spec->>'catalogLane', 'live') = 'live' ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let expected = [
        "FHA10ARM", "FHA15", "FHA1ARM", "FHA30", "FHA3ARM", "FHA5ARM", "FHA7ARM", "USDA30",
        "VA10ARM", "VA15", "VA1ARM", "VA30", "VA3ARM", "VA5ARM", "VA7ARM",
    ];
    let actual = products
        .iter()
        .map(|(code, _, _)| code.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        actual, expected,
        "seeded live-lane prevalidation inventory must exactly match the governed government catalog"
    );
    for (code, base_key, raw) in products {
        let owner = format!("product:{code}");
        let spec = mpex::rules::prevalidation::PrevalidationSpec::parse(&raw, &owner)
            .unwrap_or_else(|err| panic!("{owner} prevalidation does not validate: {err}"));
        assert!(
            raw["source"]["document"]
                .as_str()
                .is_some_and(|v| !v.is_empty()),
            "{owner} missing source.document"
        );
        assert!(
            raw["source"]["section"]
                .as_str()
                .is_some_and(|v| !v.is_empty()),
            "{owner} missing source.section"
        );
        let (base_jdm,): (serde_json::Value,) =
            sqlx::query_as("SELECT jdm FROM decisions WHERE key = $1 AND status = 'draft'")
                .bind(&base_key)
                .fetch_one(&pool)
                .await
                .unwrap();
        let base_text = base_jdm.to_string();
        for rule in &spec.rules {
            let mirrored = rule.mirrors_reason_id.as_deref().unwrap_or_else(|| {
                panic!(
                    "{owner} rule {} must declare its mirrored decision reason",
                    rule.id
                )
            });
            assert!(
                base_text.contains(mirrored),
                "{owner} rule {mirrored} has no backing reason in {base_key}; prevalidation must not invent eligibility outcomes"
            );
        }
    }

    let (hv_spec,): (serde_json::Value,) = sqlx::query_as(
        "SELECT spec FROM programs WHERE key = 'hvCoreAssumptions' AND status = 'draft'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    let prevalidation = mpex::rules::prevalidation::PrevalidationSpec::parse(
        &hv_spec["prevalidation"],
        "investor:hvCoreAssumptions",
    )
    .unwrap_or_else(|err| panic!("Harborview prevalidation does not validate: {err}"));
    let normal_reasons = hv_spec["eligibility"]["additionalRules"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|rule| rule["reasonId"].as_str())
        .collect::<std::collections::BTreeSet<_>>();
    for rule in &prevalidation.rules {
        let mirrored = rule.mirrors_reason_id.as_deref().unwrap_or_else(|| {
            panic!(
                "Harborview rule {} must declare its mirrored decision reason",
                rule.id
            )
        });
        assert!(
            normal_reasons.contains(mirrored),
            "Harborview prevalidation rule {mirrored} lacks a normal overlay rule; cheap rejection must not change policy"
        );
    }
}
