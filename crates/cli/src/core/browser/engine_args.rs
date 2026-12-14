use crate::core::models::settings::BrowsersSettings;
use std::sync::OnceLock;

/// Host and launch-mode parameters needed to assemble Chromium engine flags cleanly.
#[derive(Debug, Clone, Copy)]
pub struct EngineArgsContext {
    pub host_logical_threads: usize,
    pub is_linux: bool,
    pub headless: bool,
    pub has_proxy: bool,
}

/// Builds Chromium CLI flags from `BrowsersSettings` engine, resource, optimization, and network fields.
pub fn build_engine_args_for_context(
    settings: &BrowsersSettings,
    ctx: &EngineArgsContext,
) -> Vec<String> {
    let mut args = Vec::new();

    let renderer_limit = settings
        .resources
        .effective_cpu_threads(ctx.host_logical_threads);
    args.push(format!("--renderer-process-limit={}", renderer_limit));

    if settings.resources.js_heap_limit_mb > 0 {
        args.push(format!(
            "--js-flags=--max-old-space-size={}",
            settings.resources.js_heap_limit_mb
        ));
    }

    if settings.optimization.mute_audio {
        args.push("--mute-audio".to_string());
    }
    if ctx.is_linux && settings.optimization.disable_dev_shm_usage {
        args.push("--disable-dev-shm-usage".to_string());
    }
    if settings.optimization.disk_cache_size_mb > 0 {
        let bytes = u64::from(settings.optimization.disk_cache_size_mb) * 1024 * 1024;
        args.push(format!("--disk-cache-size={}", bytes));
    }
    if settings.optimization.block_images {
        args.push("--blink-settings=imagesEnabled=false".to_string());
    }
    if !ctx.headless && settings.optimization.disable_gpu {
        args.push("--disable-gpu".to_string());
    }

    if ctx.has_proxy
        && let Some(ref bypass) = settings.network.bypass_list
    {
        let clean = bypass.trim();
        if !clean.is_empty() {
            let mut entries: Vec<String> = clean
                .split([';', ','])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            for required in ["127.0.0.1", "localhost"] {
                if !entries.iter().any(|e| e.eq_ignore_ascii_case(required)) {
                    entries.push(required.to_string());
                }
            }
            args.push(format!("--proxy-bypass-list={}", entries.join(";")));
        }
    }

    for flag in &settings.engine.extra_flags {
        let clean = flag.trim();
        if !clean.is_empty() && !args.iter().any(|a| a == clean) {
            args.push(clean.to_string());
        }
    }

    args
}

/// Builds Chromium CLI flags for an explicit host tuple (convenience wrapper over `build_engine_args_for_context`).
pub fn build_engine_args_for_host(
    settings: &BrowsersSettings,
    host_logical_threads: usize,
    is_linux: bool,
    headless: bool,
    has_proxy: bool,
) -> Vec<String> {
    build_engine_args_for_context(
        settings,
        &EngineArgsContext {
            host_logical_threads,
            is_linux,
            headless,
            has_proxy,
        },
    )
}

fn cached_host_threads() -> usize {
    static HOST_THREADS: OnceLock<usize> = OnceLock::new();
    *HOST_THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .max(1)
    })
}

pub fn build_global_engine_args(
    settings: &BrowsersSettings,
    headless: bool,
    has_proxy: bool,
) -> Vec<String> {
    build_engine_args_for_context(
        settings,
        &EngineArgsContext {
            host_logical_threads: cached_host_threads(),
            is_linux: cfg!(target_os = "linux"),
            headless,
            has_proxy,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_engine_args_includes_cpu_threads_heap_and_bypass_loopback() {
        let mut s = BrowsersSettings::default();
        let default_args = build_engine_args_for_host(&s, 8, false, false, false);
        assert!(
            !default_args.contains(&"--mute-audio".to_string()),
            "default normal browser launch must keep audio enabled"
        );

        s.resources.cpu_threads = 3;
        s.resources.js_heap_limit_mb = 768;
        s.optimization.mute_audio = true;
        s.optimization.disk_cache_size_mb = 128;
        s.optimization.block_images = true;
        s.network.bypass_list = Some("*.internal.local".to_string());

        let args = build_engine_args_for_host(&s, 8, true, false, true);
        assert!(args.contains(&"--renderer-process-limit=3".to_string()));
        assert!(args.contains(&"--js-flags=--max-old-space-size=768".to_string()));
        assert!(args.contains(&"--mute-audio".to_string()));
        assert!(args.contains(&"--disable-dev-shm-usage".to_string()));
        assert!(args.contains(&"--disk-cache-size=134217728".to_string()));
        assert!(args.contains(&"--blink-settings=imagesEnabled=false".to_string()));
        let bypass = args
            .iter()
            .find(|a| a.starts_with("--proxy-bypass-list="))
            .expect("expected bypass list");
        assert!(bypass.contains("127.0.0.1"));
        assert!(bypass.contains("localhost"));
    }
}
