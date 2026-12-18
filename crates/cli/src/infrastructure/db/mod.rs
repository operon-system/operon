use crate::core::error::ApiError;
use rusqlite::{Connection, OpenFlags, Result};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub mod access_tokens;
pub mod automation;
pub mod browser_activity;
pub mod browser_sessions;
pub mod browsers;
pub mod chat;
pub mod fts;
pub mod jobs;
pub mod memory;
pub mod notifications;
pub mod proxies;
pub mod quizzes;
pub mod schema;
pub mod seed;
pub mod settings;
pub mod skills;
pub mod tasks;
pub mod workspaces;

pub use access_tokens::{
    AccessTokenAuthEntry, AccessTokenRecord, SqliteAccessTokenRepository,
    compute_access_token_status, is_timestamp_expired,
};
pub use automation::{
    ActionBlockRecord, SqliteAutomationRepository, UpsertActionBlockRecord, UpsertWorkflowRecord,
    WorkflowDefinitionRecord,
};

pub use browser_sessions::{
    BrowserSessionCheckRecord, BrowserSessionRow, SessionCheckQuery,
    SqliteBrowserSessionRepository, UpsertBrowserSessionCheck,
};
pub use browsers::{
    Browser, BrowserActivityLog, BrowserListQuery, CreateBrowserRecord, FingerprintConfig,
    MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE, PatchBrowserRecord, SqliteBrowserRepository,
};
pub use chat::{
    ChatEngineSettingsRecord, ChatRecallMatch, SqliteChatRepository, StoredChatThreadSummary,
};
pub use jobs::{
    AutomationRunRecord, JobDetails, JobHistoryItem, JobInfo, LogItem, SqliteJobRepository,
};
pub use memory::{
    MAX_WORKSPACE_MEMORY_CHARS, SqliteMemoryRepository, WorkspaceMemoryListResponse,
    WorkspaceMemoryRecord,
};
pub use notifications::{SqliteNotificationRepository, StoredNotification};
pub use proxies::{
    CreateProxyRecord, PatchProxyRecord, ProxyRecord, SqliteProxyRepository, parse_bulk_proxy_lines,
};
pub use quizzes::{
    CreateQuizParams, QuizAttemptRecord, QuizAttemptResultRecord, QuizDetailRecord,
    QuizQuestionRecord, QuizResponseDetailRecord, QuizResponseInput, QuizSummaryRecord,
    SqliteQuizRepository, UpdateQuizParams, UpsertQuizQuestionInput, normalize_difficulty,
    parse_quiz_csv_questions, sanitize_question,
};
pub use seed::{SeedSummary, reset_and_seed};
pub use settings::{OperatorProfileRecord, SqliteSettingsRepository};
pub use skills::{SkillRecord, SkillSummary, SqliteSkillRepository, UpsertSkillRecord};
pub use tasks::{
    BulkUpdateTasksRecord, CreateTaskRecord, SqliteTaskRepository, TaskRecord, UpdateTaskRecord,
};
pub use workspaces::{
    ACTIVE_WORKSPACE_SETTING_KEY, CreateWorkspaceRecord, DeleteWorkspaceOutcome,
    PatchWorkspaceRecord, SqliteWorkspaceRepository, WorkspaceRecord, is_valid_workspace_slug,
    is_valid_workspace_status, normalize_workspace_slug,
};

/// Resolve canonical persistent SQLite path (`~/.operon/data/operon.sqlite` for default
/// SSOT runs, or `<data_dir>/operon.sqlite` when isolated via `--data-dir` / `DATA_DIR`).
pub fn resolve_db_path(config_data_dir: &str) -> PathBuf {
    let ssot_root = crate::config::canonical_ssot_dir();
    let default_data_dir = ssot_root.join(crate::constants::DIR_DATA);
    if Path::new(config_data_dir) == default_data_dir {
        default_data_dir.join(crate::constants::FILE_OPERON_SQLITE)
    } else {
        PathBuf::from(config_data_dir).join(crate::constants::FILE_OPERON_SQLITE)
    }
}

/// Open persistent SQLite DB at the canonical data directory.
pub fn open_persistent_db(config_data_dir: &str) -> Result<OperonDb> {
    let db_path = resolve_db_path(config_data_dir);
    OperonDb::new(&db_path)
}

