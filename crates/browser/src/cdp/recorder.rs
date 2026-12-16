use super::stealth::StealthEngine;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// A single DOM interaction captured in the Chromium Isolated World.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecordedActionEvent {
    pub kind: String,
    pub url: String,
    pub selector: String,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub text_preview: String,
    #[serde(default)]
    pub input_type: Option<String>,
    #[serde(default)]
    pub is_sensitive: bool,
    #[serde(default)]
    pub value_preview: Option<String>,
    #[serde(default)]
    pub timestamp_ms: u64,
}

/// Compact representation of an interactive visible element for AI self-healing.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DomSnapshotElement {
    pub tag: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub aria_label: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub placeholder: String,
    pub primary_selector: String,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    #[serde(default)]
    pub is_sensitive: bool,
}

/// Redacted page summary used strictly for offline/AI selector recovery.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DomSnapshot {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub elements: Vec<DomSnapshotElement>,
}

/// Isolated World CDP recorder and compact DOM extractor.
pub struct RecorderEngine {
    stealth: Arc<StealthEngine>,
}

impl RecorderEngine {
    pub fn new(stealth: Arc<StealthEngine>) -> Self {
        Self { stealth }
    }

    /// Installs or resets a non-intrusive Isolated World event capture hook on the active tab.
    pub async fn install_recorder(&self) -> Result<(), String> {
        let script = r#"(() => {
            if (window.__operonRecorderState && window.__operonRecorderState.active) {
                return { ok: true, alreadyActive: true };
            }

            const cssEscape = (v) => (window.CSS && typeof window.CSS.escape === 'function')
                ? window.CSS.escape(v)
                : String(v).replace(/[^a-zA-Z0-9_-]/g, '\\$&');

            const isDynamicId = (id) => {
                if (!id || id.length > 48) return true;
                return /\d{5,}|^[0-9]|^:r[0-9a-z]+:$/i.test(id);
            };

            const buildCssPath = (el) => {
                const parts = [];
                let cur = el;
                for (let depth = 0; cur && cur.nodeType === 1 && depth < 5; depth++) {
                    const tag = cur.tagName.toLowerCase();
                    if (cur.id && !isDynamicId(cur.id)) {
                        parts.unshift('#' + cssEscape(cur.id));
                        break;
                    }
                    let nth = 1;
                    let sib = cur.previousElementSibling;
                    while (sib) {
                        if (sib.tagName === cur.tagName) nth++;
                        sib = sib.previousElementSibling;
                    }
                    parts.unshift(nth > 1 ? `${tag}:nth-of-type(${nth})` : tag);
                    cur = cur.parentElement;
                }
                return parts.join(' > ');
            };

            const buildCandidates = (el) => {
                const list = [];
                const push = (sel) => {
                    if (sel && !list.includes(sel)) list.push(sel);
                };
                const tag = el.tagName.toLowerCase();
                const testId = el.getAttribute('data-testid') || el.getAttribute('data-test') || el.getAttribute('data-qa');
                if (testId) push(`[data-testid="${testId.replace(/"/g, '\\"')}"]`);

                const aria = (el.getAttribute('aria-label') || '').trim();
                if (aria && aria.length <= 64) {
                    push(`${tag}[aria-label="${aria.replace(/"/g, '\\"')}"]`);
                }

                if (el.id && !isDynamicId(el.id)) {
                    push('#' + cssEscape(el.id));
                }

                const name = (el.getAttribute('name') || '').trim();
                if (name && name.length <= 48) {
                    push(`${tag}[name="${name.replace(/"/g, '\\"')}"]`);
                }

                const placeholder = (el.getAttribute('placeholder') || '').trim();
                if (placeholder && placeholder.length <= 48) {
                    push(`${tag}[placeholder="${placeholder.replace(/"/g, '\\"')}"]`);
                }

                const text = (el.innerText || el.textContent || '').replace(/\s+/g, ' ').trim();
                if (text && text.length >= 2 && text.length <= 40 && ['button', 'a', 'span', 'div'].includes(tag)) {
                    const safeText = text.replace(/'/g, "");
                    if (safeText) push(`//${tag}[contains(normalize-space(.), '${safeText}')]`);
                }

                push(buildCssPath(el));
                return { primary: list[0] || tag, fallbacks: list.slice(1, 5) };
            };

            const isSensitiveEl = (el) => {
                const t = (el.getAttribute('type') || '').toLowerCase();
                const hint = [
                    el.getAttribute('name') || '',
                    el.getAttribute('id') || '',
                    el.getAttribute('autocomplete') || '',
                    el.getAttribute('aria-label') || '',
                    el.getAttribute('placeholder') || '',
                ].join(' ').toLowerCase();
                return t === 'password' || /(pass|pwd|secret|token|otp|pin|cvv|api[-_]?key|auth)/i.test(hint);
            };

            const state = {
                active: true,
                events: [],
                pushEvent(ev) {
                    if (this.events.length >= 200) this.events.shift();
                    this.events.push(ev);
                },
                onClick(e) {
                    if (!state.active) return;
                    const target = e.target && e.target.closest
                        ? e.target.closest('button, a, input, select, textarea, [role="button"], [role="link"], [contenteditable="true"]') || e.target
                        : e.target;
                    if (!target || target.nodeType !== 1) return;
                    const { primary, fallbacks } = buildCandidates(target);
                    const text = (target.innerText || target.getAttribute('aria-label') || '').replace(/\s+/g, ' ').trim().slice(0, 80);
                    state.pushEvent({
                        kind: 'click',
                        url: location.href,
                        selector: primary,
                        fallbacks,
                        tag: target.tagName.toLowerCase(),
                        textPreview: text,
                        inputType: target.getAttribute('type'),
                        isSensitive: isSensitiveEl(target),
                        valuePreview: null,
                        timestampMs: Date.now(),
                    });
                },
                onChange(e) {
                    if (!state.active) return;
                    const target = e.target;
                    if (!target || target.nodeType !== 1) return;
                    const sensitive = isSensitiveEl(target);
                    const { primary, fallbacks } = buildCandidates(target);
                    const rawVal = target.isContentEditable ? (target.innerText || '') : (target.value || '');
                    state.pushEvent({
                        kind: 'input',
                        url: location.href,
                        selector: primary,
                        fallbacks,
                        tag: target.tagName.toLowerCase(),
                        textPreview: (target.getAttribute('aria-label') || target.getAttribute('placeholder') || '').trim().slice(0, 80),
                        inputType: target.getAttribute('type'),
                        isSensitive: sensitive,
                        valuePreview: sensitive ? '[REDACTED]' : String(rawVal).slice(0, 200),
                        timestampMs: Date.now(),
                    });
                },
                onSubmit(e) {
                    if (!state.active) return;
                    const target = e.target;
                    if (!target || target.nodeType !== 1) return;
                    const { primary, fallbacks } = buildCandidates(target);
                    state.pushEvent({
                        kind: 'submit',
                        url: location.href,
                        selector: primary,
                        fallbacks,
                        tag: target.tagName.toLowerCase(),
                        textPreview: 'form submit',
                        inputType: null,
                        isSensitive: true,
                        valuePreview: null,
                        timestampMs: Date.now(),
                    });
                }
            };

            document.addEventListener('click', state.onClick, true);
            document.addEventListener('change', state.onChange, true);
            document.addEventListener('submit', state.onSubmit, true);
            window.__operonRecorderState = state;
            return { ok: true, alreadyActive: false };
        })()"#;

