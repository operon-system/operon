pub mod api;
pub mod cli;
pub mod commands;
pub mod config;
pub mod constants;
pub mod core;
pub mod infrastructure;
pub mod ui;

use config::AppConfig;
use core::ports::ProfileSyncPort;
use infrastructure::db::OperonDbPool;
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub db: OperonDbPool,
    pub config: Arc<AppConfig>,
    pub tx: tokio::sync::broadcast::Sender<String>,
    pub profile_sync: Arc<dyn ProfileSyncPort>,
    pub daemon_token: Option<String>,
}
