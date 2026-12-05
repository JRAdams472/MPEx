//! MPE-415 catalog inventory guards: seeded realistic rows stay in the live
//! lane, legacy/demo rows stay in the test lane, and source-controlled program
//! overlays carry explicit provenance instead of anonymous content.

use sqlx::PgPool;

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
        "SELECT code, catalog_lane FROM products
         WHERE code IN ('CONV30','CONV15','CONV75ARM','JUMBO30','FHA30','VA30','USDA30','FNMA30','FHLMC30')",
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
    for code in ["CONV30", "CONV15", "CONV75ARM"] {
        assert_eq!(
            lane(code),
            "test",
            "{code} must remain a regression fixture"
        );
    }
    for code in ["JUMBO30", "FHA30", "VA30", "USDA30", "FNMA30", "FHLMC30"] {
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
        "fnmaHighBalance",
        "temporaryBuydown",
        "homePossible",
        "homeOne",
        "refiPossible",
        "choiceRenovation",
        "choiceHome",
        "greenChoice",
        "superConforming",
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