/// Recover orphaned `prf_*` browser profile folders on disk that are absent from SQLite.
pub fn reconcile_orphan_browser_dirs(db: &OperonDb, data_dir: &str, browsers_rel: &str) -> usize {
    let mut scan_roots = vec![PathBuf::from(data_dir).join(browsers_rel)];
    let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
    if !scan_roots.contains(&ssot_profiles_dir) {
        scan_roots.push(ssot_profiles_dir);
    }

    let mut existing_ids = db
        .browsers()
        .list_all_browser_ids_including_trashed()
        .unwrap_or_default();
    let fallback_ws_id =
        crate::infrastructure::db::workspaces::resolve_fallback_workspace_id(db.raw_conn())
            .unwrap_or_default();
    let tx = db.raw_conn().unchecked_transaction().ok();

    let mut recovered = 0;
    for root in scan_roots {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !name.starts_with("prf_")
                || !crate::core::models::id::BrowserId::new(name).is_valid()
            {
                continue;
            }
            if !existing_ids.contains(name) {
                let fp = crate::core::browser::profile_config::generate_fingerprint_defaults(
                    name, None, None, None,
                );
                if db
                    .browsers()
                    .create_browser_record(&CreateBrowserRecord {
                        id: name,
                        workspace_id: &fallback_ws_id,
                        name,
                        fingerprint_config: Some(&fp),
                        ..Default::default()
                    })
                    .is_ok()
                {
                    existing_ids.insert(name.to_string());
                    recovered += 1;
                }
            }
        }
    }
    if let Some(tx) = tx {
        let _ = tx.commit();
    }
    recovered
}

pub struct OperonDb {
    conn: Connection,
}

impl OperonDb {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path_ref = path.as_ref();
        if let Some(parent) = path_ref.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(path_ref)?;
        schema::init_db(&conn)?;
        Ok(Self { conn })
    }

    pub fn open_readonly<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path.as_ref(),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
        )?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Ok(Self { conn })
    }

    pub fn new_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        schema::init_db(&conn)?;
        Ok(Self { conn })
    }

    pub fn raw_conn(&self) -> &Connection {
        &self.conn
    }

    // --- Sub-Repositories ---

    pub fn jobs(&self) -> SqliteJobRepository<'_> {
        SqliteJobRepository::new(&self.conn)
    }

    pub fn automation(&self) -> SqliteAutomationRepository<'_> {
        SqliteAutomationRepository::new(&self.conn)
    }

    pub fn browsers(&self) -> SqliteBrowserRepository<'_> {
        SqliteBrowserRepository::new(&self.conn)
    }

    pub fn settings(&self) -> SqliteSettingsRepository<'_> {
        SqliteSettingsRepository::new(&self.conn)
    }

    pub fn browser_sessions(&self) -> SqliteBrowserSessionRepository<'_> {
        SqliteBrowserSessionRepository::new(&self.conn)
    }

    pub fn tasks(&self) -> SqliteTaskRepository<'_> {
        SqliteTaskRepository::new(&self.conn)
    }

    pub fn proxies(&self) -> SqliteProxyRepository<'_> {
        SqliteProxyRepository::new(&self.conn)
    }

    pub fn workspaces(&self) -> SqliteWorkspaceRepository<'_> {
        SqliteWorkspaceRepository::new(&self.conn)
    }

    pub fn access_tokens(&self) -> SqliteAccessTokenRepository<'_> {
        SqliteAccessTokenRepository::new(&self.conn)
    }

    pub fn notifications(&self) -> SqliteNotificationRepository<'_> {
        SqliteNotificationRepository::new(&self.conn)
    }

    pub fn chat(&self) -> SqliteChatRepository<'_> {
        SqliteChatRepository::new(&self.conn)
    }

    pub fn skills(&self) -> SqliteSkillRepository<'_> {
        SqliteSkillRepository::new(&self.conn)
    }

    pub fn memory(&self) -> SqliteMemoryRepository<'_> {
        SqliteMemoryRepository::new(&self.conn)
    }

    pub fn quizzes(&self) -> SqliteQuizRepository<'_> {
        SqliteQuizRepository::new(&self.conn)
    }
}

/// Non-blocking SQLite WAL pool: serializes writes through one writer connection
/// while spreading concurrent reads across multiple read-only WAL connections on
/// Tokio's blocking thread pool (`spawn_blocking`).
#[derive(Clone)]
pub struct OperonDbPool {
    writer: Arc<Mutex<OperonDb>>,
    readers: Arc<Vec<Mutex<OperonDb>>>,
    next_reader: Arc<AtomicUsize>,
}

impl OperonDbPool {
    const READ_POOL_SIZE: usize = 4;

