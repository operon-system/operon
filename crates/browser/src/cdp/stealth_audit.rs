use crate::cdp::connection::CdpConnection;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const BOTD_CJS_BUNDLE: &str = include_str!("vendor/botd.cjs.js");
const STEALTH_PROBE_SCRIPT: &str = include_str!("stealth_probe.js");

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StealthAuditCheck {
    pub id: String,
    pub category: String,
    pub label: String,
    /// Check outcome: "pass" | "warn" | "fail"
    pub status: String,
    pub actual: String,
    pub expected: Option<String>,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RawStealthAuditOutput {
    pub botd_detected: bool,
    pub botd_kind: Option<String>,
    pub botd_signals: Value,
    pub checks: Vec<StealthAuditCheck>,
    pub failed: usize,
    pub passed: usize,
    pub score: u8,
    pub summary: Value,
    pub warnings: usize,
}

/// Builds a self-contained async JS IIFE combining the MIT FingerprintJS BotD v2
/// bundle (with external telemetry disabled) and Operon's offline CDP /
/// fingerprint consistency probes.
pub fn build_offline_stealth_audit_expression(expected: &Value) -> Result<String, String> {
    let expected_json =
        serde_json::to_string(expected).map_err(|e| format!("Invalid expected payload: {}", e))?;

    Ok(format!(
        "(async () => {{\n  const __botdLoader = function (exports, module) {{\n{botd}\n  }};\n  {probe}\n  return await runOperonOfflineStealthProbe(__botdLoader, {expected});\n}})()",
        botd = BOTD_CJS_BUNDLE,
        probe = STEALTH_PROBE_SCRIPT,
        expected = expected_json,
    ))
}

/// Runs the 100% offline stealth audit in an open Chromium target over CDP
/// `Runtime.evaluate` without sending `Runtime.enable`.
pub async fn run_offline_stealth_audit(
    connection: &CdpConnection,
    expected: &Value,
) -> Result<RawStealthAuditOutput, String> {
    let expression = build_offline_stealth_audit_expression(expected)?;
    let res = connection
        .send_command(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "returnByValue": true,
                "awaitPromise": true
            }),
        )
        .await?;

    if let Some(exception) = res.get("exceptionDetails") {
        return Err(format!("Offline stealth audit exception: {}", exception));
    }

    let val = res
        .pointer("/result/value")
        .cloned()
        .ok_or_else(|| "CDP Runtime.evaluate returned empty stealth audit result".to_string())?;

    serde_json::from_value(val)
        .map_err(|e| format!("Failed to parse offline stealth audit payload: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_offline_expression_with_expected_fingerprint() {
        let expr = build_offline_stealth_audit_expression(&json!({
            "osPlatform": "linux",
            "hardwareConcurrency": 8,
            "timezone": "Europe/Berlin"
        }))
        .unwrap();
        assert!(expr.contains("runOperonOfflineStealthProbe"));
        assert!(expr.contains("monitoring: false"));
        assert!(expr.contains("native_to_string"));
        assert!(expr.contains("worker_navigator"));
        assert!(expr.contains("font_metrics"));
        assert!(expr.contains("\"osPlatform\":\"linux\""));
        assert!(expr.contains("\"hardwareConcurrency\":8"));
    }

    #[test]
    fn parses_raw_stealth_audit_output_payload() {
        let payload = json!({
            "botdDetected": false,
            "botdKind": null,
            "botdSignals": { "webdriver": { "bot": false } },
            "checks": [
                {
                    "id": "botd_overall",
                    "category": "botd",
                    "label": "FingerprintJS BotD Engine",
                    "status": "pass",
                    "actual": "clean (human-like)",
                    "expected": "clean",
                    "detail": "Evaluated 23 browser signals offline"
                }
            ],
            "failed": 0,
            "passed": 1,
            "score": 100,
            "summary": { "platform": "Linux x86_64" },
            "warnings": 0
        });
        let parsed: RawStealthAuditOutput = serde_json::from_value(payload).unwrap();
        assert_eq!(parsed.score, 100);
        assert!(!parsed.botd_detected);
        assert_eq!(parsed.checks.len(), 1);
    }
}
