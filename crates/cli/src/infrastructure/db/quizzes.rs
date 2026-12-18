use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizQuestionRecord {
    pub id: String,
    pub quiz_id: String,
    pub order_no: i64,
    pub question: String,
    pub question_type: String,
    pub options: Vec<String>,
    pub correct_indices: Vec<usize>,
    pub media_type: String,
    pub media_content: String,
    pub explanation: String,
    pub points: i64,
    pub duration_seconds: i64,
    pub wrong_count: i64,
    pub last_reviewed_at: Option<String>,
    pub next_review_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizSummaryRecord {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub difficulty: String,
    pub source: String,
    pub question_count: i64,
    pub mistakes_count: i64,
    pub attempt_count: i64,
    pub last_score_pct: Option<i64>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizDetailRecord {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub description: String,
    pub category: String,
    pub difficulty: String,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    pub questions: Vec<QuizQuestionRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertQuizQuestionInput {
    pub question: String,
    #[serde(default = "default_question_type")]
    pub question_type: String,
    pub options: Vec<String>,
    #[serde(default)]
    pub correct_indices: Vec<usize>,
    #[serde(default = "default_media_type")]
    pub media_type: String,
    #[serde(default)]
    pub media_content: String,
    #[serde(default)]
    pub explanation: String,
    #[serde(default = "default_points")]
    pub points: i64,
    #[serde(default = "default_duration_seconds")]
    pub duration_seconds: i64,
}

fn default_question_type() -> String {
    "single".to_string()
}

fn default_media_type() -> String {
    "none".to_string()
}

fn default_points() -> i64 {
    1
}

fn default_duration_seconds() -> i64 {
    45
}

#[derive(Debug, Clone)]
pub struct CreateQuizParams<'a> {
    pub id: &'a str,
    pub workspace_id: &'a str,
    pub title: &'a str,
    pub description: &'a str,
    pub category: &'a str,
    pub difficulty: &'a str,
    pub source: &'a str,
    pub questions: &'a [UpsertQuizQuestionInput],
}

#[derive(Debug, Clone)]
pub struct UpdateQuizParams<'a> {
    pub title: Option<&'a str>,
    pub description: Option<&'a str>,
    pub category: Option<&'a str>,
    pub difficulty: Option<&'a str>,
    pub questions: Option<&'a [UpsertQuizQuestionInput]>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizResponseInput {
    pub question_id: String,
    pub selected_indices: Vec<usize>,
    #[serde(default)]
    pub response_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizAttemptRecord {
    pub id: String,
    pub quiz_id: String,
    pub workspace_id: String,
    pub mode: String,
    pub total_questions: i64,
    pub correct_count: i64,
    pub score: i64,
    pub max_score: i64,
    pub accuracy_pct: i64,
    pub duration_ms: i64,
    pub started_at: String,
    pub completed_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizResponseDetailRecord {
    pub question_id: String,
    pub question: String,
    pub options: Vec<String>,
    pub selected_indices: Vec<usize>,
    pub correct_indices: Vec<usize>,
    pub is_correct: bool,
    pub explanation: String,
    pub points_earned: i64,
    pub max_points: i64,
    pub response_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct QuizAttemptResultRecord {
    pub attempt: QuizAttemptRecord,
    pub responses: Vec<QuizResponseDetailRecord>,
}

pub fn normalize_question_type(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "multi" | "multiple" | "multiple answer" => "multi".to_string(),
        "survey" => "survey".to_string(),
        _ => "single".to_string(),
    }
}

pub fn normalize_difficulty(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "easy" => "easy".to_string(),
        "hard" => "hard".to_string(),
        _ => "medium".to_string(),
    }
}

pub fn normalize_media_type(raw: &str) -> String {
    match raw.trim().to_ascii_lowercase().as_str() {
        "code" => "code".to_string(),
        "image" | "image_data" => "image_data".to_string(),
        _ => "none".to_string(),
    }
}

pub fn sanitize_question(input: &UpsertQuizQuestionInput) -> UpsertQuizQuestionInput {
    let q_type = normalize_question_type(&input.question_type);
    let options: Vec<String> = input
        .options
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(5)
        .collect();
    let max_idx = options.len();

    let mut indices = BTreeSet::new();
    for &idx in &input.correct_indices {
        if idx < max_idx {
            indices.insert(idx);
        }
    }
    if q_type == "survey" && indices.is_empty() && max_idx > 0 {
        for idx in 0..max_idx {
            indices.insert(idx);
        }
    } else if indices.is_empty() && max_idx > 0 {
        indices.insert(0);
    }

    UpsertQuizQuestionInput {
        question: input.question.trim().to_string(),
        question_type: q_type,
        options,
        correct_indices: indices.into_iter().collect(),
        media_type: normalize_media_type(&input.media_type),
        media_content: input.media_content.trim().to_string(),
        explanation: input.explanation.trim().to_string(),
        points: input.points.clamp(1, 20),
        duration_seconds: input.duration_seconds.clamp(10, 600),
    }
}

/// Parses RFC-4180 CSV text into rows of columns (supporting quoted multiline cells and `""` escapes).
pub fn parse_csv_rows(raw: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut in_quotes = false;
    let mut chars = raw.trim_start_matches('\u{feff}').chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                cell.push(ch);
            }
        } else {
            match ch {
                '"' if cell.is_empty() => in_quotes = true,
                ',' => {
                    row.push(cell.trim().to_string());
                    cell.clear();
                }
                '\r' => {
                    if chars.peek() == Some(&'\n') {
                        chars.next();
                    }
                    row.push(cell.trim().to_string());
                    cell.clear();
                    if row.iter().any(|s| !s.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                '\n' => {
                    row.push(cell.trim().to_string());
                    cell.clear();
                    if row.iter().any(|s| !s.is_empty()) {
                        rows.push(std::mem::take(&mut row));
                    } else {
                        row.clear();
                    }
                }
                _ => cell.push(ch),
            }
        }
    }

    if !cell.is_empty() || !row.is_empty() {
        row.push(cell.trim().to_string());
        if row.iter().any(|s| !s.is_empty()) {
            rows.push(row);
        }
    }
    rows
}

/// Parses CSV text matching either jovVix 12-column headers or standard quiz CSV headers.
pub fn parse_quiz_csv_questions(
    csv_text: &str,
) -> std::result::Result<Vec<UpsertQuizQuestionInput>, String> {
    let rows = parse_csv_rows(csv_text);
    if rows.len() < 2 {
        return Err("CSV must include a header row and at least one question row.".to_string());
    }

    let headers: HashMap<String, usize> = rows[0]
        .iter()
        .enumerate()
        .map(|(i, h)| (h.trim().to_ascii_lowercase(), i))
        .collect();

    let cell_at = |r: &[String], keys: &[&str]| -> String {
        for key in keys {
            if let Some(&idx) = headers.get(*key) {
                return r.get(idx).cloned().unwrap_or_default();
            }
        }
        String::new()
    };

    let mut parsed = Vec::new();
    for (row_idx, row) in rows.iter().skip(1).enumerate() {
        let question = cell_at(row, &["question text", "question", "prompt"]);
        if question.trim().is_empty() {
            continue;
        }
        let q_type = cell_at(row, &["question type", "type"]);
        let points_raw = cell_at(row, &["points", "score"]);
        let points = points_raw.parse::<i64>().unwrap_or(1);

        let mut options = Vec::new();
        for n in 1..=5 {
            let key = format!("option {n}");
            let alt = format!("option_{n}");
            let val = cell_at(row, &[&key, &alt]);
            if !val.trim().is_empty() {
                options.push(val);
            }
        }
        if options.len() < 2 {
            return Err(format!(
                "Row {} has fewer than 2 non-empty options.",
                row_idx + 2
            ));
        }

        let ans_raw = cell_at(row, &["correct answer", "answer", "correct_answers"]);
        let correct_indices: Vec<usize> = ans_raw
            .split(['|', ',', ';'])
            .filter_map(|part| part.trim().parse::<usize>().ok())
            .filter_map(|one_based| one_based.checked_sub(1))
            .filter(|&zero_based| zero_based < options.len())
            .collect();

        let q_media = cell_at(row, &["question media", "question_media", "media"]);
        let resource = cell_at(row, &["resource", "explanation", "rationale"]);

        let (media_type, media_content, explanation) = if q_media.starts_with("data:image/") {
            ("image_data".to_string(), q_media, resource)
        } else if q_media.is_empty() {
            ("none".to_string(), String::new(), resource)
        } else {
            ("code".to_string(), q_media, resource)
        };

        parsed.push(sanitize_question(&UpsertQuizQuestionInput {
            question,
            question_type: q_type,
            options,
            correct_indices,
            media_type,
            media_content,
            explanation,
            points,
            duration_seconds: 45,
        }));
    }

    if parsed.is_empty() {
        return Err("No valid question rows found in CSV.".to_string());
    }
    Ok(parsed)
}

fn map_question_row(row: &rusqlite::Row<'_>) -> Result<QuizQuestionRecord> {
    let options_raw: String = row.get(5)?;
    let correct_raw: String = row.get(6)?;
    let options: Vec<String> = serde_json::from_str(&options_raw).unwrap_or_default();
    let correct_indices: Vec<usize> = serde_json::from_str(&correct_raw).unwrap_or_default();

    Ok(QuizQuestionRecord {
        id: row.get(0)?,
        quiz_id: row.get(1)?,
        order_no: row.get(2)?,
        question: row.get(3)?,
        question_type: row.get(4)?,
        options,
        correct_indices,
        media_type: row.get(7)?,
        media_content: row.get(8)?,
        explanation: row.get(9)?,
        points: row.get(10)?,
        duration_seconds: row.get(11)?,
        wrong_count: row.get(12)?,
        last_reviewed_at: row.get(13)?,
        next_review_at: row.get(14)?,
    })
}

pub struct SqliteQuizRepository<'a> {
    pub conn: &'a Connection,
}

