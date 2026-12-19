use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use tauri::{
    webview::NewWindowResponse, AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::routing::{is_popup_in_app, is_web_navigation_url};

static WINDOW_COUNTER: AtomicUsize = AtomicUsize::new(1);

const MIN_ZOOM: f64 = 0.5;
const MAX_ZOOM: f64 = 2.5;
const ZOOM_STEP: f64 = 0.1;

#[derive(Default)]
pub struct ZoomState {
    levels: Mutex<HashMap<String, f64>>,
}

impl ZoomState {
    pub fn adjust(&self, label: &str, delta: f64) -> f64 {
        let mut map = self.levels.lock().expect("zoom mutex poisoned");
        let current = *map.get(label).unwrap_or(&1.0);
        let next = ((current + delta) * 10.0).round() / 10.0;
        let clamped = next.clamp(MIN_ZOOM, MAX_ZOOM);
        map.insert(label.to_string(), clamped);
        clamped
    }

    pub fn reset(&self, label: &str) -> f64 {
        let mut map = self.levels.lock().expect("zoom mutex poisoned");
        map.insert(label.to_string(), 1.0);
        1.0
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

    let win = WebviewWindowBuilder::new(app, label, WebviewUrl::External(target_url))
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
        .on_new_window(move |url, features| {
            if !is_popup_in_app(&url) {
                let _ = app_for_popup.opener().open_url(url.as_str(), None::<&str>);
                return NewWindowResponse::Deny;
            }

            let popup_label = next_window_label("popup");
            let app_for_popup_nav = app_for_popup.clone();
            let app_for_popup_new = app_for_popup.clone();
            let mut popup_builder =
                WebviewWindowBuilder::new(&app_for_popup, &popup_label, WebviewUrl::External(url))
                    .title("Notion — Autenticação")
                    .inner_size(520.0, 680.0)
                    .focused(true)
                    .window_features(features);
            if let Ok(popup_menu) = crate::build_app_menu(&app_for_popup) {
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
        })
        .build()?;

    let _ = win.set_focus();
    Ok(win)
}

pub fn focused_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.webview_windows()
        .into_values()
        .find(|w| w.is_focused().unwrap_or(false))
        .or_else(|| app.get_webview_window("main"))
}

pub fn zoom_in(app: &AppHandle) {
    if let Some(win) = focused_window(app) {
        let level = app.state::<ZoomState>().adjust(win.label(), ZOOM_STEP);
        let _ = win.set_zoom(level);
    }
}

pub fn zoom_out(app: &AppHandle) {
    if let Some(win) = focused_window(app) {
        let level = app.state::<ZoomState>().adjust(win.label(), -ZOOM_STEP);
        let _ = win.set_zoom(level);
    }
}

pub fn zoom_reset(app: &AppHandle) {
    if let Some(win) = focused_window(app) {
        let level = app.state::<ZoomState>().reset(win.label());
        let _ = win.set_zoom(level);
    }
}

pub fn navigate_to(win: &WebviewWindow, url: Url) {
    let _ = win.navigate(url);
    let _ = win.show();
    let _ = win.unminimize();
    let _ = win.set_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_state_clamps_and_resets() {
        let state = ZoomState::default();
        assert_eq!(state.adjust("main", ZOOM_STEP), 1.1);
        assert_eq!(state.adjust("main", -ZOOM_STEP), 1.0);
        for _ in 0..30 {
            state.adjust("main", ZOOM_STEP);
        }
        assert_eq!(state.adjust("main", ZOOM_STEP), MAX_ZOOM);
        assert_eq!(state.reset("main"), 1.0);
        for _ in 0..30 {
            state.adjust("main", -ZOOM_STEP);
        }
        assert_eq!(state.adjust("main", -ZOOM_STEP), MIN_ZOOM);
    }
}
