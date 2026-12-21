use super::models::{
    ActionBlockDto, ActionStep, ActionStepKind, RunSecretMasker, render_template,
    resolve_step_input_value,
};
use super::self_heal::{build_healed_steps, recover_selector_from_snapshot};
use super::store::RunLogBuffer;
use crate::AppState;
use crate::core::secrets::SecretStore;
use browser::cdp::CdpSession;
use browser::cdp::element::ElementEngine;
use std::collections::BTreeMap;
use std::time::Duration;

pub(super) struct StagedHealCandidate {
    pub(super) workspace_id: String,
    pub(super) block_id: String,
    pub(super) steps_json: String,
    pub(super) rationale: String,
}

pub(super) struct StepContext<'a> {
    pub(super) state: &'a AppState,
    pub(super) run_id: &'a str,
    pub(super) cdp: &'a CdpSession,
    pub(super) block: &'a ActionBlockDto,
    pub(super) params: &'a BTreeMap<String, String>,
    pub(super) secret_store: &'a SecretStore,
    pub(super) masker: &'a mut RunSecretMasker,
    pub(super) log_buf: &'a mut RunLogBuffer,
    pub(super) extracted: &'a mut serde_json::Value,
}

pub(super) struct StepOutcome {
    pub(super) staged_heal: Option<StagedHealCandidate>,
    pub(super) result: Result<(), String>,
}

pub(super) async fn run_single_step(ctx: &mut StepContext<'_>, step: &ActionStep) -> StepOutcome {
    let mut staged_heal = None;
    let result = run_single_step_inner(ctx, step, &mut staged_heal).await;
    StepOutcome {
        staged_heal,
        result,
    }
}

