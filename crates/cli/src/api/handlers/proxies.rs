use crate::AppState;
use crate::core::browser::profile_config::{
    is_valid_id, normalize_tags, resolve_workspace_id_in_db, validate_optional_workspace_id,
};
use crate::core::error::{ApiError, SystemResponse};
use crate::infrastructure::db::{
    CreateProxyRecord, PatchProxyRecord, ProxyRecord, parse_bulk_proxy_lines,
};
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProxyResponse {
    pub id: String,
    pub workspace_id: String,
    pub name: Option<String>,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub has_password: bool,
    pub display_uri: String,
    pub country_code: Option<String>,
    pub latency_ms: Option<i64>,
    pub status: String,
    pub is_active: bool,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<ProxyRecord> for ProxyResponse {
    fn from(r: ProxyRecord) -> Self {
        let has_password = r.password.as_deref().is_some_and(|p| !p.is_empty());
        let display_uri = r.redacted_uri();
        Self {
            id: r.id,
            workspace_id: r.workspace_id,
            name: r.name,
            protocol: r.protocol,
            host: r.host,
            port: r.port,
            username: r.username,
            has_password,
            display_uri,
            country_code: r.country_code,
            latency_ms: r.latency_ms,
            status: r.status,
            is_active: r.is_active,
            tags: r.tags,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListProxiesQuery {
    pub workspace_id: Option<String>,
    pub scope: Option<String>,
    pub search: Option<String>,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct CreateProxyRequest {
    pub id: Option<String>,
    pub workspace_id: Option<String>,
    pub name: Option<String>,
    pub protocol: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub password: Option<String>,
    /// Optional raw proxy URI (e.g. socks5://user:pass@1.2.3.4:1080) overriding host/port fields
    pub uri: Option<String>,
    pub country_code: Option<String>,
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct PatchProxyRequest {
    #[serde(default, deserialize_with = "deserialize_some")]
    pub name: Option<Option<String>>,
    pub protocol: Option<String>,
    pub host: Option<String>,
    pub port: Option<u16>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub username: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub password: Option<Option<String>>,
    pub is_active: Option<bool>,
    pub tags: Option<Vec<String>>,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatchImportProxiesRequest {
    pub workspace_id: Option<String>,
    pub raw_lines: String,
    pub default_protocol: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchImportProxiesResponse {
    pub imported: usize,
    pub items: Vec<ProxyResponse>,
}

fn emit_proxy_event(state: &AppState, action: &str, id: &str, workspace_id: &str) {
    let _ = state.tx.send(
        json!({
            "type": "proxy_changed",
            "action": action,
            "id": id,
            "workspaceId": workspace_id,
        })
        .to_string(),
    );
}

#[utoipa::path(
    tag = "Proxies",
    get,
    path = "/api/v1/proxies",
    operation_id = "list_proxies",
    summary = "List workspace proxy pool entries",
    params(ListProxiesQuery),
    responses((status = 200, description = "Proxy list", body = Vec<ProxyResponse>))
)]
pub async fn list_proxies(
    State(state): State<AppState>,
    Query(query): Query<ListProxiesQuery>,
) -> Result<Json<Vec<ProxyResponse>>, ApiError> {
    let ws_owned = if query.scope.as_deref() == Some("all") {
        None
    } else {
        query
            .workspace_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let search_owned = query.search.clone();
    let rows = state
        .db
        .read(move |db| {
            db.proxies()
                .list_proxies(ws_owned.as_deref(), search_owned.as_deref())
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(rows.into_iter().map(ProxyResponse::from).collect()))
}

#[utoipa::path(
    tag = "Proxies",
    post,
    path = "/api/v1/proxies",
    operation_id = "create_proxy",
    summary = "Create a reusable proxy entry in the pool",
    request_body = CreateProxyRequest,
    responses(
        (status = 200, description = "Created proxy", body = ProxyResponse),
        (status = 400, description = "Validation error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_proxy(
    State(state): State<AppState>,
    Json(req): Json<CreateProxyRequest>,
) -> Result<Json<ProxyResponse>, ApiError> {
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let (protocol, host, port, username, password) = if let Some(ref raw_uri) = req.uri {
        let ep = browser::ProxyEndpoint::parse(raw_uri)
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        (ep.scheme, ep.host, ep.port, ep.username, ep.password)
    } else {
        let proto = req
            .protocol
            .as_deref()
            .unwrap_or("socks5")
            .trim()
            .to_ascii_lowercase();
        if !matches!(proto.as_str(), "http" | "https" | "socks5" | "socks5h") {
            return Err(ApiError::BadRequest(format!(
                "Proxy protocol '{}' is not supported. Use http, https, socks5, or socks5h.",
                proto
            )));
        }
        let host = req
            .host
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                ApiError::BadRequest(
                    "Proxy host is required. Enter a hostname or IP address.".to_string(),
                )
            })?
            .to_string();
        let port = req.port.filter(|&p| p >= 1).ok_or_else(|| {
            ApiError::BadRequest(
                "Proxy port is required. Enter a port number from 1 to 65535.".to_string(),
            )
        })?;
        (proto, host, port, req.username, req.password)
    };

    let id = match req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => {
            if !is_valid_id(custom) {
                return Err(ApiError::BadRequest("Invalid proxy ID".to_string()));
            }
            custom.to_string()
        }
        None => format!("px_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
    };

    let tags = req.tags.as_deref().map(normalize_tags).unwrap_or_default();
    let store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let sealed_password = match password.as_deref() {
        Some(pw) if !pw.is_empty() => Some(
            store
                .seal_value(pw)
                .map_err(|e| ApiError::Internal(format!("Failed to encrypt proxy secret: {e}")))?,
        ),
        other => other.map(str::to_string),
    };
    let id_clone = id.clone();
    let (created, workspace_id) = state
        .db
        .write(move |db| {
            let ws_clone = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            db.proxies()
                .create_proxy(&CreateProxyRecord {
                    id: &id_clone,
                    workspace_id: &ws_clone,
                    name: req.name.as_deref(),
                    protocol: &protocol,
                    host: &host,
                    port,
                    username: username.as_deref(),
                    password: sealed_password.as_deref(),
                    country_code: req.country_code.as_deref(),
                    tags: Some(&tags),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let rec = db
                .proxies()
                .get_proxy(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::DatabaseError("Created proxy missing".to_string()))?;
            Ok((rec, ws_clone))
        })
        .await?;

    emit_proxy_event(&state, "create", &id, &workspace_id);
    Ok(Json(ProxyResponse::from(created)))
}

#[utoipa::path(
    tag = "Proxies",
    patch,
    path = "/api/v1/proxies/{id}",
    operation_id = "patch_proxy",
    summary = "Update a proxy pool entry",
    params(("id" = String, Path, description = "Proxy identifier")),
    request_body = PatchProxyRequest,
    responses(
        (status = 200, description = "Updated proxy", body = ProxyResponse),
        (status = 404, description = "Not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn patch_proxy(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchProxyRequest>,
) -> Result<Json<ProxyResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid proxy ID".to_string()));
    }
    if let Some(ref p) = req.protocol
        && !matches!(
            p.trim().to_ascii_lowercase().as_str(),
            "http" | "https" | "socks5" | "socks5h"
        )
    {
        return Err(ApiError::BadRequest("Invalid proxy protocol".to_string()));
    }

    if req.port == Some(0) {
        return Err(ApiError::BadRequest(
            "Proxy port must be between 1 and 65535.".to_string(),
        ));
    }
    let tags_opt = req.tags.as_deref().map(normalize_tags);
    let store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let sealed_password: Option<Option<String>> = match req.password {
        None => None,
        Some(None) => Some(None),
        Some(Some(ref pw)) if !pw.is_empty() => {
            Some(Some(store.seal_value(pw).map_err(|e| {
                ApiError::Internal(format!("Failed to encrypt proxy secret: {e}"))
            })?))
        }
        Some(Some(pw)) => Some(Some(pw)),
    };
    let id_clone = id.clone();
    let updated = state
        .db
        .write(move |db| {
            let affected = db
                .proxies()
                .patch_proxy(
                    &id_clone,
                    &PatchProxyRecord {
                        name: req.name.as_ref().map(|o| o.as_deref()),
                        protocol: req.protocol.as_deref(),
                        host: req.host.as_deref(),
                        port: req.port,
                        username: req.username.as_ref().map(|o| o.as_deref()),
                        password: sealed_password.as_ref().map(|o| o.as_deref()),
                        is_active: req.is_active,
                        tags: tags_opt.as_deref(),
                    },
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            if affected == 0 {
                return Err(ApiError::NotFound(format!(
                    "Proxy '{}' not found",
                    id_clone
                )));
            }
            db.proxies()
                .get_proxy(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Proxy '{}' not found", id_clone)))
        })
        .await?;

    emit_proxy_event(&state, "update", &id, &updated.workspace_id);
    Ok(Json(ProxyResponse::from(updated)))
}

#[utoipa::path(
    tag = "Proxies",
    delete,
    path = "/api/v1/proxies/{id}",
    operation_id = "delete_proxy",
    summary = "Delete a proxy pool entry",
    params(("id" = String, Path, description = "Proxy identifier")),
    responses((status = 200, description = "Deleted", body = SystemResponse))
)]
pub async fn delete_proxy(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SystemResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid proxy ID".to_string()));
    }
    let id_clone = id.clone();
    let workspace_id = state
        .db
        .write(move |db| {
            let existing = db
                .proxies()
                .get_proxy(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Proxy '{}' not found", id_clone)))?;
            let fail_closed = db
                .settings()
                .get_settings()
                .map(|s| s.network.proxy_fail_closed)
                .unwrap_or(true);
            if fail_closed {
                let attached = db
                    .proxies()
                    .count_attached_browsers(&id_clone)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                if attached > 0 {
                    return Err(ApiError::Conflict(format!(
                        "PROXY_IN_USE: Proxy '{}' is attached to {} active profile(s). Unbind or reassign them before deleting while proxyFailClosed is enabled.",
                        id_clone, attached
                    )));
                }
            }
            db.proxies()
                .delete_proxy(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok(existing.workspace_id)
        })
        .await?;
    emit_proxy_event(&state, "delete", &id, &workspace_id);
    Ok(Json(SystemResponse {
        success: true,
        message: "Proxy deleted".to_string(),
    }))
}

#[utoipa::path(
    tag = "Proxies",
    post,
    path = "/api/v1/proxies/batch-import",
    operation_id = "batch_import_proxies",
    summary = "Bulk import proxies from text lines",
    request_body = BatchImportProxiesRequest,
    responses((status = 200, description = "Imported proxies", body = BatchImportProxiesResponse))
)]
pub async fn batch_import_proxies(
    State(state): State<AppState>,
    Json(req): Json<BatchImportProxiesRequest>,
) -> Result<Json<BatchImportProxiesResponse>, ApiError> {
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let default_proto = req.default_protocol.as_deref().unwrap_or("socks5");
    let endpoints = parse_bulk_proxy_lines(&req.raw_lines, default_proto);
    if endpoints.is_empty() {
        return Err(ApiError::BadRequest(
            "No valid proxy lines found (expected host:port, host:port:user:pass, or URI)"
                .to_string(),
        ));
    }

    let store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let mut sealed_endpoints = Vec::with_capacity(endpoints.len());
    for mut ep in endpoints {
        if let Some(ref pw) = ep.password
            && !pw.is_empty()
        {
            ep.password =
                Some(store.seal_value(pw).map_err(|e| {
                    ApiError::Internal(format!("Failed to encrypt proxy secret: {e}"))
                })?);
        }
        sealed_endpoints.push(ep);
    }

    let (items, workspace_id) = state
        .db
        .write(move |db| {
            let ws_clone = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            let tx = db
                .raw_conn()
                .unchecked_transaction()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let mut created = Vec::with_capacity(sealed_endpoints.len());
            for ep in sealed_endpoints {
                let id = format!("px_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
                db.proxies()
                    .create_proxy(&CreateProxyRecord {
                        id: &id,
                        workspace_id: &ws_clone,
                        name: Some(&format!("{}:{}", ep.host, ep.port)),
                        protocol: &ep.scheme,
                        host: &ep.host,
                        port: ep.port,
                        username: ep.username.as_deref(),
                        password: ep.password.as_deref(),
                        ..Default::default()
                    })
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                if let Ok(Some(rec)) = db.proxies().get_proxy(&id) {
                    created.push(ProxyResponse::from(rec));
                }
            }
            tx.commit()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((created, ws_clone))
        })
        .await?;

    emit_proxy_event(&state, "batch_import", "batch", &workspace_id);
    Ok(Json(BatchImportProxiesResponse {
        imported: items.len(),
        items,
    }))
}

#[utoipa::path(
    tag = "Proxies",
    post,
    path = "/api/v1/proxies/{id}/probe",
    operation_id = "probe_pool_proxy",
    summary = "Probe pooled proxy health and latency",
    params(("id" = String, Path, description = "Proxy identifier")),
    responses((status = 200, description = "Updated proxy record", body = ProxyResponse))
)]
pub async fn probe_pool_proxy(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ProxyResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid proxy ID".to_string()));
    }
    let id_for_read = id.clone();
    let (rec, probe_timeout_secs) = state
        .db
        .read(move |db| {
            let rec = db
                .proxies()
                .get_proxy(&id_for_read)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Proxy '{}' not found", id_for_read)))?;
            let timeout = db
                .settings()
                .get_settings()
                .map(|s| u64::from(s.network.proxy_probe_timeout_secs.clamp(2, 60)))
                .unwrap_or(10);
            Ok((rec, timeout))
        })
        .await?;

    let store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let unsealed_pw = match rec.password.as_deref() {
        Some(pw) => Some(
            store
                .unseal_value(pw)
                .map_err(|e| ApiError::Internal(format!("Failed to decrypt proxy secret: {e}")))?,
        ),
        None => None,
    };
    let probe = browser::ProxyProbe::probe(
        &rec.to_uri_with_password(unsealed_pw.as_deref()),
        probe_timeout_secs,
    )
    .await;
    let status_label = if probe.alive { "alive" } else { "dead" }.to_string();
    let id_for_write = id.clone();
    let updated = state
        .db
        .write(move |db| {
            db.proxies()
                .update_probe_result(
                    &id_for_write,
                    probe.country.as_deref(),
                    probe.rtt_ms as i64,
                    &status_label,
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            db.proxies()
                .get_proxy(&id_for_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Proxy '{}' not found", id_for_write)))
        })
        .await?;

    emit_proxy_event(&state, "update", &id, &updated.workspace_id);
    Ok(Json(ProxyResponse::from(updated)))
}