        let val = self.stealth.evaluate_isolated(script).await?;
        if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
            Ok(())
        } else {
            Err("Failed to attach Isolated World recorder hook".to_string())
        }
    }

    /// Drains pending recorded actions without stopping the active listener.
    pub async fn poll_recorded_events(&self) -> Result<Vec<RecordedActionEvent>, String> {
        let script = r#"(() => {
            const st = window.__operonRecorderState;
            if (!st || !Array.isArray(st.events)) return [];
            return st.events.splice(0, st.events.length);
        })()"#;

        let val = self.stealth.evaluate_isolated(script).await?;
        let raw: Vec<RecordedActionEvent> = serde_json::from_value(val)
            .map_err(|e| format!("Failed to decode recorded events: {}", e))?;
        Ok(raw.into_iter().map(sanitize_recorded_event).collect())
    }

    /// Stops recording, removes document capture listeners, and drains any remaining events.
    pub async fn stop_recorder(&self) -> Result<Vec<RecordedActionEvent>, String> {
        let script = r#"(() => {
            const st = window.__operonRecorderState;
            if (!st) return [];
            st.active = false;
            document.removeEventListener('click', st.onClick, true);
            document.removeEventListener('change', st.onChange, true);
            document.removeEventListener('submit', st.onSubmit, true);
            const drained = Array.isArray(st.events) ? st.events.splice(0, st.events.length) : [];
            delete window.__operonRecorderState;
            return drained;
        })()"#;

        let val = self.stealth.evaluate_isolated(script).await?;
        let raw: Vec<RecordedActionEvent> = serde_json::from_value(val)
            .map_err(|e| format!("Failed to decode final recorded events: {}", e))?;
        Ok(raw.into_iter().map(sanitize_recorded_event).collect())
    }

    /// Collects a compact, secret-redacted DOM snapshot of interactive controls for recovery.
    pub async fn extract_accessible_dom_snippet(
        &self,
        max_elements: usize,
    ) -> Result<DomSnapshot, String> {
        let cap = max_elements.clamp(5, 120);
        let script = format!(
            r#"(() => {{
                const cssEscape = (v) => (window.CSS && typeof window.CSS.escape === 'function')
                    ? window.CSS.escape(v)
                    : String(v).replace(/[^a-zA-Z0-9_-]/g, '\\$&');
                const isDynamicId = (id) => !id || id.length > 48 || /\d{{5,}}|^[0-9]|^:r[0-9a-z]+:$/i.test(id);
                const nodes = Array.from(document.querySelectorAll(
                    'a, button, input, select, textarea, [role="button"], [role="textbox"], [role="link"], [contenteditable="true"]'
                ));
                const elements = [];
                for (const el of nodes) {{
                    if (elements.length >= {cap}) break;
                    const rect = el.getBoundingClientRect();
                    const style = window.getComputedStyle(el);
                    if (style.display === 'none' || style.visibility === 'hidden' || rect.width <= 0 || rect.height <= 0) {{
                        continue;
                    }}
                    const tag = el.tagName.toLowerCase();
                    const role = (el.getAttribute('role') || '').trim();
                    const ariaLabel = (el.getAttribute('aria-label') || '').trim().slice(0, 64);
                    const name = (el.getAttribute('name') || '').trim().slice(0, 48);
                    const id = isDynamicId(el.id) ? '' : el.id;
                    const placeholder = (el.getAttribute('placeholder') || '').trim().slice(0, 48);
                    const inputType = (el.getAttribute('type') || '').toLowerCase();
                    const hint = `${{name}} ${{el.id || ''}} ${{ariaLabel}} ${{placeholder}} ${{el.getAttribute('autocomplete') || ''}}`.toLowerCase();
                    const isSensitive = inputType === 'password' || /(pass|pwd|secret|token|otp|pin|cvv|api[-_]?key|auth)/i.test(hint);
                    const text = isSensitive ? '' : (el.innerText || el.textContent || '').replace(/\s+/g, ' ').trim().slice(0, 64);

                    const fallbacks = [];
                    const push = (s) => {{ if (s && !fallbacks.includes(s)) fallbacks.push(s); }};
                    const testId = el.getAttribute('data-testid') || el.getAttribute('data-test');
                    if (testId) push(`[data-testid="${{testId.replace(/"/g, '\\"')}}"]`);
                    if (ariaLabel) push(`${{tag}}[aria-label="${{ariaLabel.replace(/"/g, '\\"')}}"]`);
                    if (id) push('#' + cssEscape(id));
                    if (name) push(`${{tag}}[name="${{name.replace(/"/g, '\\"')}}"]`);
                    if (text && (tag === 'button' || tag === 'a')) {{
                        const safeText = text.replace(/'/g, '');
                        if (safeText) push(`//${{tag}}[contains(normalize-space(.), '${{safeText}}')]`);
                    }}

                    elements.push({{
                        tag,
                        role,
                        text,
                        ariaLabel,
                        name,
                        id,
                        placeholder,
                        primarySelector: fallbacks[0] || tag,
                        fallbacks: fallbacks.slice(1, 5),
                        isSensitive,
                    }});
                }}
                return {{
                    url: location.href,
                    title: (document.title || '').slice(0, 120),
                    elements,
                }};
            }})()"#,
            cap = cap
        );

        let val = self.stealth.evaluate_isolated(&script).await?;
        serde_json::from_value(val)
            .map_err(|e| format!("Failed to decode DOM snapshot for recovery: {}", e))
    }
}

