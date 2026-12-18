use super::models::{
    ActionBlockDto, ActionParamField, ActionStep, ActionStepKind, PromptDraftRequest,
    PromptDraftResponse, UpsertActionBlockRequest,
};
use browser::cdp::recorder::{DomSnapshot, DomSnapshotElement, RecordedActionEvent};

/// Builds a deterministic starter Action Block draft from a natural-language prompt.
pub fn draft_block_from_prompt(req: &PromptDraftRequest) -> PromptDraftResponse {
    let prompt_trimmed = req.prompt.trim();
    let lower = prompt_trimmed.to_ascii_lowercase();
    let url = req
        .target_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .or_else(|| extract_first_url(prompt_trimmed));

    let domain_pattern = url
        .as_deref()
        .and_then(extract_domain_from_url)
        .unwrap_or_else(|| infer_domain_from_prompt(&lower));

    let slug_base = req
        .unique_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| build_unique_id(&domain_pattern, &lower));

    let is_sensitive = [
        "login", "sign in", "password", "checkout", "pay", "transfer", "delete", "publish",
    ]
    .iter()
    .any(|kw| lower.contains(kw));

    let mut params_schema = Vec::new();
    let mut steps = Vec::new();

    params_schema.push(ActionParamField {
        name: "target_url".to_string(),
        kind: "url".to_string(),
        required: true,
        secret: false,
        default_value: url.clone(),
    });
    steps.push(ActionStep {
        id: "step_nav".to_string(),
        kind: ActionStepKind::Navigate,
        label: "Open target page".to_string(),
        url: Some("{{target_url}}".to_string()),
        selector: None,
        fallbacks: vec![],
        value: None,
        timeout_ms: Some(15_000),
        extract_key: None,
        is_sensitive: false,
        ..Default::default()
    });

    if lower.contains("comment") || lower.contains("reply") || lower.contains("binh luan") {
        params_schema.push(ActionParamField {
            name: "comment_text".to_string(),
            kind: "string".to_string(),
            required: true,
            secret: false,
            default_value: None,
        });
        steps.push(ActionStep {
            id: "step_focus_box".to_string(),
            kind: ActionStepKind::Click,
            label: "Focus comment box".to_string(),
            url: None,
            selector: Some("[aria-label*='comment' i]".to_string()),
            fallbacks: vec![
                "div[contenteditable='true'][role='textbox']".to_string(),
                "textarea".to_string(),
            ],
            value: None,
            timeout_ms: Some(8_000),
            extract_key: None,
            is_sensitive: false,
            ..Default::default()
        });
        steps.push(ActionStep {
            id: "step_type_comment".to_string(),
            kind: ActionStepKind::Type,
            label: "Type comment text".to_string(),
            url: None,
            selector: Some("div[contenteditable='true'][role='textbox']".to_string()),
            fallbacks: vec!["textarea".to_string()],
            value: Some("{{comment_text}}".to_string()),
            timeout_ms: Some(8_000),
            extract_key: None,
            is_sensitive: false,
            ..Default::default()
        });
        steps.push(ActionStep {
            id: "step_submit_gate".to_string(),
            kind: ActionStepKind::ApprovalGate,
            label: "Confirm before posting comment".to_string(),
            url: None,
            selector: Some("[aria-label*='Comment' i][role='button']".to_string()),
            fallbacks: vec!["button[type='submit']".to_string()],
            value: None,
            timeout_ms: None,
            extract_key: None,
            is_sensitive: true,
            ..Default::default()
        });
        steps.push(ActionStep {
            id: "step_submit".to_string(),
            kind: ActionStepKind::Click,
            label: "Submit comment".to_string(),
            url: None,
            selector: Some("[aria-label*='Comment' i][role='button']".to_string()),
            fallbacks: vec!["button[type='submit']".to_string()],
            value: None,
            timeout_ms: Some(8_000),
            extract_key: None,
            is_sensitive: true,
            ..Default::default()
        });
    } else if lower.contains("export") || lower.contains("download") || lower.contains("extract") {
        steps.push(ActionStep {
            id: "step_trigger_export".to_string(),
            kind: ActionStepKind::Click,
            label: "Trigger export control".to_string(),
            url: None,
            selector: Some("button[aria-label*='Export' i]".to_string()),
            fallbacks: vec!["//button[contains(normalize-space(.), 'Export')]".to_string()],
            value: None,
            timeout_ms: Some(10_000),
            extract_key: None,
            is_sensitive: false,
            ..Default::default()
        });
        steps.push(ActionStep {
            id: "step_extract_status".to_string(),
            kind: ActionStepKind::Extract,
            label: "Read export result summary".to_string(),
            url: None,
            selector: Some("[role='status'], main".to_string()),
            fallbacks: vec!["body".to_string()],
            value: None,
            timeout_ms: Some(8_000),
            extract_key: Some("export_summary".to_string()),
            is_sensitive: false,
            ..Default::default()
        });
    } else {
        params_schema.push(ActionParamField {
            name: if is_sensitive {
                "credential_ref".to_string()
            } else {
                "input_text".to_string()
            },
            kind: if is_sensitive { "secret" } else { "string" }.to_string(),
            required: false,
            secret: is_sensitive,
            default_value: if is_sensitive {
                Some("vault://demo_secret".to_string())
            } else {
                None
            },
        });
        steps.push(ActionStep {
            id: "step_interact".to_string(),
            kind: ActionStepKind::Click,
            label: "Click primary action control".to_string(),
            url: None,
            selector: Some("button, [role='button']".to_string()),
            fallbacks: vec!["a".to_string()],
            value: None,
            timeout_ms: Some(8_000),
            extract_key: None,
            is_sensitive,
            ..Default::default()
        });
    }

    PromptDraftResponse {
        unique_id: slug_base,
        name: build_human_title(prompt_trimmed),
        description: prompt_trimmed.to_string(),
        domain_pattern,
        params_schema,
        steps,
        is_sensitive,
    }
}

