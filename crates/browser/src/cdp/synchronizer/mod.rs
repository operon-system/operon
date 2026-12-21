mod dispatch;

use crate::cdp::connection::CdpConnection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tokio::sync::RwLock;

use dispatch::{
    attach_leader_hooks, cleanup_leader_hooks, fetch_viewport_dimensions, run_sync_loop,
};

const DEFAULT_SYNC_GROUP_ID: &str = "default";
const ISOLATED_WORLD_NAME: &str = "operon_sync_isolated";
const SYNC_BINDING_NAME: &str = "__operonSyncEmit";
const LEADER_HOOK_SCRIPT: &str = include_str!("leader_hook.js");

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputSyncOptions {
    #[serde(default = "default_true")]
    pub mirror_mouse: bool,
    #[serde(default = "default_true")]
    pub mirror_keyboard: bool,
    #[serde(default = "default_true")]
    pub mirror_scroll: bool,
    #[serde(default)]
    pub mirror_navigation: bool,
}

fn default_true() -> bool {
    true
}

impl Default for InputSyncOptions {
    fn default() -> Self {
        Self {
            mirror_mouse: true,
            mirror_keyboard: true,
            mirror_scroll: true,
            mirror_navigation: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputSyncStateSnapshot {
    pub active: bool,
    pub master_id: Option<String>,
    pub slave_ids: Vec<String>,
    pub options: InputSyncOptions,
    pub started_at: Option<String>,
    pub tab_mode: String,
    pub multi_tab_warning: Option<String>,
}

impl Default for InputSyncStateSnapshot {
    fn default() -> Self {
        Self {
            active: false,
            master_id: None,
            slave_ids: Vec::new(),
            options: InputSyncOptions::default(),
            started_at: None,
            tab_mode: "single_tab".to_string(),
            multi_tab_warning: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct InputSyncTarget {
    pub browser_id: String,
    pub port: u16,
    pub target_id: Option<String>,
}

pub type SyncStopCallback = Arc<dyn Fn(InputSyncStateSnapshot) + Send + Sync>;

struct FollowerHandle {
    browser_id: String,
    conn: Arc<CdpConnection>,
    viewport: Arc<RwLock<(f64, f64)>>,
}

struct ActiveSyncSession {
    snapshot: InputSyncStateSnapshot,
    worker_abort: tokio::task::AbortHandle,
    leader_conn: Arc<CdpConnection>,
    new_doc_script_id: Option<String>,
    followers: Vec<FollowerHandle>,
    on_unexpected_stop: Option<SyncStopCallback>,
}

pub struct InputSyncManager {
    state: Arc<RwLock<HashMap<String, ActiveSyncSession>>>,
    lifecycle_lock: tokio::sync::Mutex<()>,
}

impl InputSyncManager {
    pub fn global() -> &'static Arc<InputSyncManager> {
        static INSTANCE: OnceLock<Arc<InputSyncManager>> = OnceLock::new();
        INSTANCE.get_or_init(|| {
            Arc::new(InputSyncManager {
                state: Arc::new(RwLock::new(HashMap::new())),
                lifecycle_lock: tokio::sync::Mutex::new(()),
            })
        })
    }

    pub async fn status(&self) -> InputSyncStateSnapshot {
        let guard = self.state.read().await;
        if let Some(active) = guard.get(DEFAULT_SYNC_GROUP_ID) {
            return active.snapshot.clone();
        }
        guard
            .values()
            .next()
            .map(|s| s.snapshot.clone())
            .unwrap_or_default()
    }

    pub async fn status_for_group(&self, group_id: &str) -> InputSyncStateSnapshot {
        let guard = self.state.read().await;
        guard
            .get(group_id)
            .map(|s| s.snapshot.clone())
            .unwrap_or_default()
    }

    pub async fn list_groups(&self) -> Vec<InputSyncStateSnapshot> {
        let guard = self.state.read().await;
        guard.values().map(|s| s.snapshot.clone()).collect()
    }

    async fn shutdown_session(sess: ActiveSyncSession) {
        sess.worker_abort.abort();
        cleanup_leader_hooks(&sess.leader_conn, sess.new_doc_script_id.as_deref()).await;
        sess.leader_conn.close();
        for f in sess.followers {
            f.conn.close();
        }
    }

    async fn stop_group_unlocked(&self, group_id: &str) -> InputSyncStateSnapshot {
        let previous = {
            let mut guard = self.state.write().await;
            guard.remove(group_id)
        };
        if let Some(sess) = previous {
            Self::shutdown_session(sess).await;
        }
        InputSyncStateSnapshot::default()
    }

    async fn stop_unlocked(&self) -> InputSyncStateSnapshot {
        let sessions = {
            let mut guard = self.state.write().await;
            guard.drain().map(|(_, v)| v).collect::<Vec<_>>()
        };
        for sess in sessions {
            Self::shutdown_session(sess).await;
        }
        InputSyncStateSnapshot::default()
    }

    pub async fn stop(&self) -> InputSyncStateSnapshot {
        let _lifecycle = self.lifecycle_lock.lock().await;
        self.stop_unlocked().await
    }

    pub async fn stop_group(&self, group_id: &str) -> InputSyncStateSnapshot {
        let _lifecycle = self.lifecycle_lock.lock().await;
        self.stop_group_unlocked(group_id).await
    }

    async fn stop_matching_groups_unlocked(
        &self,
        browser_ids: &[String],
    ) -> Vec<InputSyncStateSnapshot> {
        let matching_groups: Vec<String> = {
            let guard = self.state.read().await;
            guard
                .iter()
                .filter_map(|(gid, active)| {
                    let matches_leader = active
                        .snapshot
                        .master_id
                        .as_ref()
                        .is_some_and(|mid| browser_ids.iter().any(|id| id == mid));
                    let matches_follower = active
                        .snapshot
                        .slave_ids
                        .iter()
                        .any(|sid| browser_ids.iter().any(|id| id == sid));
                    (matches_leader || matches_follower).then(|| gid.clone())
                })
                .collect()
        };
        let mut stopped = Vec::with_capacity(matching_groups.len());
        for gid in matching_groups {
            stopped.push(self.stop_group_unlocked(&gid).await);
        }
        stopped
    }

    /// Yields (turns OFF) only sync groups involving any target session when a higher-priority operation runs.
    pub async fn stop_if_involves(&self, browser_ids: &[String]) -> Option<InputSyncStateSnapshot> {
        let _lifecycle = self.lifecycle_lock.lock().await;
        self.stop_matching_groups_unlocked(browser_ids)
            .await
            .into_iter()
            .next()
    }

    pub async fn start(
        &self,
        leader: InputSyncTarget,
        followers_spec: Vec<InputSyncTarget>,
        options: InputSyncOptions,
        started_at: String,
        on_unexpected_stop: Option<SyncStopCallback>,
    ) -> Result<InputSyncStateSnapshot, String> {
        self.start_group(
            DEFAULT_SYNC_GROUP_ID,
            leader,
            followers_spec,
            options,
            started_at,
            on_unexpected_stop,
        )
        .await
    }

    pub async fn start_group(
        &self,
        group_id: &str,
        leader: InputSyncTarget,
        followers_spec: Vec<InputSyncTarget>,
        options: InputSyncOptions,
        started_at: String,
        on_unexpected_stop: Option<SyncStopCallback>,
    ) -> Result<InputSyncStateSnapshot, String> {
        let _lifecycle = self.lifecycle_lock.lock().await;
        let clean_group = if group_id.trim().is_empty() {
            DEFAULT_SYNC_GROUP_ID
        } else {
            group_id.trim()
        };
        let _ = self.stop_group_unlocked(clean_group).await;
        let mut involved_ids = vec![leader.browser_id.clone()];
        involved_ids.extend(followers_spec.iter().map(|f| f.browser_id.clone()));
        let _ = self.stop_matching_groups_unlocked(&involved_ids).await;

        let tab_count = CdpConnection::list_tabs(leader.port)
            .await
            .map(|t| t.len())
            .unwrap_or(1);
        let multi_tab_warning = (tab_count > 1).then(|| {
            format!(
                "Leader has {tab_count} open tabs; input sync watches 1 attached tab only (close extra tabs to avoid mismatch)."
            )
        });

        let (_, leader_page_ws) =
            CdpConnection::resolve_page_ws_url(leader.port, leader.target_id.as_deref()).await?;
        let leader_conn = CdpConnection::connect(&leader_page_ws).await?;
        let new_doc_script_id = match attach_leader_hooks(&leader_conn).await {
            Ok(id) => id,
            Err(err) => {
                leader_conn.close();
                return Err(err);
            }
        };

        let mut follower_handles = Vec::new();
        let mut active_slave_ids = Vec::new();
        for f in followers_spec {
            if f.browser_id == leader.browser_id {
                continue;
            }
            if let Ok((_, ws)) = CdpConnection::resolve_page_ws_url(f.port, None).await
                && let Ok(conn) = CdpConnection::connect(&ws).await
            {
                let _ = conn
                    .send_command("Page.enable", serde_json::json!({}))
                    .await;
                let dims = fetch_viewport_dimensions(&conn).await;
                active_slave_ids.push(f.browser_id.clone());
                follower_handles.push(FollowerHandle {
                    browser_id: f.browser_id,
                    conn,
                    viewport: Arc::new(RwLock::new(dims)),
                });
            }
        }

        if follower_handles.is_empty() {
            cleanup_leader_hooks(&leader_conn, new_doc_script_id.as_deref()).await;
            leader_conn.close();
            return Err(
                "No follower sessions with active CDP page targets are running".to_string(),
            );
        }

        let snapshot = InputSyncStateSnapshot {
            active: true,
            master_id: Some(leader.browser_id),
            slave_ids: active_slave_ids,
            options: options.clone(),
            started_at: Some(started_at),
            tab_mode: "single_tab".to_string(),
            multi_tab_warning,
        };

        let events_rx = leader_conn.subscribe_events();
        let state_ref = Arc::clone(&self.state);
        let loop_group_id = clean_group.to_string();
        let worker_followers = follower_handles
            .iter()
            .map(|f| FollowerHandle {
                browser_id: f.browser_id.clone(),
                conn: Arc::clone(&f.conn),
                viewport: Arc::clone(&f.viewport),
            })
            .collect::<Vec<_>>();

        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<()>();
        let worker_handle = tokio::spawn(async move {
            let _ = ready_rx.await;
            run_sync_loop(
                loop_group_id,
                events_rx,
                options,
                worker_followers,
                state_ref,
            )
            .await;
        });

        {
            let mut guard = self.state.write().await;
            guard.insert(
                clean_group.to_string(),
                ActiveSyncSession {
                    snapshot: snapshot.clone(),
                    worker_abort: worker_handle.abort_handle(),
                    leader_conn,
                    new_doc_script_id,
                    followers: follower_handles,
                    on_unexpected_stop,
                },
            );
        }
        // Release sync loop only after insertion so immediate leader close cannot leave a zombie entry.
        let _ = ready_tx.send(());

        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::dispatch::{SyncCaptureEvent, normalized_to_pixel};
    use super::*;
    use tokio::sync::broadcast;

    #[test]
    fn normalized_ratio_maps_cleanly_to_follower_pixels() {
        assert_eq!(normalized_to_pixel(0.5, 1920.0), 960.0);
        assert_eq!(normalized_to_pixel(-0.5, 1000.0), 0.0);
        assert_eq!(normalized_to_pixel(1.5, 800.0), 800.0);
        assert_eq!(normalized_to_pixel(f64::NAN, 800.0), 0.0);
    }

    #[test]
    fn parses_mouse_wheel_and_key_capture_payloads() {
        let mouse: SyncCaptureEvent = serde_json::from_str(
            r#"{"kind":"mouse","phase":"down","rx":0.25,"ry":0.75,"button":"left"}"#,
        )
        .unwrap();
        assert!(matches!(mouse, SyncCaptureEvent::Mouse { .. }));

        let wheel: SyncCaptureEvent =
            serde_json::from_str(r#"{"kind":"wheel","rx":0.5,"ry":0.5,"deltaX":0,"deltaY":120}"#)
                .unwrap();
        assert!(matches!(wheel, SyncCaptureEvent::Wheel { .. }));

        let key: SyncCaptureEvent = serde_json::from_str(
            r#"{"kind":"key","key":"Enter","code":"Enter","text":null,"ctrlKey":false}"#,
        )
        .unwrap();
        assert!(matches!(key, SyncCaptureEvent::Key { .. }));
    }

    #[tokio::test]
    async fn sync_manager_defaults_inactive_and_stop_is_idempotent() {
        let opts = InputSyncOptions::default();
        assert!(opts.mirror_mouse);
        assert!(opts.mirror_keyboard);
        assert!(opts.mirror_scroll);
        assert!(!opts.mirror_navigation);

        let mgr = InputSyncManager {
            state: Arc::new(RwLock::new(HashMap::new())),
            lifecycle_lock: tokio::sync::Mutex::new(()),
        };
        let status = mgr.status().await;
        assert!(!status.active);
        assert_eq!(status.tab_mode, "single_tab");
        assert!(mgr.stop_if_involves(&["prf_x".to_string()]).await.is_none());
        let stopped = mgr.stop().await;
        assert!(!stopped.active);
        assert!(stopped.master_id.is_none());
    }

    #[tokio::test]
    async fn stop_if_involves_yields_active_leader_and_follower_only() {
        let mgr = InputSyncManager {
            state: Arc::new(RwLock::new(HashMap::new())),
            lifecycle_lock: tokio::sync::Mutex::new(()),
        };

        let seed_session = |mgr: &InputSyncManager, group: &str, leader: &str, follower: &str| {
            let state = Arc::clone(&mgr.state);
            let group_id = group.to_string();
            let leader_id = leader.to_string();
            let follower_id = follower.to_string();
            async move {
                let dummy_leader = CdpConnection::dummy_for_test();
                let (_tx, mut rx) = broadcast::channel::<()>(4);
                let worker = tokio::spawn(async move {
                    let _ = rx.recv().await;
                });
                let mut guard = state.write().await;
                guard.insert(
                    group_id,
                    ActiveSyncSession {
                        snapshot: InputSyncStateSnapshot {
                            active: true,
                            master_id: Some(leader_id),
                            slave_ids: vec![follower_id],
                            options: InputSyncOptions::default(),
                            started_at: Some("2026-12-14T00:00:00Z".to_string()),
                            tab_mode: "single_tab".to_string(),
                            multi_tab_warning: None,
                        },
                        worker_abort: worker.abort_handle(),
                        leader_conn: dummy_leader,
                        new_doc_script_id: Some("script_1".to_string()),
                        followers: Vec::new(),
                        on_unexpected_stop: None,
                    },
                );
            }
        };

        seed_session(&mgr, DEFAULT_SYNC_GROUP_ID, "prf_leader", "prf_follower_1").await;
        seed_session(&mgr, "group_b", "prf_b_leader", "prf_b_follower").await;
        assert!(
            mgr.stop_if_involves(&["prf_other".to_string()])
                .await
                .is_none()
        );
        assert!(mgr.status().await.active);
        assert_eq!(mgr.list_groups().await.len(), 2);

        let yielded_follower = mgr
            .stop_if_involves(&["prf_follower_1".to_string()])
            .await
            .expect("follower must yield sync");
        assert!(!yielded_follower.active);
        assert!(
            !mgr.status_for_group(DEFAULT_SYNC_GROUP_ID).await.active,
            "default group must stop"
        );
        assert!(
            mgr.status_for_group("group_b").await.active,
            "independent sync group_b must keep running"
        );

        seed_session(&mgr, DEFAULT_SYNC_GROUP_ID, "prf_leader", "prf_follower_1").await;
        let yielded_leader = mgr
            .stop_if_involves(&["prf_leader".to_string()])
            .await
            .expect("leader must yield sync");
        assert!(!yielded_leader.active);
        assert!(!mgr.status_for_group(DEFAULT_SYNC_GROUP_ID).await.active);
    }

    #[tokio::test]
    async fn run_sync_loop_invokes_unexpected_stop_callback_when_leader_closes() {
        let mgr = InputSyncManager {
            state: Arc::new(RwLock::new(HashMap::new())),
            lifecycle_lock: tokio::sync::Mutex::new(()),
        };
        let dummy_leader = CdpConnection::dummy_for_test();
        let (tx, rx) = broadcast::channel(4);
        let state_ref = Arc::clone(&mgr.state);

        let notified = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let notified_c = Arc::clone(&notified);
        let worker = tokio::spawn(async move {
            run_sync_loop(
                DEFAULT_SYNC_GROUP_ID.to_string(),
                rx,
                InputSyncOptions::default(),
                Vec::new(),
                state_ref,
            )
            .await;
        });

        {
            let mut guard = mgr.state.write().await;
            guard.insert(
                DEFAULT_SYNC_GROUP_ID.to_string(),
                ActiveSyncSession {
                    snapshot: InputSyncStateSnapshot {
                        active: true,
                        master_id: Some("prf_leader".to_string()),
                        slave_ids: vec!["prf_f1".to_string()],
                        ..Default::default()
                    },
                    worker_abort: worker.abort_handle(),
                    leader_conn: dummy_leader,
                    new_doc_script_id: None,
                    followers: Vec::new(),
                    on_unexpected_stop: Some(Arc::new(move |snap| {
                        assert!(!snap.active);
                        notified_c.store(true, std::sync::atomic::Ordering::SeqCst);
                    })),
                },
            );
        }

        drop(tx);
        let _ = worker.await;
        assert!(notified.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!mgr.status().await.active);
    }
}
