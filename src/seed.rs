use std::path::Path;

use anyhow::Context;
use sqlx::PgPool;

/// Executes every `*.sql` in `dir` in filename order after migrations.
/// Seed scripts must be idempotent upserts so a repeated boot converges the
/// source-controlled draft catalog instead of preserving stale first-seed bytes.
pub async fn run(pool: &PgPool, dir: &str) -> anyhow::Result<()> {
    let dir_path = Path::new(dir);
    if !dir_path.is_dir() {
        tracing::debug!(dir, "seed dir absent — skipping");
        return Ok(());
    }
    let mut files: Vec<_> = std::fs::read_dir(dir_path)
        .with_context(|| format!("read seed dir {dir}"))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
        .collect();
    files.sort();

    // Tests and local stacked services can invoke seeding concurrently. Serialize
    // those runs inside the target database and keep the catalog atomic; a
    // partially observed seed is not a valid rules revision for evaluation.
    // The key is scoped to MPEx seeding and is transaction-scoped, so cancellation
    // or failure releases it with the transaction rather than leaking a session lock.
    const SEED_LOCK_KEY: i64 = 7_304_413;
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(SEED_LOCK_KEY)
        .execute(&mut *tx)
        .await?;
    for file in files {
        let sql =
            std::fs::read_to_string(&file).with_context(|| format!("read {}", file.display()))?;
        sqlx::raw_sql(&sql)
            .execute(&mut *tx)
            .await
            .with_context(|| format!("seed {}", file.display()))?;
        tracing::info!(file = %file.display(), "seeded");
    }
    tx.commit().await?;

    // Release validation is opt-in because ordinary dev lanes may intentionally
    // carry unpublished operator edits. CI/release lanes set this when the seed
    // is expected to be the complete source-controlled artifact set.
    if std::env::var("SEED_REQUIRE_PUBLISHED_CONVERGENCE").is_ok_and(|value| {
        matches!(
            value.to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    }) {
        let drift = validate_published_convergence(pool).await?;
        if !drift.is_empty() {
            anyhow::bail!(
                "seed draft artifacts differ from latest published dev artifacts; publish intentionally before release: {}",
                drift.join(", ")
            );
        }
    }
    Ok(())
}

/// Return artifact identities whose current dev draft differs from the latest
/// dev published row. Draft-only artifacts are expected before first publish;
/// this validator catches the dangerous shadowing case where an older
/// published row masks newer seed source in default/latest evaluation.
///
/// The comparison is deliberately limited to the artifact payloads seeding owns
/// (decisions, matrices, rate sheets, programs). Products are not versioned
/// artifacts, and expressions/overrides are operator content rather than seed
/// source in this repository.
pub async fn validate_published_convergence(pool: &PgPool) -> anyhow::Result<Vec<String>> {
    let rows: Vec<String> = sqlx::query_scalar(
        "WITH dp AS (
           SELECT DISTINCT ON (key) key, kind, product_code, jdm FROM decisions
           WHERE status = 'published' AND env = 'dev' ORDER BY key, published_at DESC
         ), mp AS (
           SELECT DISTINCT ON (key) key, kind, product_code, spec, jdm FROM matrices
           WHERE status = 'published' AND env = 'dev' ORDER BY key, published_at DESC
         ), rp AS (
           SELECT DISTINCT ON (key) key, spec FROM rate_sheets
           WHERE status = 'published' AND env = 'dev' ORDER BY key, published_at DESC
         ), pp AS (
           SELECT DISTINCT ON (key) key, spec FROM programs
           WHERE status = 'published' AND env = 'dev' ORDER BY key, published_at DESC
         )
         SELECT artifact FROM (
           SELECT 'decision:' || d.key AS artifact
           FROM decisions d JOIN dp p ON p.key = d.key
           WHERE d.status = 'draft' AND d.env = 'dev'
             AND (d.kind IS DISTINCT FROM p.kind
                  OR d.product_code IS DISTINCT FROM p.product_code
                  OR d.jdm IS DISTINCT FROM p.jdm)
           UNION ALL
           SELECT 'matrix:' || m.key
           FROM matrices m JOIN mp p ON p.key = m.key
           WHERE m.status = 'draft' AND m.env = 'dev'
             AND (m.kind IS DISTINCT FROM p.kind
                  OR m.product_code IS DISTINCT FROM p.product_code
                  OR m.spec IS DISTINCT FROM p.spec
                  OR m.jdm IS DISTINCT FROM p.jdm)
           UNION ALL
           SELECT 'rate_sheet:' || r.key
           FROM rate_sheets r JOIN rp p ON p.key = r.key
           WHERE r.status = 'draft' AND r.env = 'dev' AND r.spec IS DISTINCT FROM p.spec
           UNION ALL
           SELECT 'program:' || g.key
           FROM programs g JOIN pp p ON p.key = g.key
           WHERE g.status = 'draft' AND g.env = 'dev' AND g.spec IS DISTINCT FROM p.spec
         ) drift ORDER BY artifact",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows)
}
