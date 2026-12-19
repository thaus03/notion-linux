pub const DEFAULT_MEMORY_LIMIT_MB: u32 = 256;
pub const MIN_MEMORY_LIMIT_MB: u32 = 128;
pub const MAX_MEMORY_LIMIT_MB: u32 = 2048;

/// Applies process-wide allocator and JSC thread tuning before GTK/WebKit initializes threads.
pub fn apply_process_memory_env() {
    for (key, val) in [
        // Limit glibc per-thread malloc arenas to reduce RSS/PSS fragmentation
        // across multi-threaded GTK and WebKit processes.
        ("MALLOC_ARENA_MAX", "2"),
        // Cap JavaScriptCore concurrent JIT and parallel GC worker threads to
        // curb multi-core idle CPU spikes and per-thread stack/heap overhead (#5).
        ("JSC_numberOfDFGCompilerThreads", "1"),
        ("JSC_numberOfFTLCompilerThreads", "1"),
        ("JSC_numberOfGCMarkers", "1"),
    ] {
        if std::env::var_os(key).is_none() {
            std::env::set_var(key, val);
        }
    }
}

pub fn is_truthy_env(val: Option<&str>) -> bool {
    match val.map(str::trim) {
        None | Some("") => false,
        Some(v) => !matches!(v.to_ascii_lowercase().as_str(), "0" | "false" | "no"),
    }
}

pub fn is_dmabuf_disabled_env(val: Option<&str>) -> bool {
    is_truthy_env(val)
}

pub fn debug_console_enabled() -> bool {
    let val = std::env::var("NOTION_LINUX_DEBUG_CONSOLE").ok();
    is_truthy_env(val.as_deref())
}

pub fn resolve_memory_limit_mb(env_val: Option<&str>) -> Option<u32> {
    match env_val.map(str::trim) {
        None | Some("") => Some(DEFAULT_MEMORY_LIMIT_MB),
        Some("0") => None,
        Some(raw) => raw
            .parse::<u32>()
            .ok()
            .map(|mb| mb.clamp(MIN_MEMORY_LIMIT_MB, MAX_MEMORY_LIMIT_MB))
            .or(Some(DEFAULT_MEMORY_LIMIT_MB)),
    }
}

#[cfg(target_os = "linux")]
pub fn apply_global_webkit_optimizations() {
    use webkit2gtk::{
        CacheModel, MemoryPressureSettings, WebContext, WebContextExt, WebsiteDataManager,
    };

    // WebsiteDataManager::set_memory_pressure_settings governs WebKitNetworkProcess.
    // (WebKitWebProcess thresholds require WebContext's construct-only property,
    // which wry creates internally and does not expose to Tauri apps.)
    let limit_env = std::env::var("NOTION_LINUX_WEBKIT_MEMORY_LIMIT_MB").ok();
    if let Some(limit_mb) = resolve_memory_limit_mb(limit_env.as_deref()) {
        let mut settings = MemoryPressureSettings::new();
        settings.set_memory_limit(limit_mb);
        // Set strict threshold before conservative threshold (WebKit defaults strict to 0.5).
        settings.set_strict_threshold(0.80);
        settings.set_conservative_threshold(0.60);
        // Never kill the NetworkProcess on pressure; only trigger cache/memory pruning.
        settings.set_kill_threshold(0.0);
        settings.set_poll_interval(10.0);
        WebsiteDataManager::set_memory_pressure_settings(&mut settings);
    }

    if let Some(ctx) = WebContext::default() {
        ctx.set_cache_model(CacheModel::DocumentBrowser);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn apply_global_webkit_optimizations() {}

#[cfg(target_os = "linux")]
pub fn configure_webkit_webview(wk: &webkit2gtk::WebView) {
    use webkit2gtk::{
        CacheModel, HardwareAccelerationPolicy, SettingsExt, WebContextExt, WebViewExt,
    };

    if let Some(ctx) = wk.context() {
        ctx.set_cache_model(CacheModel::DocumentBrowser);
    }

    let debug_console = debug_console_enabled();

    if let Some(settings) = WebViewExt::settings(wk) {
        settings.set_enable_page_cache(false);
        settings.set_enable_media_stream(false);
        settings.set_enable_webrtc(false);
        if debug_console {
            settings.set_enable_write_console_messages_to_stdout(true);
            settings.set_enable_developer_extras(true);
        } else {
            #[cfg(not(debug_assertions))]
            settings.set_enable_developer_extras(false);
        }

        let dmabuf_env = std::env::var(crate::gpu::DMABUF_ENV_VAR).ok();
        if is_dmabuf_disabled_env(dmabuf_env.as_deref()) {
            settings.set_enable_webgl(false);
            settings.set_enable_smooth_scrolling(false);
            settings.set_hardware_acceleration_policy(HardwareAccelerationPolicy::Never);
        }
    }

    if debug_console {
        wk.connect_load_changed(|wv, event| {
            let uri = wv
                .uri()
                .map(|u| u.to_string())
                .unwrap_or_else(|| "<none>".to_string());
            eprintln!("[notion-linux][load] {event:?} {uri}");
        });
        wk.connect_load_failed(|_, event, uri, err| {
            eprintln!("[notion-linux][load-failed] {event:?} {uri}: {err}");
            false
        });
        wk.connect_web_process_terminated(|_, reason| {
            eprintln!("[notion-linux][web-process-terminated] {reason:?}");
        });
    }
}

pub fn apply_webview_optimizations(webview: &tauri::Webview) {
    #[cfg(target_os = "linux")]
    {
        let _ = webview.with_webview(|platform_wv| {
            configure_webkit_webview(&platform_wv.inner());
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = webview;
    }
}

pub fn reload_webview_bypass_cache(webview: &tauri::Webview) {
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::WebViewExt;
        let _ = webview.with_webview(|platform_wv| {
            platform_wv.inner().reload_bypass_cache();
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = webview.reload();
    }
}

pub fn apply_webview_window_optimizations(win: &tauri::WebviewWindow) {
    #[cfg(target_os = "linux")]
    {
        let _ = win.with_webview(|platform_wv| {
            configure_webkit_webview(&platform_wv.inner());
        });
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = win;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_and_clamps_memory_limit() {
        assert_eq!(resolve_memory_limit_mb(None), Some(DEFAULT_MEMORY_LIMIT_MB));
        assert_eq!(
            resolve_memory_limit_mb(Some("")),
            Some(DEFAULT_MEMORY_LIMIT_MB)
        );
        assert_eq!(resolve_memory_limit_mb(Some("0")), None);
        assert_eq!(
            resolve_memory_limit_mb(Some("100")),
            Some(MIN_MEMORY_LIMIT_MB)
        );
        assert_eq!(resolve_memory_limit_mb(Some("768")), Some(768));
        assert_eq!(
            resolve_memory_limit_mb(Some("99999")),
            Some(MAX_MEMORY_LIMIT_MB)
        );
        assert_eq!(
            resolve_memory_limit_mb(Some("invalid")),
            Some(DEFAULT_MEMORY_LIMIT_MB)
        );
    }

    #[test]
    fn parses_dmabuf_disabled_env_values() {
        assert!(!is_dmabuf_disabled_env(None));
        assert!(!is_dmabuf_disabled_env(Some("")));
        assert!(!is_dmabuf_disabled_env(Some("0")));
        assert!(!is_dmabuf_disabled_env(Some("false")));
        assert!(is_dmabuf_disabled_env(Some("1")));
        assert!(is_dmabuf_disabled_env(Some("true")));
        assert!(is_dmabuf_disabled_env(Some("YES")));
    }
}
