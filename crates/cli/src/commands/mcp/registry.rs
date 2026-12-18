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
    let mut tools = match json!([
        {
            "name": "status",
            "description": "Inspect unified status across local subsystems: local gateway health and isolated Chromium runtime.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "required": []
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
            "description": "Read and filter local SSOT logs in ~/.operon/logs/ (CI suite logs in ci/ci-*.log or gateway.log).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "source": {
                        "type": "string",
                        "enum": ["ci", "gateway"],
                        "description": "Log source under ~/.operon/logs/ ('ci' or 'gateway'). Defaults to 'ci'."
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
        {
            "name": "browser_list",
            "description": "List local browser profiles from the active gateway, optionally filtering by workspaceId, status, or search text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "status": { "type": "string", "enum": ["running", "stopped"] },
                    "search": { "type": "string" },
                    "scope": { "type": "string", "enum": ["workspace", "all"] },
                    "group": { "type": "string" }
                }
            }
        },
        {
            "name": "browser_get",
            "description": "Get full details for one browser profile by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Browser profile ID" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_create",
            "description": "Create a new browser profile with optional proxy, fingerprint, driver version, group, and tags through the local gateway.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "name": { "type": "string" },
                    "groupName": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "proxy": { "type": "string" },
                    "proxyId": { "type": "string" },
                    "runtimeVersion": { "type": "string" },
                    "startupUrls": { "type": "array", "items": { "type": "string" } },
                    "timezone": { "type": "string" },
                    "workspaceId": { "type": "string" },
                    "fingerprintConfig": { "type": "object" }
                },
                "required": ["name"]
            }
        },
        {
            "name": "browser_update",
            "description": "Edit an existing browser profile by ID using a partial patch payload.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "name": { "type": "string" },
                    "groupName": { "type": "string" },
                    "tags": { "type": "array", "items": { "type": "string" } },
                    "proxy": { "type": "string" },
                    "proxyId": { "type": "string" },
                    "runtimeVersion": { "type": "string" },
                    "startupUrls": { "type": "array", "items": { "type": "string" } },
                    "timezone": { "type": "string" },
                    "fingerprintConfig": { "type": "object" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_delete",
            "description": "Delete a browser profile (moves to trash by default; pass permanent=true to remove forever).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "force": { "type": "boolean" },
                    "permanent": { "type": "boolean" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_restore",
            "description": "Restore a trashed browser profile back into its workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_launch",
            "description": "Launch a browser session for a profile with optional headless mode, startUrl, or proxy override.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "headless": { "type": "boolean" },
                    "startUrl": { "type": "string" },
                    "proxy": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_stop",
            "description": "Stop a running browser session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "force": { "type": "boolean" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_focus",
            "description": "Restore and bring a running browser session window to the front.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_tile",
            "description": "Arrange running browser windows in the window grid (filter by browserIds or set windowState='minimized').",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "browserIds": { "type": "array", "items": { "type": "string" } },
                    "columns": { "type": "integer" },
                    "rows": { "type": "integer" },
                    "mode": { "type": "string" },
                    "windowState": { "type": "string", "enum": ["normal", "minimized"] }
                }
            }
        },
        {
            "name": "browser_sync",
            "description": "Inspect, start, or stop local multi-session input sync from one leader session to follower sessions.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status", "start", "stop"] },
                    "masterId": { "type": "string" },
                    "slaveIds": { "type": "array", "items": { "type": "string" } },
                    "options": { "type": "object" }
                },
                "required": ["action"]
            }
        },
        {
            "name": "browser_tabs",
            "description": "List all open page tabs inside a running browser session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_navigate",
            "description": "Navigate, open a new tab, reload, go back/forward, activate, or close a tab in a running session.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "action": { "type": "string", "enum": ["goto", "new_tab", "reload", "back", "forward", "activate", "close"] },
                    "url": { "type": "string" },
                    "targetId": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_screenshot",
            "description": "Capture an on-demand screenshot of a running browser tab and return it as an image content block.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "targetId": { "type": "string" },
                    "format": { "type": "string", "enum": ["jpeg", "png"] },
                    "fullPage": { "type": "boolean" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_evaluate",
            "description": "Run bounded JavaScript inside the CDP Isolated World for a running browser tab.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "script": { "type": "string" },
                    "targetId": { "type": "string" },
                    "timeoutMs": { "type": "integer" }
                },
                "required": ["id", "script"]
            }
        },
        {
            "name": "browser_clear_storage",
            "description": "Clear origin cache and web storage for a running browser tab while keeping cookies by default.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "origin": { "type": "string" },
                    "types": { "type": "array", "items": { "type": "string" } },
                    "includeCookies": { "type": "boolean" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "browser_cookies",
            "description": "Export or import portable session cookies for a browser profile.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "action": { "type": "string", "enum": ["export", "import"] },
                    "format": { "type": "string", "enum": ["json", "netscape"] },
                    "cookies": { "type": "array", "items": { "type": "object" } }
                },
                "required": ["id", "action"]
            }
        }
    ]) {
        Value::Array(items) => items,
        _ => Vec::new(),
    };

    if let Value::Array(extra) = json!([
        {
            "name": "browser_check_live",
            "description": "Verify multi-domain session health (e.g. facebook.com, tiktok.com, google.com) for one or multiple profiles and return normalized status codes (100 unverified, 200 live, 401 logged_out, 403 checkpoint with FB_CP_956/FB_CP_282/FB_CP_2FA, 404 no_session).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Single browser profile ID" },
                    "ids": { "type": "array", "items": { "type": "string" }, "description": "Batch of browser profile IDs" },
                    "domains": { "type": "array", "items": { "type": "string" }, "description": "Target domains/presets (e.g. ['facebook.com'])" },
                    "mode": { "type": "string", "enum": ["auto", "selected"] },
                    "offlineOnly": { "type": "boolean", "description": "Inspect cookie DB only (returns 100 unverified or 404 no_session without launching Chrome)" },
                    "concurrency": { "type": "integer" }
                }
            }
        },
        {
            "name": "browser_interact",
            "description": "Click a selector or viewport (x, y) coordinates (for <canvas>/vision targets), type text, scroll, or press a key inside a running browser tab over humanized CDP.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "action": { "type": "string", "enum": ["click", "type", "scroll", "press_key"] },
                    "selector": { "type": "string" },
                    "index": { "type": "integer" },
                    "x": { "type": "number", "description": "Viewport X coordinate (CSS px) for vision/canvas click when selector is omitted" },
                    "y": { "type": "number", "description": "Viewport Y coordinate (CSS px) for vision/canvas click when selector is omitted" },
                    "text": { "type": "string" },
                    "clear": { "type": "boolean" },
                    "key": { "type": "string" },
                    "deltaX": { "type": "number" },
                    "deltaY": { "type": "number" },
                    "targetId": { "type": "string" }
                },
                "required": ["id", "action"]
            }
        },
        {
            "name": "skill_list",
            "description": "List compact metadata for workspace SKILL.md procedures or search skills via SQLite FTS5.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "q": { "type": "string" },
                    "enabledOnly": { "type": "boolean" }
                }
            }
        },
        {
            "name": "skill_get",
            "description": "Load the full body of a workspace SKILL.md procedure by ID or slug on demand.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" },
                    "workspaceId": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "skill_save",
            "description": "Create or refine a workspace SKILL.md procedure after completing a task.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "slug": { "type": "string" },
                    "name": { "type": "string" },
                    "description": { "type": "string" },
                    "triggers": { "type": "array", "items": { "type": "string" } },
                    "body": { "type": "string" },
                    "enabled": { "type": "boolean" },
                    "sourceThreadId": { "type": "string" }
                },
                "required": ["workspaceId", "slug", "name", "body"]
            }
        },
        {
            "name": "chat_recall",
            "description": "Search past local chat sessions and message bodies via SQLite FTS5.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "q": { "type": "string" },
                    "workspaceId": { "type": "string" },
                    "limit": { "type": "integer" }
                },
                "required": ["q"]
            }
        },
        {
            "name": "memory_list",
            "description": "List bounded workspace memory entries and remaining character budget.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" }
                },
                "required": ["workspaceId"]
            }
        },
        {
            "name": "memory_save",
            "description": "Save a bounded workspace memory entry (fact, preference, or rule) in local SQLite.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "category": { "type": "string", "enum": ["fact", "preference", "rule"] },
                    "content": { "type": "string" },
                    "sourceThreadId": { "type": "string" },
                    "pinned": { "type": "boolean" }
                },
                "required": ["workspaceId", "content"]
            }
        },
        {
            "name": "memory_delete",
            "description": "Delete a workspace memory entry by ID.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string" }
                },
                "required": ["id"]
            }
        },
        {
            "name": "workflow_block_list",
            "description": "List reusable action blocks stored for a local workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" }
                },
                "required": ["workspaceId"]
            }
        },
        {
            "name": "workflow_block_draft",
            "description": "Turn a plain-language prompt into a parameterized action block draft.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "prompt": { "type": "string" },
                    "targetUrl": { "type": "string" }
                },
                "required": ["workspaceId", "prompt"]
            }
        },
        {
            "name": "workflow_list",
            "description": "List saved workflow pipelines in a workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" }
                },
                "required": ["workspaceId"]
            }
        },
        {
            "name": "workflow_run",
            "description": "Queue a workflow pipeline across one or more same-workspace browser profiles.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "workflowId": { "type": "string" },
                    "browserIds": { "type": "array", "items": { "type": "string" } },
                    "params": { "type": "object" },
                    "headless": { "type": "boolean" }
                },
                "required": ["workspaceId", "workflowId", "browserIds"]
            }
        },
        {
            "name": "workflow_run_status",
            "description": "Read workflow run status, pending approval gate, and masked logs.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "runId": { "type": "string" }
                },
                "required": ["workspaceId", "runId"]
            }
        },
        {
            "name": "workflow_run_approve",
            "description": "Allow or block a paused approval gate on a running workflow job.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "runId": { "type": "string" },
                    "decision": { "type": "string", "enum": ["allow", "block"] },
                    "reason": { "type": "string" }
                },
                "required": ["workspaceId", "runId", "decision"]
            }
        },
        {
            "name": "quiz_list",
            "description": "List offline practice quizzes and mistake counts stored in local SQLite.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "search": { "type": "string" }
                }
            }
        },
        {
            "name": "quiz_save",
            "description": "Save a structured practice quiz into local SQLite for offline solo study.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "workspaceId": { "type": "string" },
                    "title": { "type": "string" },
                    "description": { "type": "string" },
                    "category": { "type": "string" },
                    "difficulty": { "type": "string", "enum": ["easy", "medium", "hard"] },
                    "questions": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "question": { "type": "string" },
                                "questionType": { "type": "string", "enum": ["single", "multi", "survey"] },
                                "options": { "type": "array", "items": { "type": "string" } },
                                "correctIndices": { "type": "array", "items": { "type": "integer" } },
                                "mediaType": { "type": "string", "enum": ["none", "code", "image_data"] },
                                "mediaContent": { "type": "string" },
                                "explanation": { "type": "string" },
                                "points": { "type": "integer" }
                            },
                            "required": ["question", "options", "correctIndices"]
                        }
                    }
                },
                "required": ["title", "questions"]
            }
        },
        {
            "name": "quiz_mistakes",
            "description": "List previously missed questions in a quiz for focused explanation and review.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "quizId": { "type": "string" }
                },
                "required": ["quizId"]
            }
        }
    ]) {
        tools.extend(extra);
    }

    JsonRpcResponse::ok(id, json!({ "tools": tools }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn mcp_registry_exposes_unique_valid_tool_schemas() {
        let resp = handle_tools_list(Some(json!(1)));
        let list = resp
            .result
            .as_ref()
            .and_then(|r| r.get("tools"))
            .and_then(|v| v.as_array())
            .expect("tools array");
        assert_eq!(list.len(), 39);
        let mut names = HashSet::new();
        for tool in list {
            let name = tool.get("name").and_then(|v| v.as_str()).unwrap();
            assert!(names.insert(name), "duplicate MCP tool {name}");
            assert!(tool.get("inputSchema").is_some());
        }
    }
}