/// Converts live CDP recorded actions into a reusable parameterized Action Block payload.
pub fn convert_recorded_events_to_block(
    workspace_id: &str,
    unique_id: &str,
    name: &str,
    description: &str,
    events: &[RecordedActionEvent],
) -> UpsertActionBlockRequest {
    let mut steps = Vec::new();
    let mut params_schema = Vec::new();
    let mut seen_urls = Vec::new();
    let mut domain_pattern = "*".to_string();
    let mut any_sensitive = false;
    let mut input_counter = 0usize;

    for (idx, ev) in events.iter().enumerate() {
        if let Some(domain) = extract_domain_from_url(&ev.url)
            && domain_pattern == "*"
        {
            domain_pattern = domain;
        }
        if seen_urls.last() != Some(&ev.url) && !ev.url.is_empty() && ev.url != "about:blank" {
            seen_urls.push(ev.url.clone());
            steps.push(ActionStep {
                id: format!("rec_nav_{}", steps.len() + 1),
                kind: ActionStepKind::Navigate,
                label: format!("Open {}", domain_or_path(&ev.url)),
                url: Some(ev.url.clone()),
                selector: None,
                fallbacks: vec![],
                value: None,
                timeout_ms: Some(15_000),
                extract_key: None,
                is_sensitive: false,
                ..Default::default()
            });
        }

        if ev.is_sensitive {
            any_sensitive = true;
        }

        match ev.kind.as_str() {
            "input" => {
                input_counter += 1;
                let param_name = if ev.is_sensitive {
                    format!("secret_{input_counter}")
                } else {
                    format!("input_{input_counter}")
                };
                let default_value = if ev.is_sensitive {
                    Some(format!("vault://{param_name}"))
                } else {
                    ev.value_preview.clone()
                };
                params_schema.push(ActionParamField {
                    name: param_name.clone(),
                    kind: if ev.is_sensitive { "secret" } else { "string" }.to_string(),
                    required: true,
                    secret: ev.is_sensitive,
                    default_value: default_value.clone(),
                });
                steps.push(ActionStep {
                    id: format!("rec_type_{}", idx + 1),
                    kind: ActionStepKind::Type,
                    label: if ev.text_preview.is_empty() {
                        format!("Fill field #{input_counter}")
                    } else {
                        format!("Fill {}", ev.text_preview)
                    },
                    url: None,
                    selector: Some(ev.selector.clone()),
                    fallbacks: ev.fallbacks.clone(),
                    value: if ev.is_sensitive {
                        default_value
                    } else {
                        Some(format!("{{{{{param_name}}}}}"))
                    },
                    timeout_ms: Some(8_000),
                    extract_key: None,
                    is_sensitive: ev.is_sensitive,
                    ..Default::default()
                });
            }
            "submit" => {
                any_sensitive = true;
                steps.push(ActionStep {
                    id: format!("rec_gate_{}", idx + 1),
                    kind: ActionStepKind::ApprovalGate,
                    label: "Confirm form submit".to_string(),
                    url: None,
                    selector: Some(ev.selector.clone()),
                    fallbacks: ev.fallbacks.clone(),
                    value: None,
                    timeout_ms: None,
                    extract_key: None,
                    is_sensitive: true,
                    ..Default::default()
                });
            }
            _ => {
                steps.push(ActionStep {
                    id: format!("rec_click_{}", idx + 1),
                    kind: ActionStepKind::Click,
                    label: if ev.text_preview.is_empty() {
                        format!("Click <{}>", ev.tag)
                    } else {
                        format!("Click {}", ev.text_preview)
                    },
                    url: None,
                    selector: Some(ev.selector.clone()),
                    fallbacks: ev.fallbacks.clone(),
                    value: None,
                    timeout_ms: Some(8_000),
                    extract_key: None,
                    is_sensitive: ev.is_sensitive,
                    ..Default::default()
                });
            }
        }
    }

    UpsertActionBlockRequest {
        workspace_id: workspace_id.to_string(),
        unique_id: unique_id.trim().to_string(),
        name: name.trim().to_string(),
        description: description.trim().to_string(),
        domain_pattern,
        params_schema,
        steps,
        is_sensitive: any_sensitive,
    }
}

