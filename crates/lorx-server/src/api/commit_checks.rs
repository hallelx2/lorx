//! External GitHub checks and deployments of one commit.

use axum::{
    Json,
    extract::{Path, State},
};

use super::repos::load;
use crate::{
    authz::{Action, Area, Principal},
    error::{ApiError, ApiResult, ErrorBody},
    github_external::{self, CommitChecksOut},
    state::AppState,
};

/// External checks and deployments of one commit, beside Lorx's own runs.
#[utoipa::path(
    get,
    path = "/repos/{owner}/{repo}/commits/{sha}/checks",
    tag = "code",
    params(("owner" = String, Path), ("repo" = String, Path), ("sha" = String, Path)),
    responses((status = 200, body = CommitChecksOut), (status = 404, body = ErrorBody))
)]
pub async fn get(
    State(state): State<AppState>,
    principal: Principal,
    Path((owner, name, sha)): Path<(String, String, String)>,
) -> ApiResult<Json<CommitChecksOut>> {
    let repo = load(&state, &principal, &owner, &name, Action::Read(Area::Code)).await?;
    if !sha.bytes().all(|b| b.is_ascii_hexdigit()) || sha.len() < 7 {
        return Err(ApiError::not_found("No such branch, tag or commit."));
    }
    Ok(Json(github_external::report(&state, &repo.id, &sha).await))
}
