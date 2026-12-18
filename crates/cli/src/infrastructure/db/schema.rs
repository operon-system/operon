use rusqlite::{Connection, Result};

pub fn init_db(conn: &Connection) -> Result<()> {
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "busy_timeout", 5000)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;

    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS jobs (
            id TEXT PRIMARY KEY,
            browser_id TEXT REFERENCES browsers(id) ON DELETE SET NULL,
            task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL,
            name TEXT NOT NULL,
            data TEXT NOT NULL, -- JSON
            options TEXT, -- JSON
            status TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            job_id TEXT NOT NULL,
            type TEXT NOT NULL,
            message TEXT NOT NULL,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            FOREIGN KEY(job_id) REFERENCES jobs(id) ON DELETE CASCADE
        );
        
        CREATE INDEX IF NOT EXISTS idx_jobs_status ON jobs(status);
        CREATE INDEX IF NOT EXISTS idx_logs_job_id ON logs(job_id);

        CREATE TABLE IF NOT EXISTS proxies (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            name TEXT,
            protocol TEXT NOT NULL DEFAULT 'socks5',
            host TEXT NOT NULL,
            port INTEGER NOT NULL CHECK (port >= 1 AND port <= 65535),
            username TEXT,
            password TEXT,
            country_code TEXT,
            latency_ms INTEGER,
            status TEXT NOT NULL DEFAULT 'idle',
            is_active INTEGER NOT NULL DEFAULT 1,
            tags TEXT DEFAULT '[]',
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_proxies_workspace ON proxies(workspace_id);

        CREATE TABLE IF NOT EXISTS browsers (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            name TEXT NOT NULL,
            group_name TEXT DEFAULT 'default',
            tags TEXT DEFAULT '[]',
            user_agent TEXT,
            timezone TEXT,
            proxy TEXT,
            proxy_id TEXT REFERENCES proxies(id) ON DELETE SET NULL,
            -- Legacy column kept for DDL backward compatibility; active brand lives in fingerprint_config.brand
            browser_type TEXT DEFAULT 'Chromium',
            extensions TEXT DEFAULT '[]',
            fingerprint_config TEXT DEFAULT '{}',
            startup_flags TEXT DEFAULT '[]',
            startup_urls TEXT DEFAULT '[]',
            runtime_version TEXT,
            deleted_at DATETIME,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS tasks (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            browser_id TEXT REFERENCES browsers(id) ON DELETE SET NULL,
            title TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'todo',
            label TEXT NOT NULL DEFAULT 'feature',
            priority TEXT NOT NULL DEFAULT 'medium',
            assignee TEXT NOT NULL DEFAULT 'linh',
            favorite INTEGER NOT NULL DEFAULT 0,
            progress INTEGER NOT NULL DEFAULT 0 CHECK (progress >= 0 AND progress <= 100),
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_tasks_workspace ON tasks(workspace_id);
        CREATE INDEX IF NOT EXISTS idx_tasks_browser ON tasks(browser_id);
        CREATE INDEX IF NOT EXISTS idx_tasks_status ON tasks(status);

        CREATE TABLE IF NOT EXISTS quizzes (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            category TEXT NOT NULL DEFAULT 'general',
            difficulty TEXT NOT NULL DEFAULT 'medium',
            source TEXT NOT NULL DEFAULT 'manual',
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_quizzes_workspace ON quizzes(workspace_id, updated_at DESC);

        CREATE TABLE IF NOT EXISTS quiz_questions (
            id TEXT PRIMARY KEY,
            quiz_id TEXT NOT NULL REFERENCES quizzes(id) ON DELETE CASCADE,
            order_no INTEGER NOT NULL DEFAULT 0,
            question TEXT NOT NULL,
            question_type TEXT NOT NULL DEFAULT 'single',
            options TEXT NOT NULL DEFAULT '[]',
            correct_indices TEXT NOT NULL DEFAULT '[0]',
            media_type TEXT NOT NULL DEFAULT 'none',
            media_content TEXT NOT NULL DEFAULT '',
            explanation TEXT NOT NULL DEFAULT '',
            points INTEGER NOT NULL DEFAULT 1,
            duration_seconds INTEGER NOT NULL DEFAULT 45,
            wrong_count INTEGER NOT NULL DEFAULT 0,
            last_reviewed_at DATETIME,
            next_review_at DATETIME
        );

        CREATE INDEX IF NOT EXISTS idx_quiz_questions_quiz ON quiz_questions(quiz_id, order_no ASC);

        CREATE TABLE IF NOT EXISTS quiz_attempts (
            id TEXT PRIMARY KEY,
            quiz_id TEXT NOT NULL REFERENCES quizzes(id) ON DELETE CASCADE,
            workspace_id TEXT NOT NULL,
            mode TEXT NOT NULL DEFAULT 'solo',
            total_questions INTEGER NOT NULL DEFAULT 0,
            correct_count INTEGER NOT NULL DEFAULT 0,
            score INTEGER NOT NULL DEFAULT 0,
            max_score INTEGER NOT NULL DEFAULT 0,
            duration_ms INTEGER NOT NULL DEFAULT 0,
            started_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            completed_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_quiz_attempts_quiz ON quiz_attempts(quiz_id, completed_at DESC);

        CREATE TABLE IF NOT EXISTS quiz_responses (
            id TEXT PRIMARY KEY,
            attempt_id TEXT NOT NULL REFERENCES quiz_attempts(id) ON DELETE CASCADE,
            question_id TEXT NOT NULL REFERENCES quiz_questions(id) ON DELETE CASCADE,
            selected_indices TEXT NOT NULL DEFAULT '[]',
            is_correct INTEGER NOT NULL DEFAULT 0,
            response_ms INTEGER NOT NULL DEFAULT 0,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_quiz_responses_attempt ON quiz_responses(attempt_id);

        CREATE TABLE IF NOT EXISTS system_settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS browser_activity_logs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            browser_id TEXT NOT NULL REFERENCES browsers(id) ON DELETE CASCADE,
            event_type TEXT NOT NULL,
            title TEXT,
            url TEXT,
            detail TEXT,
            tab_count INTEGER,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE INDEX IF NOT EXISTS idx_browser_activity_logs_browser
            ON browser_activity_logs(browser_id, id DESC);

        CREATE TABLE IF NOT EXISTS browser_session_checks (
            browser_id TEXT NOT NULL REFERENCES browsers(id) ON DELETE CASCADE,
            domain TEXT NOT NULL,
            status_code INTEGER NOT NULL,
            status TEXT NOT NULL,
            platform_code TEXT NOT NULL,
            checkpoint_id TEXT,
            account_hint TEXT,
            detail TEXT,
            checked_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            PRIMARY KEY (browser_id, domain)
        );

        CREATE INDEX IF NOT EXISTS idx_browser_session_checks_domain
            ON browser_session_checks(domain, status_code);

        CREATE TABLE IF NOT EXISTS workspaces (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            slug TEXT NOT NULL UNIQUE,
            status TEXT NOT NULL DEFAULT 'active',
            is_default INTEGER NOT NULL DEFAULT 0,
            avatar_url TEXT,
            created_by TEXT DEFAULT 'local',
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP,
            updated_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_workspaces_slug
            ON workspaces(lower(slug));
        CREATE UNIQUE INDEX IF NOT EXISTS idx_workspaces_single_default
            ON workspaces(is_default)
            WHERE is_default = 1;

        CREATE TABLE IF NOT EXISTS access_tokens (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            token_prefix TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            expires_at DATETIME,
            last_used_at DATETIME,
            revoked_at DATETIME,
            created_at DATETIME DEFAULT CURRENT_TIMESTAMP
        );

        CREATE UNIQUE INDEX IF NOT EXISTS idx_access_tokens_hash
            ON access_tokens(token_hash);

        CREATE TABLE IF NOT EXISTS notifications (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            message TEXT NOT NULL DEFAULT '',
            severity TEXT NOT NULL DEFAULT 'info',
            is_read INTEGER NOT NULL DEFAULT 0,
            date_label TEXT NOT NULL DEFAULT '',
            avatar TEXT NOT NULL DEFAULT '',
            link TEXT,
            query_json TEXT,
            state_json TEXT,
            created_at_ms INTEGER NOT NULL DEFAULT 0
        );

        CREATE INDEX IF NOT EXISTS idx_notifications_created
            ON notifications(created_at_ms DESC);

        CREATE TABLE IF NOT EXISTS chat_threads (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL DEFAULT '',
            title TEXT NOT NULL DEFAULT 'New Session',
            message_count INTEGER NOT NULL DEFAULT 0,
            state_json TEXT NOT NULL DEFAULT '{"messages":[]}',
            checkpoints_json TEXT NOT NULL DEFAULT '[]',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_chat_threads_updated
            ON chat_threads(updated_at DESC);

        CREATE VIRTUAL TABLE IF NOT EXISTS chat_threads_fts USING fts5(
            thread_id UNINDEXED,
            workspace_id UNINDEXED,
            title,
            body_text,
            tokenize='unicode61'
        );

        CREATE TABLE IF NOT EXISTS skills (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            slug TEXT NOT NULL,
            name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            triggers_json TEXT NOT NULL DEFAULT '[]',
            body TEXT NOT NULL DEFAULT '',
            enabled INTEGER NOT NULL DEFAULT 1,
            version INTEGER NOT NULL DEFAULT 1,
            usage_count INTEGER NOT NULL DEFAULT 0,
            source_thread_id TEXT,
            file_path TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(workspace_id, slug)
        );

        CREATE INDEX IF NOT EXISTS idx_skills_workspace
            ON skills(workspace_id, enabled, updated_at DESC);

        CREATE VIRTUAL TABLE IF NOT EXISTS skills_fts USING fts5(
            skill_id UNINDEXED,
            workspace_id UNINDEXED,
            slug,
            name,
            description,
            triggers_text,
            body,
            tokenize='unicode61'
        );

        CREATE TABLE IF NOT EXISTS workspace_memories (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            category TEXT NOT NULL DEFAULT 'fact' CHECK (category IN ('fact', 'preference', 'rule')),
            content TEXT NOT NULL,
            source_thread_id TEXT,
            pinned INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_workspace_memories_workspace
            ON workspace_memories(workspace_id, pinned DESC, updated_at DESC);

        CREATE TABLE IF NOT EXISTS action_blocks (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            unique_id TEXT NOT NULL,
            version INTEGER NOT NULL DEFAULT 1,
            active_version INTEGER NOT NULL DEFAULT 1,
            name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            domain_pattern TEXT NOT NULL DEFAULT '',
            params_schema_json TEXT NOT NULL DEFAULT '[]',
            steps_json TEXT NOT NULL DEFAULT '[]',
            is_sensitive INTEGER NOT NULL DEFAULT 0,
            candidate_steps_json TEXT,
            candidate_version INTEGER,
            run_count INTEGER NOT NULL DEFAULT 0,
            pass_count INTEGER NOT NULL DEFAULT 0,
            last_run_at TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(workspace_id, unique_id)
        );

        CREATE INDEX IF NOT EXISTS idx_action_blocks_workspace
            ON action_blocks(workspace_id, updated_at DESC);

        CREATE TABLE IF NOT EXISTS workflow_definitions (
            id TEXT PRIMARY KEY,
            workspace_id TEXT NOT NULL,
            slug TEXT NOT NULL,
            name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            params_schema_json TEXT NOT NULL DEFAULT '[]',
            pipeline_json TEXT NOT NULL DEFAULT '[]',
            version INTEGER NOT NULL DEFAULT 1,
            max_concurrency INTEGER NOT NULL DEFAULT 2,
            fail_closed INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(workspace_id, slug)
        );

        CREATE INDEX IF NOT EXISTS idx_workflow_definitions_workspace
            ON workflow_definitions(workspace_id, updated_at DESC);

        "#,
    )?;

    let mut job_stmt = conn.prepare("PRAGMA table_info(jobs)")?;
    let job_cols = job_stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect::<Vec<String>>();
    drop(job_stmt);

    for (col_name, alter_sql) in [
        (
            "workspace_id",
            "ALTER TABLE jobs ADD COLUMN workspace_id TEXT NOT NULL DEFAULT ''",
        ),
        (
            "workflow_id",
            "ALTER TABLE jobs ADD COLUMN workflow_id TEXT DEFAULT NULL",
        ),
        (
            "pending_gate_json",
            "ALTER TABLE jobs ADD COLUMN pending_gate_json TEXT DEFAULT NULL",
        ),
    ] {
        if !job_cols.iter().any(|c| c == col_name) {
            conn.execute(alter_sql, [])?;
        }
    }

    let mut blk_stmt = conn.prepare("PRAGMA table_info(action_blocks)")?;
    let blk_cols = blk_stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect::<Vec<String>>();
    drop(blk_stmt);

    for (col_name, alter_sql) in [
        (
            "run_count",
            "ALTER TABLE action_blocks ADD COLUMN run_count INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "pass_count",
            "ALTER TABLE action_blocks ADD COLUMN pass_count INTEGER NOT NULL DEFAULT 0",
        ),
        (
            "last_run_at",
            "ALTER TABLE action_blocks ADD COLUMN last_run_at TEXT DEFAULT NULL",
        ),
    ] {
        if !blk_cols.iter().any(|c| c == col_name) {
            conn.execute(alter_sql, [])?;
        }
    }

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_jobs_workspace_status ON jobs(workspace_id, status, updated_at DESC)",
        [],
    )?;

    // The legacy Automa-style storage tables are removed. Credentials live in the local secret store.
    let _ = conn.execute("DROP TABLE IF EXISTS storage_credentials", []);
    let _ = conn.execute("DROP TABLE IF EXISTS storage_table_rows", []);
    let _ = conn.execute("DROP TABLE IF EXISTS storage_tables", []);
    let _ = conn.execute("DROP TABLE IF EXISTS storage_variables", []);
    let _ = conn.execute("DROP TABLE IF EXISTS workflows", []);

    let mut stmt_after = conn.prepare("PRAGMA table_info(browsers)")?;
    let current_cols = stmt_after
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect::<Vec<String>>();

    let browser_migrations = [
        (
            "workspace_id",
            "ALTER TABLE browsers ADD COLUMN workspace_id TEXT NOT NULL DEFAULT ''",
        ),
        (
            "group_name",
            "ALTER TABLE browsers ADD COLUMN group_name TEXT DEFAULT 'default'",
        ),
        (
            "tags",
            "ALTER TABLE browsers ADD COLUMN tags TEXT DEFAULT '[]'",
        ),
        (
            "extensions",
            "ALTER TABLE browsers ADD COLUMN extensions TEXT DEFAULT '[]'",
        ),
        (
            "fingerprint_config",
            "ALTER TABLE browsers ADD COLUMN fingerprint_config TEXT DEFAULT '{}'",
        ),
        (
            "startup_flags",
            "ALTER TABLE browsers ADD COLUMN startup_flags TEXT DEFAULT '[]'",
        ),
        (
            "proxy_id",
            "ALTER TABLE browsers ADD COLUMN proxy_id TEXT REFERENCES proxies(id) ON DELETE SET NULL",
        ),
        (
            "startup_urls",
            "ALTER TABLE browsers ADD COLUMN startup_urls TEXT DEFAULT '[]'",
        ),
        (
            "runtime_version",
            "ALTER TABLE browsers ADD COLUMN runtime_version TEXT",
        ),
        (
            "deleted_at",
            "ALTER TABLE browsers ADD COLUMN deleted_at DATETIME",
        ),
    ];

    for (col, ddl) in browser_migrations {
        if !current_cols.iter().any(|c| c == col) {
            conn.execute(ddl, [])?;
        }
    }

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_browsers_workspace ON browsers(workspace_id)",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_browsers_deleted ON browsers(workspace_id, deleted_at)",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_browsers_proxy_id ON browsers(proxy_id) WHERE proxy_id IS NOT NULL",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_browsers_workspace_group ON browsers(workspace_id, deleted_at, LOWER(COALESCE(NULLIF(TRIM(group_name), ''), 'default')))",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_browser_activity_latest ON browser_activity_logs(browser_id, event_type, id DESC)",
        [],
    )?;

    let mut jobs_stmt = conn.prepare("PRAGMA table_info(jobs)")?;
    let job_cols = jobs_stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect::<Vec<String>>();

    let job_migrations = [
        (
            "browser_id",
            "ALTER TABLE jobs ADD COLUMN browser_id TEXT REFERENCES browsers(id) ON DELETE SET NULL",
        ),
        (
            "task_id",
            "ALTER TABLE jobs ADD COLUMN task_id TEXT REFERENCES tasks(id) ON DELETE SET NULL",
        ),
    ];

    for (col, ddl) in job_migrations {
        if !job_cols.iter().any(|c| c == col) {
            conn.execute(ddl, [])?;
        }
    }

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_jobs_browser ON jobs(browser_id)",
        [],
    )?;
    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_jobs_task ON jobs(task_id)",
        [],
    )?;

    // Backfill fixed fingerprint seeds only for rows lacking one, inside a single transaction.
    let mut seed_stmt = conn.prepare(
        "SELECT id, proxy, timezone, fingerprint_config
         FROM browsers
         WHERE fingerprint_config IS NULL
            OR TRIM(fingerprint_config) IN ('', '{}')
            OR fingerprint_config NOT LIKE '%\"seed\":%'",
    )?;
    let pending_seed_rows = seed_stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, Option<String>>(3)?,
            ))
        })?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    drop(seed_stmt);

    if !pending_seed_rows.is_empty() {
        let tx = conn.unchecked_transaction()?;
        for (id, proxy, timezone, fp_raw) in pending_seed_rows {
            let existing_fp: crate::infrastructure::db::FingerprintConfig = fp_raw
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or_default();
            if existing_fp.seed.unwrap_or(0) == 0 {
                let mut next_fp = existing_fp;
                next_fp.seed =
                    Some(crate::core::browser::profile_config::deterministic_seed_for_profile(&id));
                let filled = crate::core::browser::profile_config::generate_fingerprint_defaults(
                    &id,
                    Some(next_fp),
                    proxy.as_deref(),
                    timezone.as_deref(),
                );
                let fp_json = serde_json::to_string(&filled).unwrap_or_else(|_| "{}".to_string());
                tx.execute(
                    "UPDATE browsers SET fingerprint_config = ?1 WHERE id = ?2",
                    rusqlite::params![fp_json, id],
                )?;
            }
        }
        tx.commit()?;
    }

    let mut chat_stmt = conn.prepare("PRAGMA table_info(chat_threads)")?;
    let chat_cols = chat_stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .filter_map(Result::ok)
        .collect::<Vec<String>>();
    drop(chat_stmt);

    if !chat_cols.iter().any(|c| c == "workspace_id") {
        conn.execute(
            "ALTER TABLE chat_threads ADD COLUMN workspace_id TEXT NOT NULL DEFAULT ''",
            [],
        )?;
    }

    conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_chat_threads_workspace ON chat_threads(workspace_id, updated_at DESC)",
        [],
    )?;

    // Idempotent backfill for existing chat threads absent from FTS5 index.
    let mut fts_stmt = conn.prepare(
        "SELECT t.id, t.workspace_id, t.title, t.state_json
         FROM chat_threads t
         WHERE NOT EXISTS (SELECT 1 FROM chat_threads_fts f WHERE f.thread_id = t.id)",
    )?;
    let missing_fts_rows = fts_stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    drop(fts_stmt);

    if !missing_fts_rows.is_empty() {
        let tx = conn.unchecked_transaction()?;
        for (id, workspace_id, title, state_raw) in missing_fts_rows {
            let body_text = serde_json::from_str::<serde_json::Value>(&state_raw)
                .ok()
                .map(|v| crate::infrastructure::db::fts::extract_chat_plain_text(&v))
                .unwrap_or_default();
            tx.execute(
                "INSERT INTO chat_threads_fts (thread_id, workspace_id, title, body_text)
                 VALUES (?1, ?2, ?3, ?4)",
                rusqlite::params![id, workspace_id, title, body_text],
            )?;
        }
        tx.commit()?;
    }

    crate::infrastructure::db::workspaces::seed_and_backfill_workspaces(conn)?;

    Ok(())
}
