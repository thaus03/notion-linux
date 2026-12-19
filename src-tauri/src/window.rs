use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use tauri::{
    webview::{NewWindowFeatures, NewWindowResponse},
    AppHandle, Manager, Webview, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::prefs::{PrefsState, DEFAULT_ZOOM, MAX_ZOOM, MIN_ZOOM};
use crate::routing::{is_popup_in_app, is_web_navigation_url};
use crate::tabs::active_main_tab_webview;

static WINDOW_COUNTER: AtomicUsize = AtomicUsize::new(1);

const ZOOM_STEP: f64 = 0.1;

#[derive(Default)]
pub struct ZoomState {
    levels: Mutex<HashMap<String, f64>>,
}

impl ZoomState {
    pub fn get(&self, label: &str) -> Option<f64> {
        self.levels
            .lock()
            .expect("zoom mutex poisoned")
            .get(label)
            .copied()
    }

    pub fn set(&self, label: &str, level: f64) -> f64 {
        let clamped = ((level * 10.0).round() / 10.0).clamp(MIN_ZOOM, MAX_ZOOM);
        let mut map = self.levels.lock().expect("zoom mutex poisoned");
        map.insert(label.to_string(), clamped);
        clamped
    }

    pub fn adjust(&self, label: &str, delta: f64, fallback_default: f64) -> f64 {
        let mut map = self.levels.lock().expect("zoom mutex poisoned");
        let current = *map.get(label).unwrap_or(&fallback_default);
        let next = ((current + delta) * 10.0).round() / 10.0;
        let clamped = next.clamp(MIN_ZOOM, MAX_ZOOM);
        map.insert(label.to_string(), clamped);
        clamped
    }

    pub fn reset_to(&self, label: &str, default_zoom: f64) -> f64 {
        self.set(label, default_zoom)
    }

    pub fn remove(&self, label: &str) {
        if let Ok(mut map) = self.levels.lock() {
            map.remove(label);
        }
    }
}

pub fn next_window_label(prefix: &str) -> String {
    let id = WINDOW_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("{prefix}-{id}")
}

pub fn handle_new_window(
    app: &AppHandle,
    url: Url,
    features: NewWindowFeatures,
) -> NewWindowResponse<tauri::Wry> {
    if !is_popup_in_app(&url) {
        let _ = app.opener().open_url(url.as_str(), None::<&str>);
        return NewWindowResponse::Deny;
    }

    let popup_label = next_window_label("popup");
    let app_for_popup_nav = app.clone();
    let app_for_popup_new = app.clone();
    let mut popup_builder = WebviewWindowBuilder::new(app, &popup_label, WebviewUrl::External(url))
        .title("Notion — Autenticação")
        .inner_size(520.0, 680.0)
        .focused(true)
        .window_features(features);
    if let Ok(popup_menu) = crate::build_app_menu(app) {
        popup_builder = popup_builder.menu(popup_menu);
    }

    match popup_builder
        .on_navigation(move |nav_url| {
            // Allow OAuth/SAML provider redirects inside the popup so callbacks
            // return to Notion; non-web schemes and external target=_blank links
            // open in the system browser.
            if is_web_navigation_url(nav_url) {
                true
            } else {
                let _ = app_for_popup_nav
                    .opener()
                    .open_url(nav_url.as_str(), None::<&str>);
                false
            }
        })
        .on_new_window(move |new_url, _new_features| {
            if is_popup_in_app(&new_url) {
                NewWindowResponse::Allow
            } else {
                let _ = app_for_popup_new
                    .opener()
                    .open_url(new_url.as_str(), None::<&str>);
                NewWindowResponse::Deny
            }
        })
        .build()
    {
        Ok(popup) => {
            let _ = popup.set_focus();
            NewWindowResponse::Create { window: popup }
        }
        Err(_) => NewWindowResponse::Deny,
    }
}

pub fn spawn_notion_window(
    app: &AppHandle,
    label: &str,
    title: &str,
    target_url: Url,
    width: f64,
    height: f64,
) -> tauri::Result<WebviewWindow> {
    let app_for_nav = app.clone();
    let app_for_popup = app.clone();
    // Build a fresh Menu per window on Linux/GTK so closed windows never leave
    // stale pointer-keyed entries in muda's gtk_menubars map on address reuse.
    let window_menu = crate::build_app_menu(app)?;

    let mut builder = WebviewWindowBuilder::new(app, label, WebviewUrl::External(target_url))
        .title(title)
        .inner_size(width, height)
        .min_inner_size(640.0, 480.0)
        .menu(window_menu)
        .focused(true)
        .on_navigation(move |url| {
            // WebKitGTK invokes on_navigation for subframes (e.g. YouTube/Figma embeds),
            // so allow standard web schemes inline; external target=_blank links are routed
            // to the system browser in on_new_window.
            if is_web_navigation_url(url) {
                true
            } else {
                let _ = app_for_nav.opener().open_url(url.as_str(), None::<&str>);
                false
            }
        })
        .on_new_window(move |url, features| handle_new_window(&app_for_popup, url, features));
    if let Some(init_script) = crate::storage::notion_init_script() {
        builder = builder.initialization_script(init_script);
    }
    if let Some(sw_script) = crate::storage::notion_sw_disable_script() {
        builder = builder.initialization_script(sw_script);
    }
    if let Some(idb_script) = crate::storage::notion_disable_idb_script() {
        builder = builder.initialization_script(idb_script);
    }
    if let Some(strip_script) = crate::storage::notion_strip_ls_script() {
        builder = builder.initialization_script(strip_script);
    }
    if let Some(debug_script) = crate::storage::notion_debug_init_script() {
        builder = builder.initialization_script(debug_script);
    }
    let win = builder.build()?;
    crate::webkit_opt::apply_webview_window_optimizations(&win);

    let default_zoom = app
        .try_state::<PrefsState>()
        .map(|p| p.default_zoom())
        .unwrap_or(DEFAULT_ZOOM);
    app.state::<ZoomState>().set(label, default_zoom);
    let _ = win.set_zoom(default_zoom);

    let _ = win.set_focus();
    Ok(win)
}

pub fn open_preferences_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(win) = app.get_webview_window("preferences") {
        let _ = win.show();
        let _ = win.unminimize();
        let _ = win.set_focus();
        return Ok(());
    }

    let win = WebviewWindowBuilder::new(
        app,
        "preferences",
        WebviewUrl::App("preferences.html".into()),
    )
    .title("Preferências — Notion Linux")
    .inner_size(500.0, 520.0)
    .min_inner_size(420.0, 320.0)
    .resizable(true)
    .focused(true)
    .build()?;
    let _ = win.set_focus();
    Ok(())
}

