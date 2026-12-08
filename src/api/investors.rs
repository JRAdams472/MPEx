use axum::extract::State;
use axum::Json;
use serde_json::Value;

use crate::api::AppState;
use crate::error::AppError;

/// GET /api/investors — investor/tenant catalog registry. These rows are
/// descriptive catalog metadata and content governance, not executable rules.
pub async fn list(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let rows = sqlx::query_as::<_, (String, String, String, String, String, bool, String, Value)>(
        "SELECT code, name, kind, owner, content_class, active, notes, metadata
         FROM investors ORDER BY code",
    )
    .fetch_all(&state.pool)
    .await?;
    let investors: Vec<Value> = rows
        .into_iter()
        .map(
            |(code, name, kind, owner, content_class, active, notes, metadata)| {
                serde_json::json!({
                    "code": code,
                    "name": name,
                    "kind": kind,
                    "owner": owner,
                    "contentClass": content_class,
                    "active": active,
                    "notes": notes,
                    "metadata": metadata,
                })
            },
        )
        .collect();
    Ok(Json(serde_json::json!({ "investors": investors })))
}
