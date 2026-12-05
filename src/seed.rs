use std::path::Path;

use anyhow::Context;
use sqlx::PgPool;

/// Executes every `*.sql` in `dir` in filename order after migrations.
/// Seed scripts must be idempotent (guard with WHERE NOT EXISTS / ON CONFLICT).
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
    Ok(())
}