/// Detects whether a field metadata descriptor points to credentials/secrets.
pub fn is_sensitive_field(input_type: Option<&str>, hint: &str) -> bool {
    if input_type
        .map(|t| t.trim().eq_ignore_ascii_case("password"))
        .unwrap_or(false)
    {
        return true;
    }
    let lower = hint.to_ascii_lowercase();
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "otp",
        "api_key",
        "apikey",
        "cvv",
        "passcode",
        "authorization",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
}

/// Ensures sensitive events never carry plaintext values or secret-like tokens in recorder output.
pub fn sanitize_recorded_event(mut event: RecordedActionEvent) -> RecordedActionEvent {
    let hint = format!(
        "{} {} {}",
        event.selector,
        event.text_preview,
        event.input_type.as_deref().unwrap_or("")
    );
    if event.is_sensitive || is_sensitive_field(event.input_type.as_deref(), &hint) {
        event.is_sensitive = true;
        if event.value_preview.is_some() {
            event.value_preview = Some("[REDACTED]".to_string());
        }
    } else if let Some(val) = event.value_preview.as_ref()
        && looks_like_secret_token(val)
    {
        event.is_sensitive = true;
        event.value_preview = Some("[REDACTED]".to_string());
    }

    event.fallbacks = dedupe_selector_fallbacks(&event.selector, event.fallbacks);
    event
}

