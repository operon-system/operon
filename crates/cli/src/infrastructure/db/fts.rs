/// Build a safe SQLite FTS5 `MATCH` expression from free-form user search text.
/// Strips quote operators and connects tokenized terms with `AND` prefix matches
/// so punctuation like `-`, `:`, or unmatched quotes never fail FTS5 parsing.
pub fn build_fts5_match_query(raw: &str) -> Option<String> {
    let mut terms = Vec::new();
    for part in raw.split_whitespace() {
        let cleaned: String = part
            .chars()
            .filter(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
            .collect();
        if cleaned.chars().any(char::is_alphanumeric) {
            terms.push(format!("\"{cleaned}\"*"));
        }
    }
    if terms.is_empty() {
        None
    } else {
        Some(terms.join(" AND "))
    }
}

/// Extract concatenated plain text across all persisted TanStack AI message parts
/// so thread messages can be indexed cleanly in SQLite FTS5.
pub fn extract_chat_plain_text(state: &serde_json::Value) -> String {
    let mut chunks = Vec::new();
    let Some(messages) = state.get("messages").and_then(|v| v.as_array()) else {
        return String::new();
    };
    for msg in messages {
        if let Some(parts) = msg.get("parts").and_then(|v| v.as_array()) {
            for part in parts {
                match part.get("type").and_then(|t| t.as_str()) {
                    Some("text") => {
                        if let Some(text) = part.get("content").and_then(|c| c.as_str()) {
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                chunks.push(trimmed.to_string());
                            }
                        }
                    }
                    Some("tool-result") => {
                        if let Some(content) = part.get("content") {
                            let text = content
                                .as_str()
                                .map(str::to_string)
                                .unwrap_or_else(|| content.to_string());
                            let trimmed = text.trim();
                            if !trimmed.is_empty() {
                                chunks.push(trimmed.chars().take(1200).collect());
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if let Some(content) = msg.get("content").and_then(|c| c.as_str()) {
            let trimmed = content.trim();
            if !trimmed.is_empty() {
                chunks.push(trimmed.to_string());
            }
        }
    }
    chunks.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_fts5_query_sanitization() {
        assert_eq!(
            build_fts5_match_query("proxy-eu-04 \"broken:query\""),
            Some("\"proxy-eu-04\"* AND \"brokenquery\"*".to_string())
        );
        assert_eq!(build_fts5_match_query("   \"*--   "), None);
    }

    #[test]
    fn test_extract_chat_plain_text() {
        let state = json!({
            "messages": [
                { "role": "user", "parts": [{ "type": "text", "content": "Launch Research-EU" }] },
                { "role": "assistant", "parts": [{ "type": "tool-result", "content": { "ok": true } }, { "type": "text", "content": "Started session" }] }
            ]
        });
        let plain = extract_chat_plain_text(&state);
        assert!(plain.contains("Launch Research-EU"));
        assert!(plain.contains("Started session"));
    }
}
