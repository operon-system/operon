use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

pub use crate::constants::endpoints::GITHUB_REPO;

pub const CACHE_TTL_SECS: u64 = 86400; // 24 hours
pub const MAX_DOWNLOAD_BYTES: usize = 256 * 1024 * 1024; // 256 MiB
pub const MAX_EXTRACT_BYTES: u64 = 512 * 1024 * 1024; // 512 MiB per archive/binary

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_url: String,
    pub checked_at: u64,
}

/// Returns true for CLI release tags (`cli-v*` or legacy `core-v*`), never `console-v*`.
pub fn is_cli_release_tag(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.starts_with("cli-v") || trimmed.starts_with("core-v")
}

/// Strip the `cli-v` release tag prefix, plus legacy `core-v` / `v` forms.
/// Returns `""` for unrelated product tags such as `console-v*`.
pub fn normalize_tag(raw: &str) -> &str {
    let trimmed = raw.trim();
    if trimmed.starts_with("console-v") {
        return "";
    }
    trimmed
        .strip_prefix("cli-v")
        .or_else(|| trimmed.strip_prefix("core-v"))
        .or_else(|| trimmed.strip_prefix('v'))
        .unwrap_or(trimmed)
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedSemver {
    core: Vec<u32>,
    prerelease: Option<Vec<String>>,
}

fn parse_semver(raw: &str) -> Option<ParsedSemver> {
    let normalized = normalize_tag(raw);
    if normalized.is_empty() {
        return None;
    }
    let without_build = normalized.split('+').next().unwrap_or(normalized);
    let (core_str, pre_str) = match without_build.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_build, None),
    };

    let mut core = Vec::new();
    for seg in core_str.split('.') {
        core.push(seg.parse::<u32>().ok()?);
    }
    if core.is_empty() {
        return None;
    }

    let prerelease = pre_str.filter(|p| !p.is_empty()).map(|p| {
        p.split('.')
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .collect()
    });
    Some(ParsedSemver { core, prerelease })
}

fn compare_pre_id(a: &str, b: &str) -> Ordering {
    match (a.parse::<u32>(), b.parse::<u32>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some(cur), Some(lat)) = (parse_semver(current), parse_semver(latest)) else {
        return false;
    };

    let max_len = cur.core.len().max(lat.core.len());
    for i in 0..max_len {
        let c = cur.core.get(i).copied().unwrap_or(0);
        let l = lat.core.get(i).copied().unwrap_or(0);
        match l.cmp(&c) {
            Ordering::Greater => return true,
            Ordering::Less => return false,
            Ordering::Equal => {}
        }
    }

    match (&cur.prerelease, &lat.prerelease) {
        (None, None) => false,
        (Some(_), None) => true,
        (None, Some(_)) => false,
        (Some(cp), Some(lp)) => {
            for (c, l) in cp.iter().zip(lp.iter()) {
                match compare_pre_id(l, c) {
                    Ordering::Greater => return true,
                    Ordering::Less => return false,
                    Ordering::Equal => {}
                }
            }
            lp.len() > cp.len()
        }
    }
}
