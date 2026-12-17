use crate::api::handlers::access_tokens::{
    create_access_token, delete_access_token, list_access_tokens, revoke_access_token,
};
use crate::api::handlers::browser_ops::{
    activate_browser_tab, batch_live_check_browsers, batch_navigate_browsers,
    capture_browser_screenshot, clear_browser_storage, close_browser_tab, evaluate_browser_js,
    export_browser_bundle, export_browser_cookies, import_browser_bundle, import_browser_cookies,
    inspect_browser_stealth, list_browser_presets, list_browser_sessions, list_browser_tabs,
    list_live_check_presets, list_trashed_browsers, live_check_browser, operate_browser_tab,
    restore_browser,
};
use crate::api::handlers::browsers::{
    auto_detect_browsers, batch_create_browsers, batch_delete_browser_activity,
    batch_delete_browsers, batch_patch_browsers, clear_browser_activity,
    clear_workspace_browser_activity, clone_browser, create_browser, delete_browser, focus_browser,
    get_browser_detail, get_browser_sync_status, get_browsers, import_csv, list_browser_activity,
    list_workspace_browser_activity, move_browser, patch_browser, probe_browser_proxy,
    set_default_browser, sideload_extension, start_browser, start_browser_sync, stop_browser,
    stop_browser_sync, tile_browser_windows, unbind_browser, update_browser,
    update_browser_extensions,
};
use crate::api::handlers::chat::{
    add_chat_checkpoint, create_chat_thread, delete_chat_thread, get_chat_thread_state,
    get_chat_workspace, recall_chat_threads, save_chat_thread_state, update_chat_workspace,
};
use crate::api::handlers::drivers::{
    cancel_driver_download, delete_driver, get_driver_schema, install_driver, list_drivers,
    use_driver,
};
use crate::api::handlers::health::health;
use crate::api::handlers::memory::{
    create_workspace_memory, delete_workspace_memory, list_workspace_memories,
    update_workspace_memory,
};
use crate::api::handlers::proxies::{
    batch_import_proxies, create_proxy, delete_proxy, list_proxies, patch_proxy, probe_pool_proxy,
};
use crate::api::handlers::secrets::{delete_secret, get_secrets, list_credentials, set_secret};
use crate::api::handlers::settings::{get_settings, patch_settings, update_settings};
use crate::api::handlers::skills::{
    delete_skill, get_skill, list_skills, save_skill, update_skill,
};
use crate::api::handlers::sse::sse;
use crate::api::handlers::system::{
    batch_delete_notifications, clear_notifications, clear_processes, create_workspace,
    delete_all_ci_logs, delete_ci_log_by_id, delete_workspace, get_ci_log_by_id, get_ci_logs,
    get_metrics, get_operator_profile, get_process_output, get_system_info, get_system_monitors,
    kill_browsers, list_notifications, list_processes, list_workspaces, mark_notifications_read,
    migrate_workspaces, post_ci_run, set_notifications_dnd, stop_process, switch_workspace,
    update_operator_profile, update_workspace, upsert_notification,
};
use crate::api::handlers::tasks::{
    batch_delete_tasks, bulk_update_tasks, create_task, delete_task, list_tasks, patch_task,
};
use crate::api::handlers::terminal::{reject_disallowed_ws_origin, terminal_ws};
use crate::api::handlers::workflows::{
    approve_workflow_run, delete_action_block, delete_workflow, discard_action_block_heal,
    draft_action_block_prompt, get_workflow_run, list_action_blocks, list_workflow_runs,
    list_workflows, poll_block_recording, promote_action_block_heal, run_workflow,
    self_heal_action_block, start_block_recording, stop_block_recording, upsert_action_block,
    upsert_workflow,
};
use axum::{
    Router, response::IntoResponse, routing::delete, routing::get, routing::patch, routing::post,
    routing::put,
};
use tower_http::cors::{Any, CorsLayer};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

