//! Standard Message Catalog for CLI Ecosystem
//! Single Source of Truth for system feedback, errors, and lifecycle events.

/// Daemon & Server lifecycle messages
pub const MSG_SERVER_STARTING: &str = "Starting Local Daemon...";
pub const MSG_SERVER_STOPPING: &str = "Stopping existing daemon...";
pub const MSG_SERVER_STOPPED: &str = "Daemon stopped.";
pub const MSG_SERVER_RESTARTING: &str = "Restarting daemon...";
pub const MSG_SHUTDOWN_SIGNAL: &str =
    "Received stop signal (Ctrl+C). Stopping the daemon...";
pub const MSG_SHUTDOWN_CLEAN: &str = "Daemon stopped.";
pub const MSG_DAEMON_NO_PROCESS: &str = "No active daemon process found on this machine.";

/// Job run messages
pub const MSG_JOB_RUNNING: &str = "Running job...";
pub const MSG_JOB_COMPLETED: &str = "Job completed successfully.";
pub const MSG_JOB_FAILED: &str = "Job run failed.";
pub const MSG_JOB_CANCELLED: &str = "Job run stopped by signal.";

/// Browser and runtime setup messages
pub const MSG_BROWSER_READY: &str = "Antidetect Chromium runtime is operational and ready.";
pub const MSG_BROWSER_NOT_FOUND: &str = "Dedicated Chromium binary not found in storage pillar.";
pub const MSG_BROWSER_DOWNLOADING: &str =
    "Downloading and setting up Chromium runtime...";
pub const MSG_BROWSER_CHECKSUM_OK: &str = "SHA256 checksum verified successfully.";
pub const MSG_BROWSER_CLEANUP_OK: &str = "All browser child processes stopped.";

/// Storage & Workflow messages
pub const MSG_DB_INITIALIZED: &str = "Operon SQLite database initialized successfully.";
pub const MSG_PILLARS_INITIALIZED: &str = "Canonical storage pillars initialized under ~/.operon/";
pub const MSG_WORKFLOW_EXPORTED: &str = "Workflow exported successfully.";
pub const MSG_WORKFLOW_NOT_FOUND: &str = "Workflow ID not found in database.";
