use crate::AppState;
use crate::api::handlers::workflows::{
    approve_workflow_run, delete_action_block, delete_workflow, discard_action_block_heal,
    draft_action_block_prompt, get_workflow_run, list_action_blocks, list_workflow_runs,
    list_workflows, poll_block_recording, promote_action_block_heal, run_workflow,
    self_heal_action_block, start_block_recording, stop_block_recording, upsert_action_block,
    upsert_workflow,
};
use axum::{
    Router,
    routing::{delete, get, post},
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/automation/blocks",
            get(list_action_blocks).post(upsert_action_block),
        )
        .route("/automation/blocks/{id}", delete(delete_action_block))
        .route(
            "/automation/blocks/draft-from-prompt",
            post(draft_action_block_prompt),
        )
        .route(
            "/automation/blocks/record/start",
            post(start_block_recording),
        )
        .route("/automation/blocks/record/stop", post(stop_block_recording))
        .route(
            "/automation/blocks/record/{browser_id}",
            get(poll_block_recording),
        )
        .route(
            "/automation/blocks/{id}/self-heal",
            post(self_heal_action_block),
        )
        .route(
            "/automation/blocks/{id}/promote",
            post(promote_action_block_heal),
        )
        .route(
            "/automation/blocks/{id}/rollback",
            post(discard_action_block_heal),
        )
        .route(
            "/automation/workflows",
            get(list_workflows).post(upsert_workflow),
        )
        .route("/automation/workflows/{id}", delete(delete_workflow))
        .route("/automation/workflows/{id}/run", post(run_workflow))
        .route("/automation/runs", get(list_workflow_runs))
        .route("/automation/runs/{id}", get(get_workflow_run))
        .route("/automation/runs/{id}/approve", post(approve_workflow_run))
}