#[derive(OpenApi)]
#[openapi(
    paths(
        crate::api::handlers::health::health,
        crate::api::handlers::sse::sse,
        crate::api::handlers::system::kill_browsers,
        crate::api::handlers::system::get_metrics,
        crate::api::handlers::system::get_ci_logs,
        crate::api::handlers::system::get_ci_log_by_id,
        crate::api::handlers::system::delete_all_ci_logs,
        crate::api::handlers::system::delete_ci_log_by_id,
        crate::api::handlers::system::post_ci_run,
        crate::api::handlers::system::list_processes,
        crate::api::handlers::system::clear_processes,
        crate::api::handlers::system::get_process_output,
        crate::api::handlers::system::stop_process,
        crate::api::handlers::system::get_system_info,
        crate::api::handlers::system::get_system_monitors,
        crate::api::handlers::system::get_operator_profile,
        crate::api::handlers::system::update_operator_profile,
        crate::api::handlers::system::list_notifications,
        crate::api::handlers::system::upsert_notification,
        crate::api::handlers::system::clear_notifications,
        crate::api::handlers::system::mark_notifications_read,
        crate::api::handlers::system::batch_delete_notifications,
        crate::api::handlers::system::set_notifications_dnd,
        crate::api::handlers::chat::get_chat_workspace,
        crate::api::handlers::chat::update_chat_workspace,
        crate::api::handlers::chat::create_chat_thread,
        crate::api::handlers::chat::get_chat_thread_state,
        crate::api::handlers::chat::save_chat_thread_state,
        crate::api::handlers::chat::delete_chat_thread,
        crate::api::handlers::chat::add_chat_checkpoint,
        crate::api::handlers::chat::recall_chat_threads,
        crate::api::handlers::skills::list_skills,
        crate::api::handlers::skills::get_skill,
        crate::api::handlers::skills::save_skill,
        crate::api::handlers::skills::update_skill,
        crate::api::handlers::skills::delete_skill,
        crate::api::handlers::memory::list_workspace_memories,
        crate::api::handlers::memory::create_workspace_memory,
        crate::api::handlers::memory::update_workspace_memory,
        crate::api::handlers::memory::delete_workspace_memory,
        crate::api::handlers::system::list_workspaces,
        crate::api::handlers::system::create_workspace,
        crate::api::handlers::system::update_workspace,
        crate::api::handlers::system::delete_workspace,
        crate::api::handlers::system::switch_workspace,
        crate::api::handlers::system::migrate_workspaces,
        crate::api::handlers::access_tokens::list_access_tokens,
        crate::api::handlers::access_tokens::create_access_token,
        crate::api::handlers::access_tokens::revoke_access_token,
        crate::api::handlers::access_tokens::delete_access_token,
        crate::api::handlers::secrets::get_secrets,
        crate::api::handlers::secrets::list_credentials,
        crate::api::handlers::secrets::set_secret,
        crate::api::handlers::secrets::delete_secret,
        crate::api::handlers::browsers::get_browsers,
        crate::api::handlers::browsers::get_browser_detail,
        crate::api::handlers::browsers::list_workspace_browser_activity,
        crate::api::handlers::browsers::clear_workspace_browser_activity,
        crate::api::handlers::browsers::batch_delete_browser_activity,
        crate::api::handlers::browsers::list_browser_activity,
        crate::api::handlers::browsers::clear_browser_activity,
        crate::api::handlers::browsers::create_browser,
        crate::api::handlers::browsers::update_browser,
        crate::api::handlers::browsers::patch_browser,
        crate::api::handlers::browsers::delete_browser,
        crate::api::handlers::browsers::clone_browser,
        crate::api::handlers::browsers::move_browser,
        crate::api::handlers::browsers::unbind_browser,
        crate::api::handlers::browsers::probe_browser_proxy,
        crate::api::handlers::browsers::batch_create_browsers,
        crate::api::handlers::browsers::batch_delete_browsers,
        crate::api::handlers::browsers::batch_patch_browsers,
        crate::api::handlers::browsers::start_browser,
        crate::api::handlers::browsers::stop_browser,
        crate::api::handlers::browsers::focus_browser,
        crate::api::handlers::browsers::tile_browser_windows,
        crate::api::handlers::browsers::get_browser_sync_status,
        crate::api::handlers::browsers::start_browser_sync,
        crate::api::handlers::browsers::stop_browser_sync,
        crate::api::handlers::browser_ops::list_browser_presets,
        crate::api::handlers::browser_ops::list_trashed_browsers,
        crate::api::handlers::browser_ops::restore_browser,
        crate::api::handlers::browser_ops::export_browser_bundle,
        crate::api::handlers::browser_ops::import_browser_bundle,
        crate::api::handlers::browser_ops::export_browser_cookies,
        crate::api::handlers::browser_ops::import_browser_cookies,
        crate::api::handlers::browser_ops::list_live_check_presets,
        crate::api::handlers::browser_ops::list_browser_sessions,
        crate::api::handlers::browser_ops::live_check_browser,
        crate::api::handlers::browser_ops::batch_live_check_browsers,
        crate::api::handlers::browser_ops::inspect_browser_stealth,
        crate::api::handlers::browser_ops::list_browser_tabs,
        crate::api::handlers::browser_ops::operate_browser_tab,
        crate::api::handlers::browser_ops::activate_browser_tab,
        crate::api::handlers::browser_ops::close_browser_tab,
        crate::api::handlers::browser_ops::batch_navigate_browsers,
        crate::api::handlers::browser_ops::capture_browser_screenshot,
        crate::api::handlers::browser_ops::clear_browser_storage,
        crate::api::handlers::browser_ops::evaluate_browser_js,
        crate::api::handlers::proxies::list_proxies,
        crate::api::handlers::proxies::create_proxy,
        crate::api::handlers::proxies::patch_proxy,
        crate::api::handlers::proxies::delete_proxy,
        crate::api::handlers::proxies::batch_import_proxies,
        crate::api::handlers::proxies::probe_pool_proxy,
        crate::api::handlers::settings::get_settings,
        crate::api::handlers::settings::update_settings,
        crate::api::handlers::settings::patch_settings,
        crate::api::handlers::browsers::import_csv,
        crate::api::handlers::browsers::sideload_extension,
        crate::api::handlers::browsers::update_browser_extensions,
        crate::api::handlers::browsers::auto_detect_browsers,
        crate::api::handlers::browsers::set_default_browser,
        crate::api::handlers::drivers::list_drivers,
        crate::api::handlers::drivers::get_driver_schema,
        crate::api::handlers::drivers::install_driver,
        crate::api::handlers::drivers::cancel_driver_download,
        crate::api::handlers::drivers::use_driver,
        crate::api::handlers::drivers::delete_driver,
        crate::api::handlers::tasks::list_tasks,
        crate::api::handlers::tasks::create_task,
        crate::api::handlers::tasks::patch_task,
        crate::api::handlers::tasks::bulk_update_tasks,
        crate::api::handlers::tasks::batch_delete_tasks,
        crate::api::handlers::tasks::delete_task,
        crate::api::handlers::workflows::list_action_blocks,
        crate::api::handlers::workflows::upsert_action_block,
        crate::api::handlers::workflows::delete_action_block,
        crate::api::handlers::workflows::draft_action_block_prompt,
        crate::api::handlers::workflows::start_block_recording,
        crate::api::handlers::workflows::poll_block_recording,
        crate::api::handlers::workflows::stop_block_recording,
        crate::api::handlers::workflows::self_heal_action_block,
        crate::api::handlers::workflows::promote_action_block_heal,
        crate::api::handlers::workflows::discard_action_block_heal,
        crate::api::handlers::workflows::list_workflows,
        crate::api::handlers::workflows::upsert_workflow,
        crate::api::handlers::workflows::delete_workflow,
        crate::api::handlers::workflows::run_workflow,
        crate::api::handlers::workflows::list_workflow_runs,
        crate::api::handlers::workflows::get_workflow_run,
        crate::api::handlers::workflows::approve_workflow_run
    ),
    info(
        title = "CLI & Core Gateway API",
        version = "1.0.0",
        description = "Embedded Backend for Frontend (BFF) Gateway, WebSocket/SSE event hub, and SQLite storage gateway for the Ecosystem.",
        contact(
            name = "Ecosystem",
            url = "https://github.com/operon-system/operon"
        ),
        license(
            name = "MIT"
        )
    ),
    servers(
        (url = "http://127.0.0.1:8765", description = "Local Gateway Server")
    ),
    components(
        schemas(
            crate::core::error::ApiErrorResponse,
            crate::api::handlers::health::HealthResponse,
            crate::api::handlers::system::SystemMetricsResponse,
            crate::api::handlers::system::CiCacheEntry,
            crate::api::handlers::system::CiLogFileEntry,
            crate::api::handlers::system::CiLogsDeleteResponse,
            crate::api::handlers::system::CiLogsResponse,
            crate::api::handlers::system::RunnerIdentityResponse,
            crate::api::handlers::system::DisplayRect,
            crate::api::handlers::system::DisplayMonitorInfo,
            crate::api::handlers::system::SystemMonitorsResponse,
            crate::api::handlers::system::SystemResponse,
            crate::infrastructure::db::WorkspaceRecord,
            crate::api::handlers::system::WorkspaceListResponse,
            crate::api::handlers::system::CreateWorkspaceRequest,
            crate::api::handlers::system::UpdateWorkspaceRequest,
            crate::api::handlers::system::SwitchWorkspaceRequest,
            crate::api::handlers::system::SwitchWorkspaceResponse,
            crate::api::handlers::system::DeleteWorkspaceResponse,
            crate::api::handlers::system::MigrateWorkspacesRequest,
            crate::api::handlers::browsers::AutoDetectBrowsersRequest,
            crate::infrastructure::db::FingerprintConfig,
            crate::infrastructure::db::BrowserActivityLog,
            crate::api::handlers::browsers::BrowserActivityListResponse,
            crate::api::handlers::browsers::ClearBrowserActivityResponse,
            crate::api::handlers::browsers::BatchDeleteBrowserActivityRequest,
            crate::core::browser::importer::CsvImportError,
            crate::api::handlers::browsers::BrowserResponse,
            crate::api::handlers::browsers::CreateBrowserRequest,
            crate::api::handlers::browsers::CreateBrowserResponse,
            crate::api::handlers::browsers::UpdateBrowserRequest,
            crate::api::handlers::browsers::UpdateBrowserResponse,
            crate::api::handlers::browsers::PatchBrowserRequest,
            crate::api::handlers::browsers::CloneBrowserRequest,
            crate::api::handlers::browsers::MoveBrowserRequest,
            crate::api::handlers::browsers::UnbindBrowserResponse,
            crate::api::handlers::browsers::ProbeProxyRequest,
            crate::api::handlers::browsers::ProbeProxyResponse,
            crate::api::handlers::browsers::BatchCreateBrowsersRequest,
            crate::api::handlers::browsers::BatchCreateBrowsersResponse,
            crate::api::handlers::browsers::BatchDeleteBrowsersRequest,
            crate::api::handlers::browsers::BatchDeleteFailure,
            crate::api::handlers::browsers::BatchDeleteBrowsersResponse,
            crate::api::handlers::browsers::BatchTagsMode,
            crate::api::handlers::browsers::BatchPatchBrowsersRequest,
            crate::api::handlers::browsers::BatchPatchBrowsersResponse,
            crate::api::handlers::browsers::UpdateExtensionsRequest,
            crate::api::handlers::browsers::DeleteBrowserResponse,
            crate::api::handlers::browsers::GridWorkArea,
            crate::api::handlers::browsers::StartBrowserSessionRequest,
            crate::api::handlers::browsers::StartBrowserSessionResponse,
            crate::api::handlers::browsers::TileBrowserWindowsRequest,
            crate::api::handlers::browsers::TileBrowserWindowsResponse,
            crate::api::handlers::browsers::StopBrowserResponse,
            crate::api::handlers::browsers::SetDefaultBrowserResponse,
            crate::api::handlers::drivers::DriverReleaseItem,
            crate::api::handlers::drivers::ListDriversResponse,
            crate::api::handlers::drivers::DriverActionResponse,
            crate::core::browser::driver_schema::DriverSchemaWidget,
            crate::core::browser::driver_schema::DriverFieldStorage,
            crate::core::browser::driver_schema::DriverFieldOption,
            crate::core::browser::driver_schema::DriverSchemaField,
            crate::core::browser::driver_schema::DriverCapabilitySchema,
            crate::core::browser::driver_schema::DriverSchemaRegistryResponse,
            crate::api::handlers::browsers::ImportCsvPayload,
            crate::api::handlers::browsers::ImportCsvResponse,
            crate::api::handlers::browsers::SideloadExtensionPayload,
            crate::api::handlers::browsers::SideloadExtensionResponse,
            crate::api::handlers::browser_ops::BrowserPresetItem,
            crate::api::handlers::browser_ops::ExportBundleResponse,
            crate::api::handlers::browser_ops::ImportBundleRequest,
            crate::api::handlers::browser_ops::ImportBundleResponse,
            crate::api::handlers::browser_ops::ExportCookiesResponse,
            crate::api::handlers::browser_ops::ImportCookiesRequest,
            crate::api::handlers::browser_ops::ImportCookiesResponse,
            crate::api::handlers::browser_ops::InspectBrowserRequest,
            crate::api::handlers::browser_ops::StealthAuditCheckDto,
            crate::api::handlers::browser_ops::StealthAuditResponse,
            crate::core::browser::live_check::LiveCheckPreset,
            crate::core::browser::live_check::LiveCheckRequest,
            crate::core::browser::live_check::BatchLiveCheckRequest,
            crate::core::browser::live_check::ProfileLiveCheckResult,
            crate::infrastructure::db::BrowserSessionCheckRecord,
            crate::infrastructure::db::BrowserSessionRow,
            browser::PortableCookie,
            crate::api::handlers::proxies::ProxyResponse,
            crate::api::handlers::proxies::CreateProxyRequest,
            crate::api::handlers::proxies::PatchProxyRequest,
            crate::api::handlers::proxies::BatchImportProxiesRequest,
            crate::api::handlers::proxies::BatchImportProxiesResponse,
            crate::infrastructure::db::AccessTokenRecord,
            crate::api::handlers::access_tokens::AccessTokenListResponse,
            crate::api::handlers::access_tokens::CreateAccessTokenRequest,
            crate::api::handlers::access_tokens::CreateAccessTokenResponse,
            crate::api::handlers::access_tokens::DeleteAccessTokenResponse,
            crate::api::handlers::secrets::SecretRow,
        crate::api::handlers::secrets::SecretStoreStatus,
        crate::api::handlers::secrets::CredentialList,
        crate::api::handlers::secrets::SetSecretRequest,
        crate::api::handlers::secrets::SecretOpResult,
            crate::infrastructure::db::TaskRecord,
            crate::api::handlers::tasks::CreateTaskRequest,
            crate::api::handlers::tasks::PatchTaskRequest,
            crate::api::handlers::tasks::BulkUpdateTasksRequest,
            crate::api::handlers::tasks::BatchDeleteTasksRequest,
            crate::api::handlers::tasks::TaskMutationCountResponse,
            crate::infrastructure::db::OperatorProfileRecord,
            crate::api::handlers::system::UpdateOperatorProfileRequest,
            crate::infrastructure::db::StoredNotification,
            crate::api::handlers::system::NotificationsStateResponse,
            crate::api::handlers::system::MarkNotificationsReadRequest,
            crate::api::handlers::system::BatchDeleteNotificationsRequest,
            crate::api::handlers::system::SetNotificationsDndRequest,
            crate::infrastructure::db::StoredChatThreadSummary,
            crate::infrastructure::db::ChatEngineSettingsRecord,
            crate::api::handlers::chat::ChatWorkspaceStateResponse,
            crate::api::handlers::chat::UpdateChatWorkspaceRequest,
            crate::api::handlers::chat::SaveChatThreadStateRequest,
            crate::api::handlers::chat::ChatThreadStateResponse,
            crate::api::handlers::chat::AddChatCheckpointRequest,
            crate::api::handlers::chat::ChatCheckpointsResponse,
            crate::infrastructure::db::ChatRecallMatch,
            crate::api::handlers::chat::ChatRecallResponse,
            crate::infrastructure::db::SkillSummary,
            crate::infrastructure::db::SkillRecord,
            crate::api::handlers::skills::SkillListResponse,
            crate::api::handlers::skills::SaveSkillRequest,
            crate::api::handlers::skills::UpdateSkillRequest,
            crate::infrastructure::db::WorkspaceMemoryRecord,
            crate::infrastructure::db::WorkspaceMemoryListResponse,
            crate::api::handlers::memory::CreateWorkspaceMemoryRequest,
            crate::api::handlers::memory::UpdateWorkspaceMemoryRequest,
            crate::core::models::settings::BrowsersSettings,
            crate::core::models::settings::UpdateBrowsersSettingsRequest,
            crate::core::automation::ActionStepKind,
            crate::core::automation::ActionStep,
            crate::core::automation::ActionParamField,
            crate::core::automation::ActionBlockDto,
            crate::core::automation::UpsertActionBlockRequest,
            crate::core::automation::ActionBlockListResponse,
            crate::core::automation::PromptDraftRequest,
            crate::core::automation::PromptDraftResponse,
            crate::core::automation::StartRecordingRequest,
            crate::core::automation::StopRecordingRequest,
            crate::core::automation::RecordedEventDto,
            crate::core::automation::RecordingSessionResponse,
            crate::core::automation::WorkflowStage,
            crate::core::automation::WorkflowDefinitionDto,
            crate::core::automation::UpsertWorkflowRequest,
            crate::core::automation::WorkflowListResponse,
            crate::core::automation::RunWorkflowRequest,
            crate::core::automation::RunWorkflowResponse,
            crate::core::automation::PendingGateInfo,
            crate::core::automation::AutomationRunLogDto,
            crate::core::automation::AutomationRunDto,
            crate::core::automation::AutomationRunListResponse,
            crate::core::automation::ApproveRunRequest,
            crate::core::automation::SelfHealRequest,
            crate::core::automation::WorkspaceQuery
        )
    ),
    tags(
        (name = "Access Tokens", description = "Persistent revocable Bearer access token management"),
        (name = "Browsers", description = "Chromium instance lifecycle and profile isolation endpoints"),
        (name = "Events", description = "Real-time SSE telemetry endpoints"),
        (name = "Secrets", description = "Local encrypted secret store endpoints"),
        (name = "System", description = "System metrics and diagnostics endpoints"),
        (name = "Tasks", description = "SQLite tasks linked to browser profiles"),
        (name = "Workflows", description = "Hybrid action-block workflow library, recorder, self-healing, and batch runs"),
        (name = "Workspaces", description = "Local workspace catalog and active workspace context")
    )
)]
pub struct ApiDoc;

