use std::path::Path;

pub const DMABUF_ENV_VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

pub fn should_disable_dmabuf(
    args: &[String],
    disable_env: Option<&str>,
    keep_env: Option<&str>,
    wayland_display: Option<&str>,
    nvidia_present: bool,
) -> bool {
    if args
        .iter()
        .any(|a| a == "--disable-dmabuf" || a == "--gpu-compat")
    {
        return true;
    }

    if matches!(disable_env, Some("1" | "true" | "TRUE")) {
        return true;
    }

    if matches!(keep_env, Some("1" | "true" | "TRUE")) {
        return false;
    }

    let on_wayland = wayland_display.is_some_and(|v| !v.trim().is_empty());
    on_wayland && nvidia_present
}

pub fn apply_linux_gpu_compat() {
    if std::env::var_os(DMABUF_ENV_VAR).is_some() {
        return;
    }

    let args: Vec<String> = std::env::args().collect();
    let disable_env = std::env::var("NOTION_LINUX_DISABLE_DMABUF").ok();
    let keep_env = std::env::var("NOTION_LINUX_KEEP_DMABUF").ok();
    let wayland_display = std::env::var("WAYLAND_DISPLAY").ok();
    let nvidia_present = Path::new("/proc/driver/nvidia/version").exists();

    if should_disable_dmabuf(
        &args,
        disable_env.as_deref(),
        keep_env.as_deref(),
        wayland_display.as_deref(),
        nvidia_present,
    ) {
        // Called before GTK/WebKitGTK initializes any worker threads.
        std::env::set_var(DMABUF_ENV_VAR, "1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_flag_forces_disable_dmabuf() {
        let args = vec!["notion-linux".into(), "--gpu-compat".into()];
        assert!(should_disable_dmabuf(&args, None, None, None, false));
    }

    #[test]
    fn wayland_with_nvidia_auto_enables_compat() {
        assert!(should_disable_dmabuf(
            &[],
            None,
            None,
            Some("wayland-0"),
            true
        ));
    }

    #[test]
    fn keep_env_overrides_wayland_nvidia_auto_detection() {
        assert!(!should_disable_dmabuf(
            &[],
            None,
            Some("1"),
            Some("wayland-0"),
            true
        ));
    }

    #[test]
    fn x11_without_flags_keeps_default_renderer() {
        assert!(!should_disable_dmabuf(&[], None, None, None, true));
        assert!(!should_disable_dmabuf(
            &[],
            None,
            None,
            Some("wayland-0"),
            false
        ));
    }
}