fn looks_like_secret_token(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("sk-")
        || trimmed.starts_with("ghp_")
        || trimmed.starts_with("Bearer ")
        || trimmed.starts_with("vault://")
}

/// Deduplicates and drops empty selectors while excluding the primary selector from fallbacks.
pub fn dedupe_selector_fallbacks(primary: &str, fallbacks: Vec<String>) -> Vec<String> {
    let primary_trimmed = primary.trim();
    let mut out = Vec::new();
    for item in fallbacks {
        let trimmed = item.trim();
        if !trimmed.is_empty()
            && trimmed != primary_trimmed
            && !out.iter().any(|existing: &String| existing == trimmed)
        {
            out.push(trimmed.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_redacts_password_and_secret_tokens() {
        let ev = RecordedActionEvent {
            kind: "input".to_string(),
            url: "https://example.com/login".to_string(),
            selector: "input[name='password']".to_string(),
            fallbacks: vec![
                "input[name='password']".to_string(),
                "#pw".to_string(),
                "#pw".to_string(),
            ],
            tag: "input".to_string(),
            text_preview: "Password".to_string(),
            input_type: Some("password".to_string()),
            is_sensitive: false,
            value_preview: Some("hunter2".to_string()),
            timestamp_ms: 1,
        };
        let sanitized = sanitize_recorded_event(ev);
        assert!(sanitized.is_sensitive);
        assert_eq!(sanitized.value_preview.as_deref(), Some("[REDACTED]"));
        assert_eq!(sanitized.fallbacks, vec!["#pw".to_string()]);
    }

    #[test]
    fn sanitize_redacts_bearer_or_sk_tokens_even_on_text_inputs() {
        let ev = RecordedActionEvent {
            kind: "input".to_string(),
            url: "https://example.com/settings".to_string(),
            selector: "#token-box".to_string(),
            fallbacks: vec![],
            tag: "input".to_string(),
            text_preview: "Label".to_string(),
            input_type: Some("text".to_string()),
            is_sensitive: false,
            value_preview: Some("sk-proj-123456789".to_string()),
            timestamp_ms: 2,
        };
        let sanitized = sanitize_recorded_event(ev);
        assert!(sanitized.is_sensitive);
        assert_eq!(sanitized.value_preview.as_deref(), Some("[REDACTED]"));
    }
}