async fn root_handler(headers: axum::http::HeaderMap) -> axum::response::Response {
    let wants_html = headers
        .get(axum::http::header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("text/html"));

    if !wants_html {
        return axum::Json(serde_json::json!({
            "service": "cli",
            "version": env!("CARGO_PKG_VERSION"),
            "role": "embedded-bff-gateway",
            "status": "running",
            "docs": "/swagger-ui/",
            "api": "/api/v1"
        }))
        .into_response();
    }

    if crate::infrastructure::updater::web::web_index_path().exists() {
        let port = 5320u16;
        if !crate::commands::desk::is_web_port_ready(port).await {
            let _ = crate::commands::desk::spawn_detached_web_server(port);
            for _ in 0..6 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if crate::commands::desk::is_web_port_ready(port).await {
                    break;
                }
            }
        }
        if crate::commands::desk::is_web_port_ready(port).await {
            let target =
                crate::commands::desk::build_web_console_launch_url(port, "/dashboard/overview");
            return axum::response::Redirect::temporary(&target).into_response();
        }
    }

    let version = env!("CARGO_PKG_VERSION");
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Operon Gateway v{version}</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;font-family:system-ui,-apple-system,sans-serif;background:#09090b;color:#f4f4f5;padding:24px}}.card{{max-width:520px;width:100%;border:1px solid #27272a;border-radius:14px;background:#111114;padding:24px;box-sizing:border-box}}.badge{{display:inline-block;font-size:12px;padding:3px 10px;border-radius:999px;background:rgba(16,185,129,.14);color:#34d399;border:1px solid rgba(16,185,129,.3);margin-bottom:12px}}h1{{margin:0 0 8px;font-size:20px}}p{{margin:0 0 16px;color:#a1a1aa;font-size:14px;line-height:1.5}}.cmd{{display:flex;justify-content:space-between;align-items:center;background:#18181b;border:1px solid #27272a;border-radius:8px;padding:10px 12px;margin-bottom:10px;font-family:ui-monospace,monospace;font-size:13px}}small{{color:#71717a;font-size:12px}}.links{{margin-top:16px;display:flex;gap:14px;font-size:13px}}a{{color:#60a5fa;text-decoration:none}}a:hover{{text-decoration:underline}}</style></head><body><main class="card"><span class="badge">Gateway Online · v{version}</span><h1>Operon Local API Gateway (:8765)</h1><p>This port hosts the background API engine. To open the visual interface, run one of these commands in your terminal:</p><div class="cmd"><code>opn web</code><small>Open Web Console (:5320)</small></div><div class="cmd"><code>opn desk</code><small>Open Desktop App</small></div><div class="links"><a href="/swagger-ui/">API Docs (Swagger)</a><a href="/api/v1/health">Health JSON</a></div></main></body></html>"#
    );
    axum::response::Html(html).into_response()
}

