use std::path::Path;

pub const DMABUF_ENV_VAR: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

pub fn has_drm_render_node(dri_dir: &Path) -> bool {
    std::fs::read_dir(dri_dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_str()
                .is_some_and(|name| name.starts_with("renderD"))
        })
}

pub fn should_disable_dmabuf(
    args: &[String],
    disable_env: Option<&str>,
    keep_env: Option<&str>,
    wayland_display: Option<&str>,
    nvidia_present: bool,
    has_gpu_render_node: bool,
    xrdp_session: Option<&str>,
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

    if !has_gpu_render_node {
        return true;
    }

    if xrdp_session.is_some_and(|v| !v.trim().is_empty()) {
        return true;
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
    let xrdp_session = std::env::var("XRDP_SESSION").ok();
    let nvidia_present = Path::new("/proc/driver/nvidia/version").exists();
    let has_gpu_render_node = has_drm_render_node(Path::new("/dev/dri"));

    if should_disable_dmabuf(
        &args,
        disable_env.as_deref(),
        keep_env.as_deref(),
        wayland_display.as_deref(),
        nvidia_present,
        has_gpu_render_node,
        xrdp_session.as_deref(),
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
        assert!(should_disable_dmabuf(
            &args, None, None, None, false, true, None
        ));
    }

    #[test]
    fn wayland_with_nvidia_auto_enables_compat() {
        assert!(should_disable_dmabuf(
            &[],
            None,
            None,
            Some("wayland-0"),
            true,
            true,
            None,
        ));
    }

    #[test]
    fn missing_gpu_render_node_auto_enables_compat() {
        assert!(should_disable_dmabuf(
            &[],
            None,
            None,
            None,
            false,
            false,
            None
        ));
    }

    #[test]
    fn xrdp_session_auto_enables_compat() {
        assert!(should_disable_dmabuf(
            &[],
            None,
            None,
            None,
            false,
            true,
            Some("1"),
        ));
    }

    #[test]
    fn keep_env_overrides_auto_detection() {
        assert!(!should_disable_dmabuf(
            &[],
            None,
            Some("1"),
            Some("wayland-0"),
            true,
            false,
            Some("1"),
        ));
    }

    #[test]
    fn x11_with_gpu_keeps_default_renderer() {
        assert!(!should_disable_dmabuf(
            &[],
            None,
            None,
            None,
            true,
            true,
            None
        ));
        assert!(!should_disable_dmabuf(
            &[],
            None,
            None,
            Some("wayland-0"),
            false,
            true,
            None,
        ));
    }
}
