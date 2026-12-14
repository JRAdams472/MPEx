use std::path::{Path, PathBuf};

use anyhow::Context;
use sqlx::PgPool;

/// Executes every `*.sql` in `dir` in filename order after migrations.
/// Seed scripts must be idempotent upserts so a repeated boot converges the
/// source-controlled draft catalog instead of preserving stale first-seed bytes.
pub async fn run(pool: &PgPool, dir: &str) -> anyhow::Result<()> {
    run_with_excluded_files(pool, dir, &[]).await
}

/// Like [`run`], but skips exact filenames listed in `excluded_files`. Release
/// deployments use this to keep development-only identity grants out of the
/// otherwise source-controlled demo catalog seed.
pub async fn run_with_excluded_files(
    pool: &PgPool,
    dir: &str,
    excluded_files: &[String],
) -> anyhow::Result<()> {
    let files = sql_files(dir, excluded_files)?;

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

fn sql_files(dir: &str, excluded_files: &[String]) -> anyhow::Result<Vec<PathBuf>> {
    let dir_path = Path::new(dir);
    if !dir_path.is_dir() {
        tracing::debug!(dir, "seed dir absent — skipping");
        return Ok(Vec::new());
    }
    let mut files: Vec<_> = std::fs::read_dir(dir_path)
        .with_context(|| format!("read seed dir {dir}"))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "sql"))
        .filter(|p| {
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                return true;
            };
            let excluded = excluded_files.iter().any(|excluded| excluded == name);
            if excluded {
                tracing::info!(file = %p.display(), "seed file excluded");
            }
            !excluded
        })
        .collect();
    files.sort();
    Ok(files)
}

/// Insert bootstrap role grants supplied by deployment configuration.
///
/// Format: comma-separated `subject_type:subject:role` entries, for example
/// `email:admin@example.com:admin,email:viewer@example.com:viewer`. This is
/// intentionally environment input rather than seed SQL so public deployments
/// can bootstrap their own identities without committing environment-specific
/// principals or reusing development credentials.
pub async fn bootstrap_role_grants(pool: &PgPool, spec: &str) -> anyhow::Result<usize> {
    let grants = parse_bootstrap_grants(spec)?;
    let mut tx = pool.begin().await?;
    let mut inserted = 0usize;
    for (subject_type, subject, role) in &grants {
        let result = sqlx::query(
            "INSERT INTO role_grants (subject_type, subject, role, granted_by)
             VALUES ($1, $2, $3, 'seed-bootstrap-env')
             ON CONFLICT (subject_type, subject, role) DO NOTHING",
        )
        .bind(subject_type)
        .bind(subject)
        .bind(role)
        .execute(&mut *tx)
        .await?;
        inserted += result.rows_affected() as usize;
    }
    tx.commit().await?;
    if !grants.is_empty() {
        tracing::info!(
            count = grants.len(),
            inserted,
            "bootstrap role grants converged"
        );
    }
    Ok(inserted)
}

fn parse_bootstrap_grants(spec: &str) -> anyhow::Result<Vec<(String, String, String)>> {
    spec.split(',')
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(|entry| {
            let parts: Vec<_> = entry.split(':').collect();
            if parts.len() != 3 {
                anyhow::bail!("bootstrap grant must be subject_type:subject:role, got {entry:?}");
            }
            let subject_type = parts[0].trim();
            let subject = parts[1].trim();
            let role = parts[2].trim();
            if !matches!(subject_type, "sub" | "email" | "aud") {
                anyhow::bail!("bootstrap grant subject_type must be sub|email|aud: {entry:?}");
            }
            if !matches!(role, "viewer" | "pricer" | "admin" | "auditor" | "service") {
                anyhow::bail!("bootstrap grant role is invalid: {entry:?}");
            }
            if subject.is_empty() || subject.len() > 320 || subject.chars().any(char::is_control) {
                anyhow::bail!(
                    "bootstrap grant subject is empty, too long, or control-character-bearing"
                );
            }
            Ok((
                subject_type.to_string(),
                subject.to_string(),
                role.to_string(),
            ))
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::{parse_bootstrap_grants, sql_files};

    #[test]
    fn seed_exclusion_matches_exact_filenames() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/seed");
        let excluded = vec!["002_dev_principals.sql".to_string()];
        let files = sql_files(dir, &excluded).expect("seed files enumerate");
        assert!(files.len() >= 10, "expected realistic catalog seed files");
        assert!(files.iter().all(|path| {
            path.file_name().and_then(|name| name.to_str()) != Some("002_dev_principals.sql")
        }));
        assert!(files.iter().any(|path| {
            path.file_name().and_then(|name| name.to_str()) == Some("001_demo.sql")
        }));
    }

    #[test]
    fn bootstrap_grant_parser_validates_shape_and_values() {
        let grants = parse_bootstrap_grants(
            "email:admin@example.com:admin, email:viewer@example.com:viewer,aud:mpex-svc:service",
        )
        .expect("valid bootstrap grants parse");
        assert_eq!(grants.len(), 3);
        assert_eq!(
            grants[0],
            (
                "email".to_string(),
                "admin@example.com".to_string(),
                "admin".to_string()
            )
        );

        for invalid in [
            "email:admin@example.com",
            "bad:admin@example.com:admin",
            "email:admin@example.com:owner",
            "email::admin",
            "email:admin@example.com:admin:extra",
        ] {
            assert!(
                parse_bootstrap_grants(invalid).is_err(),
                "invalid grant unexpectedly parsed: {invalid}"
            );
        }
    }
}