pub fn create_router(state: crate::AppState) -> Router {
    let v1_router = Router::new()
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
        .route(
            "/browsers/settings",
            get(get_settings).put(update_settings).patch(patch_settings),
        )
        // Access Tokens — revocable Bearer keys stored as SHA-256 hashes in SQLite
        .route(
            "/access-tokens",
            get(list_access_tokens).post(create_access_token),
        )
        .route("/access-tokens/{id}/revoke", post(revoke_access_token))
        .route("/access-tokens/{id}", delete(delete_access_token))
        // Secret Store — local AES-256-GCM store
        .route("/secrets", get(get_secrets))
        .route(
            "/secrets/credentials",
            get(list_credentials).post(set_secret),
        )
        .route("/secrets/credentials/{name}", delete(delete_secret))
        .route("/browsers", get(get_browsers).post(create_browser))
        .route("/browsers/presets", get(list_browser_presets))
        .route("/browsers/trash", get(list_trashed_browsers))
        .route(
            "/browsers/activity",
            get(list_workspace_browser_activity).delete(clear_workspace_browser_activity),
        )
        .route(
            "/browsers/activity/batch/delete",
            post(batch_delete_browser_activity),
        )
        .route("/browsers/auto-detect", post(auto_detect_browsers))
        .route("/browsers/proxy/probe", post(probe_browser_proxy))
        .route("/browsers/batch", post(batch_create_browsers))
        .route("/browsers/batch/delete", post(batch_delete_browsers))
        .route("/browsers/batch/patch", post(batch_patch_browsers))
        .route(
            "/browsers/sessions",
            get(list_browser_sessions).delete(kill_browsers),
        )
        .route("/browsers/live-check/presets", get(list_live_check_presets))
        .route(
            "/browsers/batch/live-check",
            post(batch_live_check_browsers),
        )
        .route("/browsers/{id}/live-check", post(live_check_browser))
        .route("/browsers/grid/tile", post(tile_browser_windows))
        .route("/browsers/sync", get(get_browser_sync_status))
        .route("/browsers/sync/start", post(start_browser_sync))
        .route("/browsers/sync/stop", post(stop_browser_sync))
        .route("/browsers/batch/navigate", post(batch_navigate_browsers))
        .route(
            "/browsers/{id}/tabs",
            get(list_browser_tabs).post(operate_browser_tab),
        )
        .route(
            "/browsers/{id}/tabs/{target_id}/activate",
            post(activate_browser_tab),
        )
        .route("/browsers/{id}/tabs/{target_id}", delete(close_browser_tab))
        .route("/browsers/{id}/screenshot", get(capture_browser_screenshot))
        .route("/browsers/{id}/storage/clear", post(clear_browser_storage))
        .route("/browsers/{id}/evaluate", post(evaluate_browser_js))
        .route(
            "/browsers/{id}",
            get(get_browser_detail)
                .put(update_browser)
                .patch(patch_browser)
                .delete(delete_browser),
        )
        .route(
            "/browsers/{id}/activity",
            get(list_browser_activity).delete(clear_browser_activity),
        )
        .route("/browsers/{id}/restore", post(restore_browser))
        .route("/browsers/{id}/clone", post(clone_browser))
        .route("/browsers/{id}/move", post(move_browser))
        .route("/browsers/{id}/unbind", post(unbind_browser))
        .route(
            "/browsers/{id}/session",
            post(start_browser).delete(stop_browser),
        )
        .route("/browsers/{id}/focus", post(focus_browser))
        .route("/browsers/{id}/start", post(start_browser))
        .route("/browsers/{id}/inspect", post(inspect_browser_stealth))
        .route("/browsers/import-zip", post(import_browser_bundle))
        .route("/browsers/{id}/export-zip", get(export_browser_bundle))
        .route("/browsers/{id}/cookies", get(export_browser_cookies))
        .route(
            "/browsers/{id}/cookies/import",
            post(import_browser_cookies),
        )
        .route("/browsers/{id}/set-default", post(set_default_browser))
        .route(
            "/browsers/{id}/extensions",
            post(sideload_extension).put(update_browser_extensions),
        )
        .route("/browsers/import-csv", post(import_csv))
        .route("/proxies", get(list_proxies).post(create_proxy))
        .route("/proxies/batch-import", post(batch_import_proxies))
        .route("/proxies/{id}", patch(patch_proxy).delete(delete_proxy))
        .route("/proxies/{id}/probe", post(probe_pool_proxy))
        .route("/browsers/drivers", get(list_drivers))
        .route("/browsers/drivers/schema", get(get_driver_schema))
        .route("/browsers/drivers/{version}/install", post(install_driver))
        .route(
            "/browsers/drivers/{version}/cancel",
            post(cancel_driver_download),
        )
        .route("/browsers/drivers/{version}/use", post(use_driver))
        .route("/browsers/drivers/{version}", delete(delete_driver))
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/bulk", post(bulk_update_tasks))
        .route("/tasks/batch/delete", post(batch_delete_tasks))
        .route("/tasks/{id}", patch(patch_task).delete(delete_task))
        .route(
            "/chat/workspace",
            get(get_chat_workspace).put(update_chat_workspace),
        )
        .route("/chat/threads", post(create_chat_thread))
        .route(
            "/chat/threads/{id}",
            get(get_chat_thread_state)
                .put(save_chat_thread_state)
                .delete(delete_chat_thread),
        )
        .route("/chat/threads/{id}/checkpoints", post(add_chat_checkpoint))
        .route("/chat/recall", get(recall_chat_threads))
        .route("/skills", get(list_skills).post(save_skill))
        .route(
            "/skills/{id}",
            get(get_skill).put(update_skill).delete(delete_skill),
        )
        .route(
            "/memory",
            get(list_workspace_memories).post(create_workspace_memory),
        )
        .route(
            "/memory/{id}",
            put(update_workspace_memory).delete(delete_workspace_memory),
        )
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
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::api::middleware::require_gateway_auth,
        ))
        .route(
            "/terminal/ws",
            get(terminal_ws).route_layer(axum::middleware::from_fn(reject_disallowed_ws_origin)),
        );

    let cors = CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(
            |origin: &axum::http::HeaderValue, _parts: &axum::http::request::Parts| {
                origin.to_str().is_ok_and(is_allowed_cors_origin)
            },
        ))
        .allow_methods(Any)
        .allow_headers(Any)
        .allow_private_network(true);

    Router::new()
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .route("/", get(root_handler))
        .nest("/api/v1", v1_router.clone())
        .nest("/api", v1_router)
        .with_state(state)
        .layer(cors)
}