    pub fn from_in_memory(db: OperonDb) -> Self {
        Self {
            writer: Arc::new(Mutex::new(db)),
            readers: Arc::new(Vec::new()),
            next_reader: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn new_in_memory() -> Result<Self> {
        Ok(Self::from_in_memory(OperonDb::new_in_memory()?))
    }

    pub fn open_persistent(config_data_dir: &str) -> Result<Self> {
        let db_path = resolve_db_path(config_data_dir);
        let writer = OperonDb::new(&db_path)?;
        let mut readers = Vec::with_capacity(Self::READ_POOL_SIZE);
        for _ in 0..Self::READ_POOL_SIZE {
            readers.push(Mutex::new(OperonDb::open_readonly(&db_path)?));
        }
        Ok(Self {
            writer: Arc::new(Mutex::new(writer)),
            readers: Arc::new(readers),
            next_reader: Arc::new(AtomicUsize::new(0)),
        })
    }

    pub async fn read<T, F>(&self, f: F) -> std::result::Result<T, ApiError>
    where
        F: FnOnce(&OperonDb) -> std::result::Result<T, ApiError> + Send + 'static,
        T: Send + 'static,
    {
        if self.readers.is_empty() {
            let writer = self.writer.clone();
            return tokio::task::spawn_blocking(move || {
                let db = writer
                    .lock()
                    .map_err(|_| ApiError::Internal("SQLite lock poisoned".to_string()))?;
                f(&db)
            })
            .await
            .map_err(|e| ApiError::Internal(format!("DB blocking read task failed: {e}")))?;
        }

        let readers = self.readers.clone();
        let start = self.next_reader.fetch_add(1, Ordering::Relaxed) % readers.len();
        tokio::task::spawn_blocking(move || {
            let n = readers.len();
            for offset in 0..n {
                let slot = (start + offset) % n;
                if let Ok(db) = readers[slot].try_lock() {
                    return f(&db);
                }
            }
            let db = readers[start]
                .lock()
                .map_err(|_| ApiError::Internal("SQLite reader lock poisoned".to_string()))?;
            f(&db)
        })
        .await
        .map_err(|e| ApiError::Internal(format!("DB blocking read task failed: {e}")))?
    }

    pub async fn write<T, F>(&self, f: F) -> std::result::Result<T, ApiError>
    where
        F: FnOnce(&OperonDb) -> std::result::Result<T, ApiError> + Send + 'static,
        T: Send + 'static,
    {
        let writer = self.writer.clone();
        tokio::task::spawn_blocking(move || {
            let db = writer
                .lock()
                .map_err(|_| ApiError::Internal("SQLite writer lock poisoned".to_string()))?;
            f(&db)
        })
        .await
        .map_err(|e| ApiError::Internal(format!("DB blocking write task failed: {e}")))?
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_persistent_db_survives_reopen_and_reconciles_orphans() {
        let tmp = std::env::temp_dir().join(format!("opn-db-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(tmp.join("browsers/prf_abc123def456")).unwrap();
        std::fs::create_dir_all(tmp.join("browsers/not_a_prf_dir")).unwrap();

        let data_dir = tmp.to_string_lossy().to_string();
        {
            let db = open_persistent_db(&data_dir).unwrap();
            assert_eq!(reconcile_orphan_browser_dirs(&db, &data_dir, "browsers"), 1);
            assert_eq!(reconcile_orphan_browser_dirs(&db, &data_dir, "browsers"), 0);
            db.browsers()
                .create_browser("prf_manual999", "Manual Profile", None, None, None, None)
                .unwrap();
        }

        // Reopen DB (simulating gateway restart / opn update) and confirm both profiles persist
        let reopened = open_persistent_db(&data_dir).unwrap();
        let list = reopened
            .browsers()
            .list_browsers(None, None, None, None)
            .unwrap();
        let ids: Vec<&str> = list.iter().map(|b| b.id.as_str()).collect();
        assert!(ids.contains(&"prf_abc123def456"));
        assert!(ids.contains(&"prf_manual999"));
        assert!(!ids.contains(&"not_a_prf_dir"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn test_wal_pool_concurrent_read_write() {
        let tmp = std::env::temp_dir().join(format!("opn-pool-test-{}", uuid::Uuid::new_v4()));
        let data_dir = tmp.to_string_lossy().to_string();
        let pool = OperonDbPool::open_persistent(&data_dir).unwrap();

        pool.write(|db| {
            db.browsers()
                .create_browser("prf_pool_1", "Pool Browser", None, None, None, None)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await
        .unwrap();

        let (r1, r2, r3, r4) = tokio::join!(
            pool.read(|db| {
                db.browsers()
                    .list_browsers(None, None, None, None)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))
            }),
            pool.read(|db| {
                db.browsers()
                    .list_browsers(None, None, None, None)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))
            }),
            pool.read(|db| {
                db.browsers()
                    .list_browsers(None, None, None, None)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))
            }),
            pool.read(|db| {
                db.browsers()
                    .list_browsers(None, None, None, None)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))
            }),
        );
        assert_eq!(r1.unwrap().len(), 1);
        assert_eq!(r2.unwrap().len(), 1);
        assert_eq!(r3.unwrap().len(), 1);
        assert_eq!(r4.unwrap().len(), 1);

        drop(pool);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