pub fn focused_secondary_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|w| w.label() != "main" && w.is_focused().unwrap_or(false))
}

pub fn active_webview(app: &AppHandle) -> Option<Webview> {
    if let Some(sec) = focused_secondary_window(app) {
        if sec.label() != "preferences" {
            return app.get_webview(sec.label());
        }
    }
    active_main_tab_webview(app)
}

pub fn zoom_in(app: &AppHandle) {
    if let Some(wv) = active_webview(app) {
        let default_zoom = app.state::<PrefsState>().default_zoom();
        let level = app
            .state::<ZoomState>()
            .adjust(wv.label(), ZOOM_STEP, default_zoom);
        let _ = wv.set_zoom(level);
    }
}

pub fn zoom_out(app: &AppHandle) {
    if let Some(wv) = active_webview(app) {
        let default_zoom = app.state::<PrefsState>().default_zoom();
        let level = app
            .state::<ZoomState>()
            .adjust(wv.label(), -ZOOM_STEP, default_zoom);
        let _ = wv.set_zoom(level);
    }
}

pub fn zoom_reset(app: &AppHandle) {
    if let Some(wv) = active_webview(app) {
        let default_zoom = app.state::<PrefsState>().default_zoom();
        let level = app.state::<ZoomState>().reset_to(wv.label(), default_zoom);
        let _ = wv.set_zoom(level);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_state_clamps_and_resets() {
        let state = ZoomState::default();
        assert_eq!(state.adjust("tab-1", ZOOM_STEP, 1.0), 1.1);
        assert_eq!(state.adjust("tab-1", -ZOOM_STEP, 1.0), 1.0);
        for _ in 0..30 {
            state.adjust("tab-1", ZOOM_STEP, 1.0);
        }
        assert_eq!(state.adjust("tab-1", ZOOM_STEP, 1.0), MAX_ZOOM);
        assert_eq!(state.reset_to("tab-1", 1.2), 1.2);
        for _ in 0..30 {
            state.adjust("tab-1", -ZOOM_STEP, 1.2);
        }
        assert_eq!(state.adjust("tab-1", -ZOOM_STEP, 1.2), MIN_ZOOM);
    }
}
