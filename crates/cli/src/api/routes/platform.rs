use crate::AppState;
use crate::api::handlers::access_tokens::{
    create_access_token, delete_access_token, list_access_tokens, revoke_access_token,
};
use crate::api::handlers::chat::{
    add_chat_checkpoint, create_chat_thread, delete_chat_thread, get_chat_thread_state,
    get_chat_workspace, recall_chat_threads, save_chat_thread_state, update_chat_workspace,
};
use crate::api::handlers::memory::{
    create_workspace_memory, delete_workspace_memory, list_workspace_memories,
    update_workspace_memory,
};
use crate::api::handlers::quizzes::{
    create_quiz, delete_quiz, generate_quiz_with_ai, get_quiz, import_quiz, list_quiz_attempts,
    list_quiz_mistakes, list_quizzes, submit_quiz_attempt, update_quiz,
};
use crate::api::handlers::secrets::{delete_secret, get_secrets, list_credentials, set_secret};
use crate::api::handlers::skills::{
    delete_skill, get_skill, list_skills, save_skill, update_skill,
};
use crate::api::handlers::tasks::{
    batch_delete_tasks, bulk_update_tasks, create_task, delete_task, list_tasks, patch_task,
};
use axum::{
    Router,
    routing::{delete, get, patch, post, put},
};

pub fn router() -> Router<AppState> {
    Router::new()
        // Access Tokens — revocable Bearer keys stored as SHA-256 hashes in SQLite
        .route(
            "/access-tokens",
            get(list_access_tokens).post(create_access_token),
        )
        .route("/access-tokens/{id}/revoke", post(revoke_access_token))
        .route("/access-tokens/{id}", delete(delete_access_token))
        // Secret Store — local AES-256-GCM store
        .route("/secrets", get(get_secrets))
        .route(
            "/secrets/credentials",
            get(list_credentials).post(set_secret),
        )
        .route("/secrets/credentials/{name}", delete(delete_secret))
        // Tasks
        .route("/tasks", get(list_tasks).post(create_task))
        .route("/tasks/bulk", post(bulk_update_tasks))
        .route("/tasks/batch/delete", post(batch_delete_tasks))
        .route("/tasks/{id}", patch(patch_task).delete(delete_task))
        // Quizzes (offline-first personal knowledge practice)
        .route("/quizzes", get(list_quizzes).post(create_quiz))
        .route("/quizzes/import", post(import_quiz))
        .route("/quizzes/generate", post(generate_quiz_with_ai))
        .route(
            "/quizzes/{id}",
            get(get_quiz).put(update_quiz).delete(delete_quiz),
        )
        .route(
            "/quizzes/{id}/attempts",
            get(list_quiz_attempts).post(submit_quiz_attempt),
        )
        .route("/quizzes/{id}/mistakes", get(list_quiz_mistakes))
        // Chat, Skills & Memory
        .route(
            "/chat/workspace",
            get(get_chat_workspace).put(update_chat_workspace),
        )
        .route("/chat/threads", post(create_chat_thread))
        .route(
            "/chat/threads/{id}",
            get(get_chat_thread_state)
                .put(save_chat_thread_state)
                .delete(delete_chat_thread),
        )
        .route("/chat/threads/{id}/checkpoints", post(add_chat_checkpoint))
        .route("/chat/recall", get(recall_chat_threads))
        .route("/skills", get(list_skills).post(save_skill))
        .route(
            "/skills/{id}",
            get(get_skill).put(update_skill).delete(delete_skill),
        )
        .route(
            "/memory",
            get(list_workspace_memories).post(create_workspace_memory),
        )
        .route(
            "/memory/{id}",
            put(update_workspace_memory).delete(delete_workspace_memory),
        )
}
