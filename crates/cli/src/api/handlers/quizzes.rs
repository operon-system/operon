use crate::AppState;
use crate::core::browser::profile_config::{
    resolve_workspace_id_in_db, validate_optional_workspace_id,
};
use crate::core::error::ApiError;
use crate::core::secrets::SecretStore;
use crate::infrastructure::db::{
    CreateQuizParams, QuizAttemptRecord, QuizAttemptResultRecord, QuizDetailRecord,
    QuizQuestionRecord, QuizResponseInput, QuizSummaryRecord, UpdateQuizParams,
    UpsertQuizQuestionInput, normalize_difficulty, parse_quiz_csv_questions, sanitize_question,
};
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};

fn validate_quiz_title(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(ApiError::BadRequest(
            "Quiz title cannot be empty. Enter a title for the quiz.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn emit_quiz_event(state: &AppState, action: &str, id: Option<&str>) {
    let _ = state.tx.send(
        json!({
            "type": "quiz_changed",
            "action": action,
            "id": id,
        })
        .to_string(),
    );
}

#[derive(Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListQuizzesQuery {
    pub workspace_id: Option<String>,
    pub search: Option<String>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateQuizRequest {
    pub id: Option<String>,
    pub workspace_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_difficulty")]
    pub difficulty: String,
    #[serde(default = "default_source")]
    pub source: String,
    #[serde(default)]
    pub questions: Vec<UpsertQuizQuestionInput>,
}

fn default_category() -> String {
    "general".to_string()
}

fn default_difficulty() -> String {
    "medium".to_string()
}

fn default_source() -> String {
    "manual".to_string()
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateQuizRequest {
    pub title: Option<String>,
    pub description: Option<String>,
    pub category: Option<String>,
    pub difficulty: Option<String>,
    pub questions: Option<Vec<UpsertQuizQuestionInput>>,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportQuizRequest {
    pub workspace_id: Option<String>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default = "default_difficulty")]
    pub difficulty: String,
    /// Import format: `csv` (compatible with jovVix 12-column CSV) or `json`.
    pub format: String,
    pub content: String,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubmitQuizAttemptRequest {
    pub workspace_id: Option<String>,
    #[serde(default = "default_mode")]
    pub mode: String,
    #[serde(default)]
    pub duration_ms: i64,
    pub answers: Vec<QuizResponseInput>,
}

fn default_mode() -> String {
    "solo".to_string()
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GenerateQuizRequest {
    pub workspace_id: Option<String>,
    pub topic: String,
    #[serde(default = "default_difficulty")]
    pub difficulty: String,
    #[serde(default = "default_language")]
    pub language: String,
    #[serde(default = "default_question_count")]
    pub count: usize,
    pub base_url: Option<String>,
    pub model: Option<String>,
    /// Optional secret name inside ~/.operon/system/secrets.json (e.g. `OPENAI_API_KEY`).
    pub secret_name: Option<String>,
    #[serde(default = "default_save")]
    pub save: bool,
}

fn default_language() -> String {
    "english".to_string()
}

fn default_question_count() -> usize {
    5
}

fn default_save() -> bool {
    true
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteQuizResponse {
    pub deleted: bool,
    pub id: String,
}

#[utoipa::path(
    tag = "Quizzes",
    get,
    path = "/api/v1/quizzes",
    operation_id = "list_quizzes",
    summary = "List offline quizzes stored in SQLite",
    params(ListQuizzesQuery),
    responses(
        (status = 200, description = "List of quizzes", body = Vec<QuizSummaryRecord>),
        (status = 500, description = "Database query failure", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_quizzes(
    State(state): State<AppState>,
    Query(query): Query<ListQuizzesQuery>,
) -> Result<Json<Vec<QuizSummaryRecord>>, ApiError> {
    let items = state
        .db
        .read(move |db| {
            db.quizzes()
                .list_quizzes(query.workspace_id.as_deref(), query.search.as_deref())
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(items))
}

#[utoipa::path(
    tag = "Quizzes",
    get,
    path = "/api/v1/quizzes/{id}",
    operation_id = "get_quiz",
    summary = "Fetch quiz detail with ordered questions",
    params(("id" = String, Path, description = "Quiz identifier")),
    responses(
        (status = 200, description = "Quiz detail", body = QuizDetailRecord),
        (status = 404, description = "Quiz not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_quiz(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<QuizDetailRecord>, ApiError> {
    let item = state
        .db
        .read(move |db| {
            db.quizzes()
                .get_quiz(&id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?
        .ok_or_else(|| ApiError::NotFound("Quiz not found".to_string()))?;
    Ok(Json(item))
}

#[utoipa::path(
    tag = "Quizzes",
    post,
    path = "/api/v1/quizzes",
    operation_id = "create_quiz",
    summary = "Create a quiz in SQLite",
    request_body = CreateQuizRequest,
    responses(
        (status = 200, description = "Quiz created", body = QuizDetailRecord),
        (status = 400, description = "Invalid quiz input", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_quiz(
    State(state): State<AppState>,
    Json(req): Json<CreateQuizRequest>,
) -> Result<Json<QuizDetailRecord>, ApiError> {
    let title = validate_quiz_title(&req.title)?;
    if req.questions.is_empty() {
        return Err(ApiError::BadRequest(
            "A quiz must contain at least one question.".to_string(),
        ));
    }
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let quiz_id = req
        .id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("quiz_{}", uuid::Uuid::new_v4().simple()));

    let created = state
        .db
        .write(move |db| {
            let workspace_id = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            db.quizzes()
                .create_quiz(&CreateQuizParams {
                    id: &quiz_id,
                    workspace_id: &workspace_id,
                    title: &title,
                    description: req.description.trim(),
                    category: req.category.trim(),
                    difficulty: &req.difficulty,
                    source: &req.source,
                    questions: &req.questions,
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    emit_quiz_event(&state, "create", Some(&created.id));
    Ok(Json(created))
}

#[utoipa::path(
    tag = "Quizzes",
    put,
    path = "/api/v1/quizzes/{id}",
    operation_id = "update_quiz",
    summary = "Update a quiz metadata or questions",
    params(("id" = String, Path, description = "Quiz identifier")),
    request_body = UpdateQuizRequest,
    responses(
        (status = 200, description = "Quiz updated", body = QuizDetailRecord),
        (status = 404, description = "Quiz not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_quiz(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateQuizRequest>,
) -> Result<Json<QuizDetailRecord>, ApiError> {
    let title = match req.title {
        Some(ref raw) => Some(validate_quiz_title(raw)?),
        None => None,
    };
    let updated = state
        .db
        .write(move |db| {
            db.quizzes()
                .update_quiz(
                    &id,
                    &UpdateQuizParams {
                        title: title.as_deref(),
                        description: req.description.as_deref().map(str::trim),
                        category: req.category.as_deref().map(str::trim),
                        difficulty: req.difficulty.as_deref(),
                        questions: req.questions.as_deref(),
                    },
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?
        .ok_or_else(|| ApiError::NotFound("Quiz not found".to_string()))?;

    emit_quiz_event(&state, "update", Some(&updated.id));
    Ok(Json(updated))
}

#[utoipa::path(
    tag = "Quizzes",
    delete,
    path = "/api/v1/quizzes/{id}",
    operation_id = "delete_quiz",
    summary = "Delete a quiz and all its questions and attempts",
    params(("id" = String, Path, description = "Quiz identifier")),
    responses(
        (status = 200, description = "Quiz deleted", body = DeleteQuizResponse),
        (status = 404, description = "Quiz not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_quiz(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteQuizResponse>, ApiError> {
    let id_clone = id.clone();
    let deleted = state
        .db
        .write(move |db| {
            db.quizzes()
                .delete_quiz(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    if !deleted {
        return Err(ApiError::NotFound("Quiz not found".to_string()));
    }
    emit_quiz_event(&state, "delete", Some(&id));
    Ok(Json(DeleteQuizResponse { deleted: true, id }))
}

#[utoipa::path(
    tag = "Quizzes",
    post,
    path = "/api/v1/quizzes/import",
    operation_id = "import_quiz",
    summary = "Import a quiz from jovVix-compatible CSV or JSON text",
    request_body = ImportQuizRequest,
    responses(
        (status = 200, description = "Quiz imported", body = QuizDetailRecord),
        (status = 400, description = "Invalid CSV or JSON payload", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn import_quiz(
    State(state): State<AppState>,
    Json(req): Json<ImportQuizRequest>,
) -> Result<Json<QuizDetailRecord>, ApiError> {
    let title = validate_quiz_title(&req.title)?;
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let format = req.format.trim().to_ascii_lowercase();

    let questions: Vec<UpsertQuizQuestionInput> = match format.as_str() {
        "csv" => parse_quiz_csv_questions(&req.content).map_err(ApiError::BadRequest)?,
        "json" => serde_json::from_str::<Vec<UpsertQuizQuestionInput>>(&req.content)
            .map_err(|e| ApiError::BadRequest(format!("Invalid quiz JSON array: {e}")))?,
        _ => {
            return Err(ApiError::BadRequest(
                "Unsupported import format. Use 'csv' or 'json'.".to_string(),
            ));
        }
    };

    if questions.is_empty() {
        return Err(ApiError::BadRequest(
            "Imported payload produced zero questions.".to_string(),
        ));
    }

    let quiz_id = format!("quiz_{}", uuid::Uuid::new_v4().simple());
    let created = state
        .db
        .write(move |db| {
            let workspace_id = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            db.quizzes()
                .create_quiz(&CreateQuizParams {
                    id: &quiz_id,
                    workspace_id: &workspace_id,
                    title: &title,
                    description: req.description.trim(),
                    category: req.category.trim(),
                    difficulty: &req.difficulty,
                    source: &format,
                    questions: &questions,
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    emit_quiz_event(&state, "import", Some(&created.id));
    Ok(Json(created))
}

#[utoipa::path(
    tag = "Quizzes",
    post,
    path = "/api/v1/quizzes/{id}/attempts",
    operation_id = "submit_quiz_attempt",
    summary = "Submit a solo or mistake-review attempt and record spaced-review stats",
    params(("id" = String, Path, description = "Quiz identifier")),
    request_body = SubmitQuizAttemptRequest,
    responses(
        (status = 200, description = "Attempt graded", body = QuizAttemptResultRecord),
        (status = 404, description = "Quiz not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn submit_quiz_attempt(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SubmitQuizAttemptRequest>,
) -> Result<Json<QuizAttemptResultRecord>, ApiError> {
    if req.answers.is_empty() {
        return Err(ApiError::BadRequest(
            "Submit at least one response.".to_string(),
        ));
    }
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let result = state
        .db
        .write(move |db| {
            let workspace_id = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            db.quizzes()
                .submit_attempt(&id, &workspace_id, &req.mode, req.duration_ms, &req.answers)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?
        .ok_or_else(|| ApiError::NotFound("Quiz not found".to_string()))?;

    emit_quiz_event(&state, "attempt", Some(&result.attempt.quiz_id));
    Ok(Json(result))
}

#[utoipa::path(
    tag = "Quizzes",
    get,
    path = "/api/v1/quizzes/{id}/attempts",
    operation_id = "list_quiz_attempts",
    summary = "List past attempt history for a quiz",
    params(("id" = String, Path, description = "Quiz identifier")),
    responses(
        (status = 200, description = "Attempt history", body = Vec<QuizAttemptRecord>)
    )
)]
pub async fn list_quiz_attempts(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<QuizAttemptRecord>>, ApiError> {
    let items = state
        .db
        .read(move |db| {
            db.quizzes()
                .list_attempts(&id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(items))
}

#[utoipa::path(
    tag = "Quizzes",
    get,
    path = "/api/v1/quizzes/{id}/mistakes",
    operation_id = "list_quiz_mistakes",
    summary = "List previously missed questions due for review",
    params(("id" = String, Path, description = "Quiz identifier")),
    responses(
        (status = 200, description = "Missed questions", body = Vec<QuizQuestionRecord>)
    )
)]
pub async fn list_quiz_mistakes(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Vec<QuizQuestionRecord>>, ApiError> {
    let items = state
        .db
        .read(move |db| {
            db.quizzes()
                .list_mistakes(&id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(items))
}

#[utoipa::path(
    tag = "Quizzes",
    post,
    path = "/api/v1/quizzes/generate",
    operation_id = "generate_quiz_with_ai",
    summary = "Generate a quiz using local Ollama or an OpenAI-compatible key stored in Secret Store",
    request_body = GenerateQuizRequest,
    responses(
        (status = 200, description = "Generated quiz", body = QuizDetailRecord),
        (status = 400, description = "Invalid topic or provider error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn generate_quiz_with_ai(
    State(state): State<AppState>,
    Json(req): Json<GenerateQuizRequest>,
) -> Result<Json<QuizDetailRecord>, ApiError> {
    let topic = req.topic.trim().to_string();
    if topic.is_empty() {
        return Err(ApiError::BadRequest("Topic cannot be empty.".to_string()));
    }
    let count = req.count.clamp(1, 20);
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;

    let base_url = req
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("http://127.0.0.1:11434/v1")
        .trim_end_matches('/')
        .to_string();
    let model = req
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("llama3.2")
        .to_string();

    let api_key = if let Some(secret_name) = req
        .secret_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let store = SecretStore::for_data_dir(&state.config.data_dir);
        let map = store.load_all().map_err(ApiError::Internal)?;
        map.get(secret_name)
            .cloned()
            .ok_or_else(|| ApiError::NotFound(format!("Secret '{secret_name}' not found")))?
    } else {
        String::new()
    };

    let prompt = format!(
        "Create a {} question {} quiz about '{}' in {}. Return JSON ONLY: \
         {{\"title\":\"...\",\"description\":\"...\",\"questions\":[{{\"question\":\"...\",\"questionType\":\"single\",\"options\":[\"...\"],\"correctIndices\":[0],\"mediaType\":\"none\",\"mediaContent\":\"\",\"explanation\":\"...\",\"points\":1}}]}}.",
        count, req.difficulty, topic, req.language
    );

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(90))
        .build()
        .map_err(|e| ApiError::Internal(e.to_string()))?;

    let endpoint = format!("{base_url}/chat/completions");
    let mut use_json_format = true;
    let mut last_err = String::new();
    let mut content_text = String::new();

    for _attempt in 0..2 {
        let mut body = json!({
            "model": model,
            "temperature": 0.4,
            "messages": [
                { "role": "system", "content": "You generate accurate technical quiz JSON." },
                { "role": "user", "content": prompt }
            ]
        });
        if use_json_format {
            body["response_format"] = json!({ "type": "json_object" });
        }

        let mut builder = client.post(&endpoint).json(&body);
        if !api_key.is_empty() {
            builder = builder.bearer_auth(&api_key);
        }

        let resp = builder
            .send()
            .await
            .map_err(|e| ApiError::BadRequest(format!("Failed to call AI provider: {e}")))?;

        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if status.is_success() {
            let parsed: Value = serde_json::from_str(&text)
                .map_err(|e| ApiError::BadRequest(format!("Invalid provider response: {e}")))?;
            content_text = parsed["choices"][0]["message"]["content"]
                .as_str()
                .unwrap_or("")
                .trim()
                .to_string();
            break;
        }
        last_err = format!("Provider HTTP {status}: {text}");
        if (status.as_u16() == 400 || status.as_u16() == 422) && use_json_format {
            use_json_format = false;
            continue;
        }
        return Err(ApiError::BadRequest(last_err));
    }

    if content_text.is_empty() {
        return Err(ApiError::BadRequest(if last_err.is_empty() {
            "AI provider returned empty content.".to_string()
        } else {
            last_err
        }));
    }

    let cleaned = content_text
        .trim_start_matches("```json")
        .trim_start_matches("```")
        .trim_end_matches("```")
        .trim();

    #[derive(Deserialize)]
    struct GeneratedPayload {
        title: Option<String>,
        description: Option<String>,
        questions: Vec<UpsertQuizQuestionInput>,
    }

    let generated: GeneratedPayload = serde_json::from_str(cleaned).map_err(|e| {
        ApiError::BadRequest(format!(
            "Generated output did not match quiz JSON schema: {e}"
        ))
    })?;

    if generated.questions.is_empty() {
        return Err(ApiError::BadRequest(
            "AI returned zero usable questions.".to_string(),
        ));
    }

    let title = generated
        .title
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| topic.clone());
    let description = generated.description.unwrap_or_default();
    let quiz_id = format!("quiz_{}", uuid::Uuid::new_v4().simple());

    if !req.save {
        let workspace_id = requested_ws.unwrap_or_else(|| "ws_default".to_string());
        let questions = generated
            .questions
            .iter()
            .enumerate()
            .map(|(i, raw_q)| {
                let q = sanitize_question(raw_q);
                QuizQuestionRecord {
                    id: format!("preview_{i}"),
                    quiz_id: quiz_id.clone(),
                    order_no: i as i64,
                    question: q.question,
                    question_type: q.question_type,
                    options: q.options,
                    correct_indices: q.correct_indices,
                    media_type: q.media_type,
                    media_content: q.media_content,
                    explanation: q.explanation,
                    points: q.points,
                    duration_seconds: q.duration_seconds,
                    wrong_count: 0,
                    last_reviewed_at: None,
                    next_review_at: None,
                }
            })
            .collect();
        return Ok(Json(QuizDetailRecord {
            id: quiz_id,
            workspace_id,
            title,
            description,
            category: topic,
            difficulty: normalize_difficulty(&req.difficulty),
            source: "ai".to_string(),
            created_at: String::new(),
            updated_at: String::new(),
            questions,
        }));
    }

    let created = state
        .db
        .write(move |db| {
            let workspace_id = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            db.quizzes()
                .create_quiz(&CreateQuizParams {
                    id: &quiz_id,
                    workspace_id: &workspace_id,
                    title: &title,
                    description: &description,
                    category: &topic,
                    difficulty: &req.difficulty,
                    source: "ai",
                    questions: &generated.questions,
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    emit_quiz_event(&state, "generate", Some(&created.id));
    Ok(Json(created))
}
