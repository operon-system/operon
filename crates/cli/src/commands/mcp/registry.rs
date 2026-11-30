use super::protocol::JsonRpcResponse;
use serde_json::{Value, json};

pub fn handle_initialize(id: Option<Value>) -> JsonRpcResponse {
    JsonRpcResponse::ok(
        id,
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {
                "tools": {
                    "listChanged": false
                }
            },
            "serverInfo": {
                "name": "mcp",
                "version": env!("CARGO_PKG_VERSION")
            }
        }),
    )
}

pub fn handle_ping(id: Option<Value>) -> JsonRpcResponse {
    JsonRpcResponse::ok(id, json!({}))
}

pub fn handle_resources_list(id: Option<Value>) -> JsonRpcResponse {
    JsonRpcResponse::ok(id, json!({ "resources": [] }))
}

pub fn handle_prompts_list(id: Option<Value>) -> JsonRpcResponse {
    JsonRpcResponse::ok(id, json!({ "prompts": [] }))
}

pub fn handle_tools_list(id: Option<Value>) -> JsonRpcResponse {
    let tools = json!([
        {
            "name": "status",
            "description": "Inspect unified status across subsystems: Cloud enrollment identity, local daemon health, and isolated Chromium runtime.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
            }
        },
        {
            "name": "cloud_whoami",
            "description": "Get current Cloud desktop pairing identity, device ID, workspace, and endpoint configuration.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "browser_status",
            "description": "Check the status, version, executable path, and disk usage of the dedicated isolated Chromium runtime.",
            "inputSchema": {
                "type": "object",
                "properties": {}
            }
        },
        {
            "name": "tree",
            "description": "Scan directory structure recursively up to a specified depth, ignoring build artifacts (.git, node_modules, target, dist, build, cache) and returning a clean visual tree.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Root directory path to scan. Defaults to current directory ('.')."
                    },
                    "depth": {
                        "type": "integer",
                        "description": "Maximum directory traversal depth (default: 3, max: 10)."
                    },
                    "show_hidden": {
                        "type": "boolean",
                        "description": "Whether to include hidden files (starting with dot). Default is false."
                    }
                }
            }
        },
        {
            "name": "logs_read",
            "description": "Read and filter local SSOT logs in ~/.operon/logs/ (CI suite logs in ci/ci-*.log or daemon.log).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "enum": ["ci", "daemon"],
                        "description": "Log source under ~/.operon/logs/ ('ci' or 'daemon'). Defaults to 'ci'."
                    },
                    "suite": {
                        "type": "string",
                        "description": "Optional CI suite name filter (e.g. 'core', 'console', 'glossary', 'docker') when source is 'ci'."
                    },
                    "errors_only": {
                        "type": "boolean",
                        "description": "Return only error/warning/FAIL lines. Defaults to false."
                    },
                    "search": {
                        "type": "string",
                        "description": "Optional case-insensitive substring filter."
                    },
                    "tail": {
                        "type": "integer",
                        "description": "Maximum trailing lines per log file (1-500). Defaults to 100."
                    }
                }
            }
        },
    ]);

    JsonRpcResponse::ok(id, json!({ "tools": tools }))
}