/// Offline semantic selector recovery against a secret-redacted DOM snapshot.
pub fn recover_selector_from_snapshot(
    step: &ActionStep,
    snapshot: &DomSnapshot,
    hint: Option<&str>,
) -> Option<(String, Vec<String>, String)> {
    let query_tokens = collect_tokens(step, hint);
    let mut best: Option<(i32, &DomSnapshotElement)> = None;

    for el in &snapshot.elements {
        // Guard: never match a sensitive password field for a non-sensitive step accidentally or vice versa
        let mut score = 0i32;
        if step.kind == ActionStepKind::Type && (el.tag == "input" || el.tag == "textarea") {
            score += 4;
        }
        if step.kind == ActionStepKind::Click
            && (el.tag == "button" || el.tag == "a" || el.role == "button" || el.role == "link")
        {
            score += 4;
        }
        if el.is_sensitive == step.is_sensitive {
            score += 2;
        }

        let haystack = format!(
            "{} {} {} {} {}",
            el.text, el.aria_label, el.name, el.id, el.placeholder
        )
        .to_ascii_lowercase();

        for tok in &query_tokens {
            if haystack.contains(tok) {
                score += 6;
            }
        }

        if let Some((best_score, _)) = best {
            if score > best_score {
                best = Some((score, el));
            }
        } else {
            best = Some((score, el));
        }
    }

    let (top_score, matched) = best?;
    if top_score < 6 {
        return None;
    }

    let rationale = format!(
        "Matched <{}> '{}' (score {}) on {}",
        matched.tag,
        if !matched.aria_label.is_empty() {
            &matched.aria_label
        } else if !matched.text.is_empty() {
            &matched.text
        } else {
            &matched.primary_selector
        },
        top_score,
        snapshot.url
    );
    Some((
        matched.primary_selector.clone(),
        matched.fallbacks.clone(),
        rationale,
    ))
}

/// Stages an updated candidate selector onto a step for v1 -> v2 comparison.
pub fn build_healed_steps(
    block: &ActionBlockDto,
    step_id: &str,
    new_selector: String,
    new_fallbacks: Vec<String>,
) -> Option<Vec<ActionStep>> {
    let mut steps = block.steps.clone();
    let target = steps.iter_mut().find(|s| s.id == step_id)?;
    let mut merged_fallbacks = new_fallbacks;
    if let Some(prev) = target.selector.take()
        && prev != new_selector
        && !merged_fallbacks.contains(&prev)
    {
        merged_fallbacks.push(prev);
    }
    target.selector = Some(new_selector);
    target.fallbacks = merged_fallbacks;
    Some(steps)
}