impl<'a> SqliteQuizRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list_quizzes(
        &self,
        workspace_id: Option<&str>,
        search: Option<&str>,
    ) -> Result<Vec<QuizSummaryRecord>> {
        let mut conditions = Vec::new();
        let mut param_values: Vec<Box<dyn rusqlite::ToSql>> = Vec::new();

        if let Some(ws) = workspace_id.map(str::trim).filter(|s| !s.is_empty()) {
            conditions.push("q.workspace_id = ?");
            param_values.push(Box::new(ws.to_string()));
        }
        if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
            conditions.push("(LOWER(q.title) LIKE ? OR LOWER(q.description) LIKE ? OR LOWER(q.category) LIKE ?)");
            let pattern = format!("%{}%", q.to_lowercase());
            param_values.push(Box::new(pattern.clone()));
            param_values.push(Box::new(pattern.clone()));
            param_values.push(Box::new(pattern));
        }

        let mut sql = String::from(
            "SELECT
                q.id,
                q.workspace_id,
                q.title,
                q.description,
                q.category,
                q.difficulty,
                q.source,
                (SELECT COUNT(*) FROM quiz_questions qq WHERE qq.quiz_id = q.id) AS question_count,
                (SELECT COUNT(*) FROM quiz_questions qq WHERE qq.quiz_id = q.id AND qq.wrong_count > 0) AS mistakes_count,
                (SELECT COUNT(*) FROM quiz_attempts qa WHERE qa.quiz_id = q.id) AS attempt_count,
                (
                    SELECT CASE
                        WHEN qa.max_score > 0 THEN ROUND(qa.score * 100.0 / qa.max_score)
                        ELSE NULL
                    END
                    FROM quiz_attempts qa
                    WHERE qa.quiz_id = q.id
                    ORDER BY qa.completed_at DESC, qa.rowid DESC
                    LIMIT 1
                ) AS last_score_pct,
                q.created_at,
                q.updated_at
             FROM quizzes q",
        );

        if !conditions.is_empty() {
            sql.push_str(" WHERE ");
            sql.push_str(&conditions.join(" AND "));
        }
        sql.push_str(" ORDER BY q.updated_at DESC, q.rowid DESC");

        let mut stmt = self.conn.prepare(&sql)?;
        let params_refs: Vec<&dyn rusqlite::ToSql> =
            param_values.iter().map(|v| v.as_ref()).collect();
        let rows = stmt
            .query_map(params_refs.as_slice(), |row| {
                let last_pct_f: Option<f64> = row.get(10)?;
                Ok(QuizSummaryRecord {
                    id: row.get(0)?,
                    workspace_id: row.get(1)?,
                    title: row.get(2)?,
                    description: row.get(3)?,
                    category: row.get(4)?,
                    difficulty: row.get(5)?,
                    source: row.get(6)?,
                    question_count: row.get(7)?,
                    mistakes_count: row.get(8)?,
                    attempt_count: row.get(9)?,
                    last_score_pct: last_pct_f.map(|v| v.round() as i64),
                    created_at: row.get(11)?,
                    updated_at: row.get(12)?,
                })
            })?
            .collect::<Result<Vec<_>>>()?;

        Ok(rows)
    }

    pub fn get_quiz(&self, id: &str) -> Result<Option<QuizDetailRecord>> {
        let header = self
            .conn
            .query_row(
                "SELECT id, workspace_id, title, description, category, difficulty, source, created_at, updated_at
                 FROM quizzes WHERE id = ?1",
                [id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, String>(8)?,
                    ))
                },
            )
            .optional()?;

        let Some((
            qid,
            workspace_id,
            title,
            description,
            category,
            difficulty,
            source,
            created_at,
            updated_at,
        )) = header
        else {
            return Ok(None);
        };

        let mut stmt = self.conn.prepare(
            "SELECT id, quiz_id, order_no, question, question_type, options, correct_indices,
                    media_type, media_content, explanation, points, duration_seconds,
                    wrong_count, last_reviewed_at, next_review_at
             FROM quiz_questions
             WHERE quiz_id = ?1
             ORDER BY order_no ASC, rowid ASC",
        )?;
        let questions = stmt
            .query_map([&qid], map_question_row)?
            .collect::<Result<Vec<_>>>()?;

        Ok(Some(QuizDetailRecord {
            id: qid,
            workspace_id,
            title,
            description,
            category,
            difficulty,
            source,
            created_at,
            updated_at,
            questions,
        }))
    }

    pub fn create_quiz(&self, rec: &CreateQuizParams<'_>) -> Result<QuizDetailRecord> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO quizzes (id, workspace_id, title, description, category, difficulty, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                rec.id,
                rec.workspace_id,
                rec.title,
                rec.description,
                rec.category,
                normalize_difficulty(rec.difficulty),
                rec.source,
            ],
        )?;

        for (idx, raw_q) in rec.questions.iter().enumerate() {
            let q = sanitize_question(raw_q);
            let q_id = format!("qq_{}", uuid::Uuid::new_v4().simple());
            let options_json =
                serde_json::to_string(&q.options).unwrap_or_else(|_| "[]".to_string());
            let correct_json =
                serde_json::to_string(&q.correct_indices).unwrap_or_else(|_| "[0]".to_string());
            tx.execute(
                "INSERT INTO quiz_questions (
                    id, quiz_id, order_no, question, question_type, options, correct_indices,
                    media_type, media_content, explanation, points, duration_seconds
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    q_id,
                    rec.id,
                    idx as i64,
                    q.question,
                    q.question_type,
                    options_json,
                    correct_json,
                    q.media_type,
                    q.media_content,
                    q.explanation,
                    q.points,
                    q.duration_seconds,
                ],
            )?;
        }

        tx.commit()?;
        self.get_quiz(rec.id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn update_quiz(
        &self,
        id: &str,
        patch: &UpdateQuizParams<'_>,
    ) -> Result<Option<QuizDetailRecord>> {
        if self.get_quiz(id)?.is_none() {
            return Ok(None);
        }

        let tx = self.conn.unchecked_transaction()?;
        if let Some(title) = patch.title {
            tx.execute(
                "UPDATE quizzes SET title = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![title, id],
            )?;
        }
        if let Some(desc) = patch.description {
            tx.execute(
                "UPDATE quizzes SET description = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![desc, id],
            )?;
        }
        if let Some(category) = patch.category {
            tx.execute(
                "UPDATE quizzes SET category = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![category, id],
            )?;
        }
        if let Some(difficulty) = patch.difficulty {
            tx.execute(
                "UPDATE quizzes SET difficulty = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![normalize_difficulty(difficulty), id],
            )?;
        }
        if let Some(questions) = patch.questions {
            tx.execute("DELETE FROM quiz_questions WHERE quiz_id = ?1", [id])?;
            for (idx, raw_q) in questions.iter().enumerate() {
                let q = sanitize_question(raw_q);
                let q_id = format!("qq_{}", uuid::Uuid::new_v4().simple());
                let options_json =
                    serde_json::to_string(&q.options).unwrap_or_else(|_| "[]".to_string());
                let correct_json =
                    serde_json::to_string(&q.correct_indices).unwrap_or_else(|_| "[0]".to_string());
                tx.execute(
                    "INSERT INTO quiz_questions (
                        id, quiz_id, order_no, question, question_type, options, correct_indices,
                        media_type, media_content, explanation, points, duration_seconds
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                    params![
                        q_id,
                        id,
                        idx as i64,
                        q.question,
                        q.question_type,
                        options_json,
                        correct_json,
                        q.media_type,
                        q.media_content,
                        q.explanation,
                        q.points,
                        q.duration_seconds,
                    ],
                )?;
            }
            tx.execute(
                "UPDATE quizzes SET updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
                [id],
            )?;
        }
        tx.commit()?;
        self.get_quiz(id)
    }

    pub fn delete_quiz(&self, id: &str) -> Result<bool> {
        let affected = self
            .conn
            .execute("DELETE FROM quizzes WHERE id = ?1", [id])?;
        Ok(affected > 0)
    }

    pub fn list_mistakes(&self, quiz_id: &str) -> Result<Vec<QuizQuestionRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, quiz_id, order_no, question, question_type, options, correct_indices,
                    media_type, media_content, explanation, points, duration_seconds,
                    wrong_count, last_reviewed_at, next_review_at
             FROM quiz_questions
             WHERE quiz_id = ?1 AND wrong_count > 0
             ORDER BY wrong_count DESC, order_no ASC",
        )?;
        stmt.query_map([quiz_id], map_question_row)?
            .collect::<Result<Vec<_>>>()
    }

    pub fn list_attempts(&self, quiz_id: &str) -> Result<Vec<QuizAttemptRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, quiz_id, workspace_id, mode, total_questions, correct_count,
                    score, max_score, duration_ms, started_at, completed_at
             FROM quiz_attempts
             WHERE quiz_id = ?1
             ORDER BY completed_at DESC, rowid DESC
             LIMIT 30",
        )?;
        stmt.query_map([quiz_id], |row| {
            let score: i64 = row.get(6)?;
            let max_score: i64 = row.get(7)?;
            let accuracy_pct = if max_score > 0 {
                ((score * 100) as f64 / max_score as f64).round() as i64
            } else {
                0
            };
            Ok(QuizAttemptRecord {
                id: row.get(0)?,
                quiz_id: row.get(1)?,
                workspace_id: row.get(2)?,
                mode: row.get(3)?,
                total_questions: row.get(4)?,
                correct_count: row.get(5)?,
                score,
                max_score,
                accuracy_pct,
                duration_ms: row.get(8)?,
                started_at: row.get(9)?,
                completed_at: row.get(10)?,
            })
        })?
        .collect::<Result<Vec<_>>>()
    }

    pub fn submit_attempt(
        &self,
        quiz_id: &str,
        workspace_id: &str,
        mode: &str,
        duration_ms: i64,
        answers: &[QuizResponseInput],
    ) -> Result<Option<QuizAttemptResultRecord>> {
        let Some(quiz) = self.get_quiz(quiz_id)? else {
            return Ok(None);
        };

        let question_map: HashMap<String, &QuizQuestionRecord> =
            quiz.questions.iter().map(|q| (q.id.clone(), q)).collect();

        let attempt_id = format!("qa_{}", uuid::Uuid::new_v4().simple());
        let normalized_mode = if mode.trim().eq_ignore_ascii_case("review_mistakes") {
            "review_mistakes"
        } else {
            "solo"
        };

        let mut total_questions = 0i64;
        let mut correct_count = 0i64;
        let mut score = 0i64;
        let mut max_score = 0i64;
        let mut details = Vec::new();

        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO quiz_attempts (
                id, quiz_id, workspace_id, mode, total_questions, correct_count, score, max_score, duration_ms
             ) VALUES (?1, ?2, ?3, ?4, 0, 0, 0, 0, ?5)",
            params![attempt_id, quiz_id, workspace_id, normalized_mode, duration_ms.max(0)],
        )?;

        for ans in answers {
            let Some(q) = question_map.get(&ans.question_id) else {
                continue;
            };
            total_questions += 1;
            max_score += q.points;

            let selected_set: BTreeSet<usize> = ans
                .selected_indices
                .iter()
                .copied()
                .filter(|&idx| idx < q.options.len())
                .collect();
            let selected_vec: Vec<usize> = selected_set.iter().copied().collect();

            let is_correct = if q.question_type == "survey" {
                !selected_set.is_empty()
            } else {
                let expected_set: BTreeSet<usize> = q.correct_indices.iter().copied().collect();
                !expected_set.is_empty() && selected_set == expected_set
            };

            let points_earned = if is_correct { q.points } else { 0 };
            if is_correct {
                correct_count += 1;
                score += q.points;
                tx.execute(
                    "UPDATE quiz_questions
                     SET wrong_count = MAX(0, wrong_count - 1),
                         last_reviewed_at = CURRENT_TIMESTAMP,
                         next_review_at = CASE WHEN wrong_count <= 1 THEN NULL ELSE datetime('now', '+3 days') END
                     WHERE id = ?1",
                    [&q.id],
                )?;
            } else {
                tx.execute(
                    "UPDATE quiz_questions
                     SET wrong_count = wrong_count + 1,
                         last_reviewed_at = CURRENT_TIMESTAMP,
                         next_review_at = datetime('now', '+1 day')
                     WHERE id = ?1",
                    [&q.id],
                )?;
            }

            let resp_id = format!("qr_{}", uuid::Uuid::new_v4().simple());
            let selected_json =
                serde_json::to_string(&selected_vec).unwrap_or_else(|_| "[]".to_string());
            tx.execute(
                "INSERT INTO quiz_responses (id, attempt_id, question_id, selected_indices, is_correct, response_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    resp_id,
                    attempt_id,
                    q.id,
                    selected_json,
                    i64::from(is_correct),
                    ans.response_ms.max(0),
                ],
            )?;

            details.push(QuizResponseDetailRecord {
                question_id: q.id.clone(),
                question: q.question.clone(),
                options: q.options.clone(),
                selected_indices: selected_vec,
                correct_indices: q.correct_indices.clone(),
                is_correct,
                explanation: q.explanation.clone(),
                points_earned,
                max_points: q.points,
                response_ms: ans.response_ms.max(0),
            });
        }

        tx.execute(
            "UPDATE quiz_attempts
             SET total_questions = ?1, correct_count = ?2, score = ?3, max_score = ?4,
                 completed_at = CURRENT_TIMESTAMP
             WHERE id = ?5",
            params![total_questions, correct_count, score, max_score, attempt_id],
        )?;
        tx.commit()?;

        let attempt = self
            .list_attempts(quiz_id)?
            .into_iter()
            .find(|a| a.id == attempt_id)
            .ok_or(rusqlite::Error::QueryReturnedNoRows)?;

        Ok(Some(QuizAttemptResultRecord {
            attempt,
            responses: details,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::OperonDb;

    #[test]
    fn test_parse_jovvix_csv_and_submit_attempt_mistake_cycle() {
        let csv_data = "\
Question Text,Question Type,Points,Option 1,Option 2,Option 3,Option 4,Option 5,Correct Answer,Question Media,Option Media,Resource
Which Rust primitive awaits multiple futures concurrently,single answer,2,tokio::select!,std::thread::sleep,Box::leak,,,1,tokio::select! { _ = rx.recv() => {} },,tokio::select! polls multiple branches without spawning threads.
Select all valid isolation layers,survey,1,Folder,Cookies,Device seed,,,1|2|3,,,Separate folders keep sessions isolated.
";

        let questions = parse_quiz_csv_questions(csv_data).expect("valid CSV");
        assert_eq!(questions.len(), 2);
        assert_eq!(questions[0].question_type, "single");
        assert_eq!(questions[0].correct_indices, vec![0]);
        assert_eq!(questions[0].media_type, "code");
        assert!(questions[0].media_content.contains("tokio::select!"));
        assert_eq!(
            questions[0].explanation,
            "tokio::select! polls multiple branches without spawning threads."
        );
        assert_eq!(questions[1].question_type, "survey");
        assert_eq!(questions[1].correct_indices, vec![0, 1, 2]);

        let db = OperonDb::new_in_memory().unwrap();
        let created = db
            .quizzes()
            .create_quiz(&CreateQuizParams {
                id: "quiz_rust_1",
                workspace_id: "ws_default",
                title: "Rust Async Check",
                description: "Offline self test",
                category: "rust",
                difficulty: "medium",
                source: "csv",
                questions: &questions,
            })
            .unwrap();
        assert_eq!(created.questions.len(), 2);

        // Attempt 1: answer Q1 wrong (index 1) and Q2 valid (index 0)
        let first = db
            .quizzes()
            .submit_attempt(
                "quiz_rust_1",
                "ws_default",
                "solo",
                12_000,
                &[
                    QuizResponseInput {
                        question_id: created.questions[0].id.clone(),
                        selected_indices: vec![1],
                        response_ms: 4000,
                    },
                    QuizResponseInput {
                        question_id: created.questions[1].id.clone(),
                        selected_indices: vec![0],
                        response_ms: 3000,
                    },
                ],
            )
            .unwrap()
            .expect("attempt saved");

        assert_eq!(first.attempt.correct_count, 1);
        assert_eq!(first.attempt.score, 1);
        assert_eq!(first.attempt.max_score, 3);
        assert_eq!(first.attempt.accuracy_pct, 33);

        let mistakes = db.quizzes().list_mistakes("quiz_rust_1").unwrap();
        assert_eq!(mistakes.len(), 1);
        assert_eq!(mistakes[0].id, created.questions[0].id);
        assert_eq!(mistakes[0].wrong_count, 1);

        // Attempt 2: review_mistakes fixes Q1
        let second = db
            .quizzes()
            .submit_attempt(
                "quiz_rust_1",
                "ws_default",
                "review_mistakes",
                5_000,
                &[QuizResponseInput {
                    question_id: created.questions[0].id.clone(),
                    selected_indices: vec![0],
                    response_ms: 2500,
                }],
            )
            .unwrap()
            .expect("review attempt saved");
        assert_eq!(second.attempt.correct_count, 1);
        assert_eq!(second.attempt.accuracy_pct, 100);

        let remaining_mistakes = db.quizzes().list_mistakes("quiz_rust_1").unwrap();
        assert!(remaining_mistakes.is_empty());

        assert!(db.quizzes().delete_quiz("quiz_rust_1").unwrap());
        assert!(db.quizzes().get_quiz("quiz_rust_1").unwrap().is_none());
    }
}
