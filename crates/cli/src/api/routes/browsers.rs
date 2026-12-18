use crate::AppState;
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
use crate::api::handlers::drivers::{
    cancel_driver_download, delete_driver, get_driver_schema, install_driver, list_drivers,
    use_driver,
};
use crate::api::handlers::proxies::{
    batch_import_proxies, create_proxy, delete_proxy, list_proxies, patch_proxy, probe_pool_proxy,
};
use crate::api::handlers::settings::{get_settings, patch_settings, update_settings};
use crate::api::handlers::system::kill_browsers;
use axum::{
    Router,
    routing::{delete, get, patch, post},
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/browsers/settings",
            get(get_settings).put(update_settings).patch(patch_settings),
        )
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
}
