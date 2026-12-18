//! Seed ladder regression guard (MPE-399): the static ladder embedded in
//! `seed/003_agency_catalog.sql` must stay byte-identical to what the
//! curve engine generates at par 6.500, margin 1.000 — regenerate the
//! literal when the default curve or the seed anchor intentionally moves.

use mpex::pricing::curve::{generate_ladder, CurveConfig};

#[test]
fn seed_ladder_matches_rust_generation() {
    let seed = include_str!("../seed/003_agency_catalog.sql");
    let start = seed.find("{\"rates\":[").expect("ladder literal in seed");
    let end = seed[start..]
        .find("}'::jsonb")
        .map(|i| start + i + 1)
        .expect("ladder literal end");
    let embedded: serde_json::Value =
        serde_json::from_str(&seed[start..end]).expect("embedded ladder parses");
    let generated = generate_ladder(6.5, 1.0, &CurveConfig::default()).unwrap();
    assert_eq!(
        embedded, generated,
        "seed ladder drifted from rust curve generation"
    );
}

#[tokio::test]
async fn release_convergence_validation_detects_published_rows_shadowing_seed_drafts() {
    let Ok(url) = std::env::var("DATABASE_URL") else {
        return;
    };
    let pool = sqlx::PgPool::connect(&url).await.unwrap();
    sqlx::migrate!("./migrations").run(&pool).await.unwrap();

    // Harmless fixture key: no pricing test selects it, and the final draft is
    // left byte-identical to the latest published row so the shared database is
    // not left in a drifting state.
    sqlx::query(
        "WITH reg AS (
             INSERT INTO products (code) VALUES ('SEEDDRIFT') ON CONFLICT (code) DO NOTHING RETURNING id
         )
         INSERT INTO product_versions (key, status, env, spec)
         VALUES ('SEEDDRIFT', 'draft', 'dev', jsonb_strip_nulls(jsonb_build_object(
             'name', 'Seed drift validator fixture',
             'loanType', 'conventional',
             'amortization', 'fixed',
             'termMonths', 360,
             'active', false,
             'catalogLane', 'test'
         )))
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec, updated_at = now()",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO rate_sheets (key, status, published_at, spec)
         VALUES ('SEEDDRIFT', 'published', clock_timestamp(), '{\"old\":true}'::jsonb)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO rate_sheets (key, status, spec)
         VALUES ('SEEDDRIFT', 'draft', '{\"old\":false}'::jsonb)
         ON CONFLICT (key) WHERE status = 'draft' DO UPDATE SET spec = EXCLUDED.spec",
    )
    .execute(&pool)
    .await
    .unwrap();

    let drift = mpex::seed::validate_published_convergence(&pool)
        .await
        .unwrap();
    assert!(
        drift.iter().any(|key| key == "rate_sheet:SEEDDRIFT"),
        "validator missed stale published shadow: {drift:?}"
    );

    sqlx::query(
        "UPDATE rate_sheets SET spec = '{\"old\":true}'::jsonb
         WHERE key = 'SEEDDRIFT' AND status = 'draft'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let drift = mpex::seed::validate_published_convergence(&pool)
        .await
        .unwrap();
    assert!(
        !drift.iter().any(|key| key == "rate_sheet:SEEDDRIFT"),
        "validator still reports converged fixture: {drift:?}"
    );
}

#[test]
fn seed_artifact_content_uses_upserts_not_first_write_wins_guards() {
    for entry in std::fs::read_dir("seed").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("sql") {
            continue;
        }
        let sql = std::fs::read_to_string(&path).unwrap();
        let has_artifact_insert = [
            "INSERT INTO decisions",
            "INSERT INTO programs",
            "INSERT INTO matrices",
            "INSERT INTO rate_sheets",
        ]
        .iter()
        .any(|needle| sql.contains(needle));
        if !has_artifact_insert {
            continue;
        }
        assert!(
            !sql.contains("WHERE NOT EXISTS"),
            "{} uses a first-write-wins artifact guard",
            path.display()
        );
        assert!(
            sql.contains("ON CONFLICT (key) WHERE status = 'draft'")
                || sql.contains("ON CONFLICT (key) WHERE status='draft'"),
            "{} artifact content must use draft upserts",
            path.display()
        );
    }
}
