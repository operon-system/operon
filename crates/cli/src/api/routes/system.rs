use crate::AppState;
use crate::api::handlers::health::health;
use crate::api::handlers::sse::sse;
use crate::api::handlers::system::{
    batch_delete_notifications, clear_notifications, clear_processes, create_workspace,
    delete_all_ci_logs, delete_ci_log_by_id, delete_workspace, get_ci_log_by_id, get_ci_logs,
    get_metrics, get_operator_profile, get_process_output, get_system_info, get_system_monitors,
    list_notifications, list_processes, list_workspaces, mark_notifications_read,
    migrate_workspaces, post_ci_run, set_notifications_dnd, stop_process, switch_workspace,
    update_operator_profile, update_workspace, upsert_notification,
};
use axum::{
    Router,
    routing::{delete, get, patch, post, put},
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/events", get(sse))
        .route("/system/metrics", get(get_metrics))
        .route(
            "/system/ci-logs",
            get(get_ci_logs).delete(delete_all_ci_logs),
        )
        .route(
            "/system/ci-logs/{run_id}",
            get(get_ci_log_by_id).delete(delete_ci_log_by_id),
        )
        .route("/system/ci-run", post(post_ci_run))
        .route(
            "/system/processes",
            get(list_processes).delete(clear_processes),
        )
        .route("/system/processes/{run_id}", delete(stop_process))
        .route("/system/processes/{run_id}/output", get(get_process_output))
        .route("/system/info", get(get_system_info))
        .route("/system/monitors", get(get_system_monitors))
        .route(
            "/system/profile",
            get(get_operator_profile).put(update_operator_profile),
        )
        .route(
            "/system/notifications",
            get(list_notifications)
                .post(upsert_notification)
                .delete(clear_notifications),
        )
        .route("/system/notifications/read", post(mark_notifications_read))
        .route(
            "/system/notifications/batch-delete",
            post(batch_delete_notifications),
        )
        .route("/system/notifications/dnd", put(set_notifications_dnd))
        .route(
            "/system/workspaces",
            get(list_workspaces).post(create_workspace),
        )
        .route(
            "/system/workspaces/{id}",
            patch(update_workspace).delete(delete_workspace),
        )
        .route("/system/workspaces/switch", post(switch_workspace))
        .route("/system/workspaces/migrate", post(migrate_workspaces))
}