async fn run_single_step_inner(
    ctx: &mut StepContext<'_>,
    step: &ActionStep,
    staged_heal: &mut Option<StagedHealCandidate>,
) -> Result<(), String> {
    let timeout = Duration::from_millis(step.timeout_ms.unwrap_or(8_000).clamp(500, 60_000));
    match step.kind {
        ActionStepKind::Navigate => {
            let raw_url = step.url.as_deref().unwrap_or("");
            let target = render_template(raw_url, ctx.params);
            if target.trim().is_empty() {
                return Err(format!("Navigate step '{}' has empty URL", step.label));
            }
            ctx.log_buf
                .push(
                    ctx.state,
                    ctx.run_id,
                    "info",
                    &format!("Navigating to {target}"),
                    ctx.masker,
                )
                .await;
            ctx.cdp.navigate(&target).await?;
        }
        ActionStepKind::Wait => {
            let ms = step.timeout_ms.unwrap_or(1_000).clamp(100, 30_000);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        ActionStepKind::VisionClick => {
            let (Some(x), Some(y)) = (
                step.x.filter(|v| v.is_finite() && *v >= 0.0),
                step.y.filter(|v| v.is_finite() && *v >= 0.0),
            ) else {
                return Err(format!(
                    "VisionClick step '{}' requires non-negative viewport coordinates (x, y)",
                    step.label
                ));
            };
            ctx.log_buf
                .push(
                    ctx.state,
                    ctx.run_id,
                    "info",
                    &format!("Vision clicking '{}' at ({x:.0}, {y:.0})", step.label),
                    ctx.masker,
                )
                .await;
            ctx.cdp.interaction_engine().click_at(x, y).await?;
        }
        ActionStepKind::Click | ActionStepKind::Type | ActionStepKind::Extract => {
            let mut candidates = Vec::new();
            if let Some(primary) = step.selector.as_deref() {
                candidates.push(primary.to_string());
            }
            candidates.extend(step.fallbacks.clone());
            let ordered = ElementEngine::normalize_selector_candidates(&candidates);
            if ordered.is_empty() {
                return Err(format!("Step '{}' has no selector", step.label));
            }

            let resolved = ctx
                .cdp
                .element_engine()
                .resolve_with_fallbacks(&ordered, timeout)
                .await;
            let (matched_sel, bbox) = match resolved {
                Ok(hit) => {
                    if ordered.first().map(String::as_str) != Some(hit.0.as_str()) {
                        ctx.log_buf
                            .push(
                                ctx.state,
                                ctx.run_id,
                                "info",
                                &format!(
                                    "Fallback selector matched for '{}': {}",
                                    step.label, hit.0
                                ),
                                ctx.masker,
                            )
                            .await;
                    }
                    hit
                }
                Err(first_err) => {
                    if let Ok(snap) = ctx
                        .cdp
                        .recorder_engine()
                        .extract_accessible_dom_snippet(60)
                        .await
                        && let Some((healed_sel, healed_fb, rationale)) =
                            recover_selector_from_snapshot(step, &snap, None)
                        && let Some(cand_steps) =
                            build_healed_steps(ctx.block, &step.id, healed_sel.clone(), healed_fb)
                    {
                        *staged_heal = Some(StagedHealCandidate {
                            workspace_id: ctx.block.workspace_id.clone(),
                            block_id: ctx.block.id.clone(),
                            steps_json: serde_json::to_string(&cand_steps).unwrap_or_default(),
                            rationale,
                        });
                        if !step.is_sensitive {
                            ctx.cdp
                                .element_engine()
                                .resolve_with_fallbacks(&[healed_sel], timeout)
                                .await?
                        } else {
                            return Err(format!(
                                "Sensitive step '{}' failed selector lookup; staged v2 for review ({first_err})",
                                step.label
                            ));
                        }
                    } else {
                        return Err(first_err);
                    }
                }
            };

            let cx = bbox.x + bbox.width / 2.0;
            let cy = bbox.y + bbox.height / 2.0;
            match step.kind {
                ActionStepKind::Click => {
                    ctx.log_buf
                        .push(
                            ctx.state,
                            ctx.run_id,
                            "info",
                            &format!("Clicking '{}' ({matched_sel})", step.label),
                            ctx.masker,
                        )
                        .await;
                    ctx.cdp.interaction_engine().click_at(cx, cy).await?;
                }
                ActionStepKind::Type => {
                    let template = step.value.as_deref().unwrap_or("");
                    let (plaintext, is_secret) = resolve_step_input_value(
                        template,
                        ctx.params,
                        ctx.secret_store,
                        ctx.masker,
                    )?;
                    ctx.log_buf
                        .push(
                            ctx.state,
                            ctx.run_id,
                            "info",
                            &format!(
                                "Typing into '{}' ({})",
                                step.label,
                                if is_secret { "vault://***" } else { template }
                            ),
                            ctx.masker,
                        )
                        .await;
                    ctx.cdp.interaction_engine().click_at(cx, cy).await?;
                    ctx.cdp
                        .element_engine()
                        .manipulate_form_element(&matched_sel, 0, "text", "", true, None)
                        .await
                        .map_err(|e| {
                            format!("Failed clearing input '{}' before typing: {e}", step.label)
                        })?;
                    ctx.cdp.interaction_engine().type_text(&plaintext).await?;
                }
                ActionStepKind::Extract => {
                    let val = ctx
                        .cdp
                        .element_engine()
                        .get_text(&matched_sel, Some(0), false, false)
                        .await?;
                    if let Some(key) = step.extract_key.as_deref()
                        && let Some(obj) = ctx.extracted.as_object_mut()
                    {
                        obj.insert(key.to_string(), val);
                    }
                    ctx.log_buf
                        .push(
                            ctx.state,
                            ctx.run_id,
                            "success",
                            &format!("Extracted '{}' from {}", step.label, matched_sel),
                            ctx.masker,
                        )
                        .await;
                }
                _ => {}
            }
        }
        ActionStepKind::ApprovalGate => {}
    }

    Ok(())
}