fn collect_tokens(step: &ActionStep, hint: Option<&str>) -> Vec<String> {
    let combined = format!(
        "{} {} {}",
        step.label,
        step.selector.as_deref().unwrap_or(""),
        hint.unwrap_or("")
    )
    .to_ascii_lowercase();
    combined
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| tok.len() >= 3)
        .map(ToOwned::to_owned)
        .collect()
}

fn extract_first_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|w| w.starts_with("http://") || w.starts_with("https://"))
        .map(|s| s.trim_end_matches([',', '.', ';', ')']).to_string())
}

fn extract_domain_from_url(url: &str) -> Option<String> {
    let stripped = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let host = stripped.split('/').next()?.split(':').next()?.trim();
    if host.is_empty() {
        None
    } else {
        Some(host.to_string())
    }
}

fn domain_or_path(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
        .split('/')
        .next()
        .unwrap_or(url)
}

fn infer_domain_from_prompt(lower: &str) -> String {
    for (kw, domain) in [
        ("facebook", "facebook.com"),
        ("instagram", "instagram.com"),
        ("tiktok", "tiktok.com"),
        ("google", "google.com"),
        ("github", "github.com"),
        ("shopee", "shopee.vn"),
    ] {
        if lower.contains(kw) {
            return domain.to_string();
        }
    }
    "web.app".to_string()
}

fn build_unique_id(domain: &str, lower: &str) -> String {
    let prefix = domain.split('.').next().unwrap_or("web");
    let action = if lower.contains("comment") || lower.contains("binh luan") {
        "comment"
    } else if lower.contains("export") {
        "export"
    } else if lower.contains("login") {
        "login"
    } else {
        "action"
    };
    format!("{prefix}.{action}.v1")
}

fn build_human_title(prompt: &str) -> String {
    let clean = prompt.split('.').next().unwrap_or(prompt).trim();
    if clean.chars().count() <= 52 {
        clean.to_string()
    } else {
        let shortened: String = clean.chars().take(49).collect();
        format!("{shortened}...")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_draft_generates_parameterized_comment_block_with_gate() {
        let draft = draft_block_from_prompt(&PromptDraftRequest {
            workspace_id: "ws_1".to_string(),
            prompt: "Collect comment action blocks on facebook".to_string(),
            target_url: Some("https://facebook.com/posts/123".to_string()),
            unique_id: None,
        });
        assert_eq!(draft.unique_id, "facebook.comment.v1");
        assert!(draft.params_schema.iter().any(|p| p.name == "comment_text"));
        assert!(
            draft
                .steps
                .iter()
                .any(|s| s.kind == ActionStepKind::ApprovalGate)
        );
    }

    #[test]
    fn self_heal_matches_best_dom_candidate_from_redacted_snapshot() {
        let step = ActionStep {
            id: "s1".to_string(),
            kind: ActionStepKind::Click,
            label: "Click Export CSV".to_string(),
            url: None,
            selector: Some("#old-export".to_string()),
            fallbacks: vec![],
            value: None,
            timeout_ms: Some(5000),
            extract_key: None,
            is_sensitive: false,
            ..Default::default()
        };
        let snapshot = DomSnapshot {
            url: "https://portal.example/orders".to_string(),
            title: "Orders".to_string(),
            elements: vec![
                DomSnapshotElement {
                    tag: "button".to_string(),
                    role: "button".to_string(),
                    text: "Cancel".to_string(),
                    aria_label: "Cancel".to_string(),
                    name: String::new(),
                    id: "cancel-btn".to_string(),
                    placeholder: String::new(),
                    primary_selector: "#cancel-btn".to_string(),
                    fallbacks: vec![],
                    is_sensitive: false,
                },
                DomSnapshotElement {
                    tag: "button".to_string(),
                    role: "button".to_string(),
                    text: "Export CSV".to_string(),
                    aria_label: "Export CSV report".to_string(),
                    name: String::new(),
                    id: "export-v2".to_string(),
                    placeholder: String::new(),
                    primary_selector: "#export-v2".to_string(),
                    fallbacks: vec!["button[aria-label='Export CSV report']".to_string()],
                    is_sensitive: false,
                },
            ],
        };
        let recovered = recover_selector_from_snapshot(&step, &snapshot, None).unwrap();
        assert_eq!(recovered.0, "#export-v2");
    }
}