pub(crate) fn is_allowed_cors_origin(origin: &str) -> bool {
    let s = origin.trim_end_matches('/');
    if s.starts_with("chrome-extension://")
        || s.starts_with("moz-extension://")
        || s.starts_with("tauri://")
    {
        return true;
    }

    fn extract_host(rest: &str) -> &str {
        rest.split(':').next().unwrap_or(rest)
    }

    if let Some(rest) = s.strip_prefix("http://") {
        let host = extract_host(rest);
        return matches!(
            host,
            "localhost" | "127.0.0.1" | "tauri.localhost" | "asset.localhost"
        );
    }

    if let Some(rest) = s.strip_prefix("https://") {
        let host = extract_host(rest);
        return matches!(
            host,
            "localhost" | "127.0.0.1" | "tauri.localhost" | "asset.localhost"
        );
    }

    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppState;
    use crate::infrastructure::db::OperonDbPool;
    use std::sync::Arc;
    use tokio::sync::broadcast;

    fn create_test_state() -> AppState {
        let (tx, _) = broadcast::channel(10);
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(crate::config::AppConfig::load());
        AppState {
            db,
            config,
            tx,
            gateway_token: None,
        }
    }

    #[tokio::test]
    async fn test_loopback_bearer_auth_enforced_when_token_configured() {
        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let mut state = create_test_state();
        state.gateway_token = Some("ephemeral-test-token-123".to_string());
        let app = create_router(state);

        // /api/v1/health stays accessible for liveness checks
        let health_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/health")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await;
        assert_eq!(health_res.unwrap().status(), StatusCode::OK);

        // API caller on `/` receives JSON; browser caller (`Accept: text/html`) receives HTML welcome
        let api_root = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header("Accept", "application/json")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(api_root.status(), StatusCode::OK);
        let api_ct = api_root
            .headers()
            .get(axum::http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        assert!(api_ct.contains("application/json"));

        let html_root = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header("Accept", "text/html")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert!(
            html_root.status() == StatusCode::OK
                || html_root.status() == StatusCode::TEMPORARY_REDIRECT
        );

        // Protected route without token -> 401
        let unauth_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/browsers")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(unauth_res.status(), StatusCode::UNAUTHORIZED);

        // Protected route with wrong token -> 401
        let bad_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/system/workspaces")
                    .method("POST")
                    .header("Authorization", "Bearer wrong-token")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_res.status(), StatusCode::UNAUTHORIZED);

        // Protected route with valid bearer token -> 200
        let auth_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/browsers")
                    .header("Authorization", "Bearer ephemeral-test-token-123")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(auth_res.status(), StatusCode::OK);

        // SSE query token is rejected -> 401 (must use Authorization: Bearer)
        let sse_query_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/events?token=ephemeral-test-token-123")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sse_query_res.status(), StatusCode::UNAUTHORIZED);

        // SSE with Bearer header -> 200
        let sse_res = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/events")
                    .header("Authorization", "Bearer ephemeral-test-token-123")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sse_res.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_root_service_info() {
        let state = create_test_state();
        let app = create_router(state);

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let res_root = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res_root.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn test_cors_origins() {
        let state = create_test_state();
        let app = create_router(state);

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let valid_origins = [
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
            "http://asset.localhost",
            "http://localhost:5173",
            "http://127.0.0.1:8765",
            "chrome-extension://abcdefghijklmnop",
        ];

        for origin in valid_origins {
            let req = Request::builder()
                .method("OPTIONS")
                .uri("/api/v1/health")
                .header("Origin", origin)
                .header("Access-Control-Request-Method", "GET")
                .body(axum::body::Body::empty())
                .unwrap();

            let res = app.clone().oneshot(req).await.unwrap();
            assert_eq!(
                res.status(),
                StatusCode::OK,
                "Failed for origin: {}",
                origin
            );
            let allow_origin = res.headers().get("access-control-allow-origin");
            assert!(
                allow_origin.is_some(),
                "CORS header missing for origin: {}",
                origin
            );
        }

        for remote_origin in [
            "https://operon.tuquet.com",
            "https://id.tuquet.com",
            "https://tuquet.com",
            "https://operon.github.io",
        ] {
            let req = Request::builder()
                .method("OPTIONS")
                .uri("/api/v1/health")
                .header("Origin", remote_origin)
                .header("Access-Control-Request-Method", "GET")
                .body(axum::body::Body::empty())
                .unwrap();
            let res = app.clone().oneshot(req).await.unwrap();
            assert!(
                res.headers().get("access-control-allow-origin").is_none(),
                "Remote origin '{}' must not receive CORS access to local gateway",
                remote_origin
            );
        }
    }

    #[test]
    fn test_openapi_spec_generation() {
        let openapi = ApiDoc::openapi();
        let json_str = openapi
            .to_pretty_json()
            .expect("OpenAPI spec serialization failed");
        assert!(json_str.contains("CLI & Core Gateway API"));
        assert!(json_str.contains("/api/v1/system/ci-logs"));
        assert!(json_str.contains("/api/v1/system/monitors"));
        assert!(json_str.contains("/api/v1/system/processes"));
        assert!(json_str.contains("/api/v1/browsers"));
        assert!(json_str.contains("/api/v1/tasks"));

        let spec_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
        if std::env::var("OPERON_UPDATE_OPENAPI").ok().as_deref() == Some("1") {
            std::fs::write(&spec_path, &json_str)
                .expect("Failed to update crates/cli/openapi.json");
        } else {
            let committed = std::fs::read_to_string(&spec_path)
                .expect("crates/cli/openapi.json missing; run with OPERON_UPDATE_OPENAPI=1");
            assert_eq!(
                committed.replace("\r\n", "\n"),
                json_str.replace("\r\n", "\n"),
                "crates/cli/openapi.json is out of sync with ApiDoc; run `OPERON_UPDATE_OPENAPI=1 cargo test -p operon --lib test_openapi_spec_generation` (or `opn gateway export-openapi`)"
            );
        }
    }

    #[tokio::test]
    async fn test_tasks_and_browsers_sqlite_fk_roundtrip() {
        let state = create_test_state();
        let app = create_router(state);

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        // 1. Create browser profile
        let create_browser_req = Request::builder()
            .method("POST")
            .uri("/api/v1/browsers")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({ "id": "prf_task_link", "name": "Linked Browser" }).to_string(),
            ))
            .unwrap();
        let res = app.clone().oneshot(create_browser_req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        // 2. Reject task referencing unknown browser
        let bad_task_req = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({ "title": "Bad", "browserId": "prf_nope" }).to_string(),
            ))
            .unwrap();
        let res_bad = app.clone().oneshot(bad_task_req).await.unwrap();
        assert_eq!(res_bad.status(), StatusCode::NOT_FOUND);

        // 3. Create task linked to browser and verify joined browserName
        let create_task_req = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({
                    "id": "TASK-DB-1",
                    "title": "Sync cookies",
                    "browserId": "prf_task_link"
                })
                .to_string(),
            ))
            .unwrap();
        let res_task = app.clone().oneshot(create_task_req).await.unwrap();
        assert_eq!(res_task.status(), StatusCode::OK);
        let body_bytes = axum::body::to_bytes(res_task.into_body(), usize::MAX)
            .await
            .unwrap();
        let created: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
        assert_eq!(created["browserId"], "prf_task_link");
        assert_eq!(created["browserName"], "Linked Browser");

        // 4. Create ws_other and reject cross-workspace task link (409 Conflict)
        let create_ws_req = Request::builder()
            .method("POST")
            .uri("/api/v1/system/workspaces")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({ "id": "ws_other", "name": "Other Workspace", "slug": "ws-other" })
                    .to_string(),
            ))
            .unwrap();
        let res_ws = app.clone().oneshot(create_ws_req).await.unwrap();
        assert_eq!(res_ws.status(), StatusCode::OK);

        let cross_ws_req = Request::builder()
            .method("POST")
            .uri("/api/v1/tasks")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({
                    "title": "Cross-workspace leak",
                    "workspaceId": "ws_other",
                    "browserId": "prf_task_link"
                })
                .to_string(),
            ))
            .unwrap();
        let res_cross = app.clone().oneshot(cross_ws_req).await.unwrap();
        assert_eq!(res_cross.status(), StatusCode::CONFLICT);

        // 5. Move browser to ws_other -> task in old workspace is unlinked (browserId = null)
        let move_req = Request::builder()
            .method("POST")
            .uri("/api/v1/browsers/prf_task_link/move")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({ "targetWorkspaceId": "ws_other" }).to_string(),
            ))
            .unwrap();
        let res_move = app.clone().oneshot(move_req).await.unwrap();
        assert_eq!(res_move.status(), StatusCode::OK);

        let after_move_req = Request::builder()
            .method("GET")
            .uri("/api/v1/tasks")
            .body(axum::body::Body::empty())
            .unwrap();
        let res_after_move = app.clone().oneshot(after_move_req).await.unwrap();
        let move_bytes = axum::body::to_bytes(res_after_move.into_body(), usize::MAX)
            .await
            .unwrap();
        let moved_list: Vec<serde_json::Value> = serde_json::from_slice(&move_bytes).unwrap();
        assert_eq!(moved_list.len(), 1);
        assert!(moved_list[0]["browserId"].is_null());

        // 6. Re-link in ws_other via PATCH then delete browser -> ON DELETE SET NULL
        let patch_req = Request::builder()
            .method("PATCH")
            .uri("/api/v1/tasks/TASK-DB-1")
            .header("Content-Type", "application/json")
            .body(axum::body::Body::from(
                serde_json::json!({ "browserId": "prf_task_link" }).to_string(),
            ))
            .unwrap();
        let res_patch_cross = app.clone().oneshot(patch_req).await.unwrap();
        assert_eq!(res_patch_cross.status(), StatusCode::CONFLICT);

        let del_browser_req = Request::builder()
            .method("DELETE")
            .uri("/api/v1/browsers/prf_task_link")
            .body(axum::body::Body::empty())
            .unwrap();
        let res_del = app.clone().oneshot(del_browser_req).await.unwrap();
        assert_eq!(res_del.status(), StatusCode::OK);

        let list_tasks_req = Request::builder()
            .method("GET")
            .uri("/api/v1/tasks")
            .body(axum::body::Body::empty())
            .unwrap();
        let res_list = app.oneshot(list_tasks_req).await.unwrap();
        assert_eq!(res_list.status(), StatusCode::OK);
        let list_bytes = axum::body::to_bytes(res_list.into_body(), usize::MAX)
            .await
            .unwrap();
        let list: Vec<serde_json::Value> = serde_json::from_slice(&list_bytes).unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0]["browserId"].is_null());
        assert!(list[0]["browserName"].is_null());
    }

    #[tokio::test]
    async fn test_get_ci_logs_endpoint_returns_json() {
        let state = create_test_state();
        let app = create_router(state);

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let req = Request::builder()
            .method("GET")
            .uri("/api/v1/system/ci-logs")
            .body(axum::body::Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert!(payload["cache"].is_object());
        assert!(payload["files"].is_array());
        assert!(payload["runnerAvailable"].is_boolean());
        assert!(payload["runningSuites"].is_array());
    }

    #[tokio::test]
    async fn test_post_ci_run_rejects_invalid_suite() {
        let state = create_test_state();
        let app = create_router(state);

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/system/ci-run")
            .header("content-type", "application/json")
            .body(axum::body::Body::from(r#"{"suite":"invalid"}"#))
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn cors_origin_allows_local_and_rejects_remote_domains() {
        assert!(is_allowed_cors_origin("http://localhost:5320"));
        assert!(is_allowed_cors_origin("http://127.0.0.1:8765"));
        assert!(is_allowed_cors_origin("http://tauri.localhost"));
        assert!(is_allowed_cors_origin("https://tauri.localhost"));
        assert!(is_allowed_cors_origin("chrome-extension://abcdef"));
        assert!(is_allowed_cors_origin("tauri://localhost"));

        assert!(!is_allowed_cors_origin("https://operon.tuquet.com"));
        assert!(!is_allowed_cors_origin("https://tuquet.com"));
        assert!(!is_allowed_cors_origin("https://operon.github.io"));
        assert!(!is_allowed_cors_origin("http://tuquet.com"));
        assert!(!is_allowed_cors_origin("http://operon.tuquet.com"));
        assert!(!is_allowed_cors_origin("http://operon.github.io"));
        assert!(!is_allowed_cors_origin("https://evil-tuquet.com"));
    }

    #[tokio::test]
    async fn test_get_system_monitors_returns_valid_json() {
        let state = create_test_state();
        let app = create_router(state);

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        let req = Request::builder()
            .method("GET")
            .uri("/api/v1/system/monitors")
            .body(axum::body::Body::empty())
            .unwrap();
        let res = app.oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
            .await
            .unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(payload["monitors"].is_array());
    }

    #[tokio::test]
    async fn test_sqlite_profile_notifications_and_chat_roundtrip() {
        let state = create_test_state();
        let app = create_router(state.clone());

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        // 1. Operator Profile persists in SQLite system_settings
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/system/profile")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"fullName":"Alice Ops","introduction":"Lead"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);

        let profile_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/system/profile")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let p_bytes = axum::body::to_bytes(profile_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let p_json: serde_json::Value = serde_json::from_slice(&p_bytes).unwrap();
        assert_eq!(p_json["fullName"], "Alice Ops");
        assert_eq!(p_json["introduction"], "Lead");

        // 2. Notifications + DND persist in SQLite
        let n_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/system/notifications")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"id":"n1","title":"Run Done","message":"ok","severity":"success","isRead":false,"date":"10:00"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(n_res.status(), StatusCode::OK);

        let dnd_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/system/notifications/dnd")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"doNotDisturb":true}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(dnd_res.status(), StatusCode::OK);

        let list_n = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/system/notifications")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let n_bytes = axum::body::to_bytes(list_n.into_body(), 1024 * 64)
            .await
            .unwrap();
        let n_json: serde_json::Value = serde_json::from_slice(&n_bytes).unwrap();
        assert_eq!(n_json["doNotDisturb"], true);
        assert_eq!(n_json["items"][0]["id"], "n1");

        // 3. Chat threads + messages + checkpoints persist and cascade delete in SQLite
        let c_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/chat/threads/thread_abc")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"title":"Inspect Ops","state":{"messages":[{"id":"m1","role":"user","parts":[{"type":"text","content":"hello"}]}]}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(c_res.status(), StatusCode::OK);

        let ckpt_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/chat/threads/thread_abc/checkpoints")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"entry":{"id":"ckpt_1","label":"Snap 1","messageCount":1,"messages":[],"timestamp":"2026-12-09T00:00:00Z"}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ckpt_res.status(), StatusCode::OK);

        let ws_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/chat/workspace")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let ws_bytes = axum::body::to_bytes(ws_res.into_body(), 1024 * 64)
            .await
            .unwrap();
        let ws_json: serde_json::Value = serde_json::from_slice(&ws_bytes).unwrap();
        assert_eq!(ws_json["threads"][0]["id"], "thread_abc");
        assert_eq!(ws_json["threads"][0]["messageCount"], 1);
        assert_eq!(
            ws_json["checkpointsByThread"]["thread_abc"][0]["id"],
            "ckpt_1"
        );

        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/v1/chat/threads/thread_abc")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);

        let get_deleted = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/chat/threads/thread_abc")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let d_bytes = axum::body::to_bytes(get_deleted.into_body(), 1024 * 64)
            .await
            .unwrap();
        let d_json: serde_json::Value = serde_json::from_slice(&d_bytes).unwrap();
        assert!(d_json["state"].is_null());

        // 4. Corrupted browsers_settings JSON must fail instead of overwriting saved SQLite row
        state
            .db
            .write(|db| {
                db.raw_conn().execute(
                    "INSERT INTO system_settings (key, value) VALUES ('browsers_settings', '{corrupted')
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [],
                )?;
                assert!(db.settings().get_settings().is_err());
                let raw: String = db.raw_conn().query_row(
                    "SELECT value FROM system_settings WHERE key = 'browsers_settings'",
                    [],
                    |r| r.get(0),
                )?;
                assert_eq!(raw, "{corrupted");
                Ok(())
            })
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn test_skills_memory_and_chat_recall_roundtrip() {
        let mut state = create_test_state();
        let tmp_dir = std::env::temp_dir().join(format!("opn-api-skill-{}", uuid::Uuid::new_v4()));
        let mut cfg = (*state.config).clone();
        cfg.data_dir = tmp_dir.to_string_lossy().to_string();
        state.config = std::sync::Arc::new(cfg);

        let app = create_router(state.clone());

        use axum::http::{Request, StatusCode};
        use tower::ServiceExt;

        // 1. Invalid slug is rejected (400)
        let bad_skill = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/skills")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"workspaceId":"ws_default","slug":"../escape","name":"Bad","body":"x"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_skill.status(), StatusCode::BAD_REQUEST);

        // 2. Save skill -> creates SKILL.md on disk + FTS5 searchable + refines version 1 -> 2
        let create_skill = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/skills")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "workspaceId": "ws_default",
                            "slug": "proxy-audit",
                            "name": "Proxy Audit",
                            "description": "Check SOCKS5 IP before launch",
                            "triggers": ["proxy", "audit"],
                            "body": "## Steps\n1. Probe proxy-eu-04"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_skill.status(), StatusCode::OK);
        let s_bytes = axum::body::to_bytes(create_skill.into_body(), 1024 * 64)
            .await
            .unwrap();
        let s_json: serde_json::Value = serde_json::from_slice(&s_bytes).unwrap();
        assert_eq!(s_json["version"], 1);
        let skill_id = s_json["id"].as_str().unwrap().to_string();
        assert!(std::path::Path::new(s_json["filePath"].as_str().unwrap()).exists());

        let refine_skill = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri(format!("/api/v1/skills/{skill_id}"))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "body": "## Steps\n1. Probe proxy-eu-04\n2. Enable fail-closed"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(refine_skill.status(), StatusCode::OK);
        let r_bytes = axum::body::to_bytes(refine_skill.into_body(), 1024 * 64)
            .await
            .unwrap();
        let r_json: serde_json::Value = serde_json::from_slice(&r_bytes).unwrap();
        assert_eq!(r_json["version"], 2);

        let search_skills = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/skills?workspaceId=ws_default&q=fail-closed")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let ls_bytes = axum::body::to_bytes(search_skills.into_body(), 1024 * 64)
            .await
            .unwrap();
        let ls_json: serde_json::Value = serde_json::from_slice(&ls_bytes).unwrap();
        assert_eq!(ls_json["skills"].as_array().unwrap().len(), 1);
        assert!(ls_json["skills"][0].get("body").is_none());

        let load_skill = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/v1/skills/{skill_id}?trackUsage=true"))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let loaded_bytes = axum::body::to_bytes(load_skill.into_body(), 1024 * 64)
            .await
            .unwrap();
        let loaded_json: serde_json::Value = serde_json::from_slice(&loaded_bytes).unwrap();
        assert_eq!(loaded_json["usageCount"], 1);
        assert!(
            loaded_json["body"]
                .as_str()
                .unwrap()
                .contains("fail-closed")
        );

        // 3. FTS5 cross-session chat recall matches body text even when title omits it
        let save_chat = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/chat/threads/thread_recall_1")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"workspaceId":"ws_default","title":"Morning Check","state":{"messages":[{"id":"m1","role":"user","parts":[{"type":"text","content":"Verify proxy-eu-04 latency and stealth settings"}]}]}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(save_chat.status(), StatusCode::OK);

        let recall = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/chat/recall?workspaceId=ws_default&q=proxy-eu-04")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(recall.status(), StatusCode::OK);
        let rc_bytes = axum::body::to_bytes(recall.into_body(), 1024 * 64)
            .await
            .unwrap();
        let rc_json: serde_json::Value = serde_json::from_slice(&rc_bytes).unwrap();
        assert_eq!(rc_json["matches"].as_array().unwrap().len(), 1);
        assert_eq!(rc_json["matches"][0]["threadId"], "thread_recall_1");

        // 4. Bounded workspace memory enforces 8000 char ceiling with 409 Conflict
        let big_note = "a".repeat(7900);
        let m1 = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/memory")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "workspaceId": "ws_default",
                            "category": "rule",
                            "content": big_note,
                            "pinned": true
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(m1.status(), StatusCode::OK);

        let overflow = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/memory")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({
                            "workspaceId": "ws_default",
                            "category": "fact",
                            "content": "b".repeat(200)
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(overflow.status(), StatusCode::CONFLICT);

        let del_skill = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/skills/{skill_id}"))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_skill.status(), StatusCode::OK);

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
