use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::{
    webview::WebviewBuilder, AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Rect,
    Webview, WebviewUrl, Window, WindowBuilder,
};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::prefs::PrefsState;
use crate::routing::is_web_navigation_url;
use crate::window::{handle_new_window, ZoomState};

pub const TABBAR_LABEL: &str = "tabbar";
pub const TAB_BAR_HEIGHT: f64 = 38.0;
const MENU_BAR_OFFSET: f64 = 26.0;
const DEFAULT_TAB_TITLE: &str = "Notion";

static TAB_COUNTER: AtomicUsize = AtomicUsize::new(1);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TabInfo {
    pub id: String,
    pub title: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
struct TabEntry {
    id: String,
    title: String,
}

#[derive(Debug, Default)]
struct TabsInner {
    tabs: Vec<TabEntry>,
    active_id: Option<String>,
}

#[derive(Default)]
pub struct TabsState {
    inner: Mutex<TabsInner>,
}

impl TabsState {
    pub fn add_tab(&self, id: String, title: String) -> Vec<TabInfo> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        inner.tabs.push(TabEntry {
            id: id.clone(),
            title,
        });
        inner.active_id = Some(id);
        snapshot_inner(&inner)
    }

    pub fn switch_to(&self, id: &str) -> Option<Vec<TabInfo>> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        if inner.tabs.iter().any(|t| t.id == id) {
            inner.active_id = Some(id.to_string());
            Some(snapshot_inner(&inner))
        } else {
            None
        }
    }

    pub fn switch_relative(&self, delta: isize) -> Option<(String, Vec<TabInfo>)> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        let len = inner.tabs.len();
        if len <= 1 {
            return None;
        }
        let current_idx = inner
            .active_id
            .as_deref()
            .and_then(|aid| inner.tabs.iter().position(|t| t.id == aid))
            .unwrap_or(0);
        let next_idx = ((current_idx as isize + delta).rem_euclid(len as isize)) as usize;
        let next_id = inner.tabs[next_idx].id.clone();
        inner.active_id = Some(next_id.clone());
        Some((next_id, snapshot_inner(&inner)))
    }

    pub fn update_title(&self, id: &str, title: String) -> Option<Vec<TabInfo>> {
        let cleaned = title.trim();
        let display = if cleaned.is_empty() {
            DEFAULT_TAB_TITLE.to_string()
        } else {
            cleaned.to_string()
        };
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        if let Some(entry) = inner.tabs.iter_mut().find(|t| t.id == id) {
            if entry.title != display {
                entry.title = display;
                return Some(snapshot_inner(&inner));
            }
        }
        None
    }

    pub fn remove_tab(&self, id: &str) -> Option<(Option<String>, Vec<TabInfo>)> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        let pos = inner.tabs.iter().position(|t| t.id == id)?;
        inner.tabs.remove(pos);
        if inner.active_id.as_deref() == Some(id) {
            let next_active = if inner.tabs.is_empty() {
                None
            } else {
                let next_idx = pos.min(inner.tabs.len() - 1);
                Some(inner.tabs[next_idx].id.clone())
            };
            inner.active_id = next_active;
        }
        let active = inner.active_id.clone();
        Some((active, snapshot_inner(&inner)))
    }

    pub fn active_id(&self) -> Option<String> {
        self.inner
            .lock()
            .expect("tabs mutex poisoned")
            .active_id
            .clone()
    }

    pub fn tab_ids(&self) -> Vec<String> {
        self.inner
            .lock()
            .expect("tabs mutex poisoned")
            .tabs
            .iter()
            .map(|t| t.id.clone())
            .collect()
    }

    pub fn count(&self) -> usize {
        self.inner.lock().expect("tabs mutex poisoned").tabs.len()
    }

    pub fn snapshot(&self) -> Vec<TabInfo> {
        let inner = self.inner.lock().expect("tabs mutex poisoned");
        snapshot_inner(&inner)
    }

    pub fn clear(&self) {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        inner.tabs.clear();
        inner.active_id = None;
    }
}

fn snapshot_inner(inner: &TabsInner) -> Vec<TabInfo> {
    inner
        .tabs
        .iter()
        .map(|t| TabInfo {
            id: t.id.clone(),
            title: t.title.clone(),
            active: inner.active_id.as_deref() == Some(t.id.as_str()),
        })
        .collect()
}

fn next_tab_id() -> String {
    let id = TAB_COUNTER.fetch_add(1, Ordering::SeqCst);
    format!("tab-{id}")
}

fn content_dimensions(logical_width: f64, logical_height: f64) -> (f64, f64) {
    let w = logical_width.max(320.0);
    let h = (logical_height - TAB_BAR_HEIGHT - MENU_BAR_OFFSET).max(160.0);
    (w, h)
}

fn current_main_logical_size(main: &Window) -> (f64, f64) {
    let scale = main.scale_factor().unwrap_or(1.0);
    match main.inner_size() {
        Ok(size) => {
            let logical = size.to_logical::<f64>(scale);
            (logical.width.max(320.0), logical.height.max(240.0))
        }
        Err(_) => (1280.0, 800.0),
    }
}

fn emit_tabs_updated(app: &AppHandle, tabs: &[TabInfo]) {
    let _ = app.emit_to(TABBAR_LABEL, "tabs-updated", tabs);
}

fn sync_tab_visibility(app: &AppHandle, active_id: &str) {
    let ids = app.state::<TabsState>().tab_ids();
    for id in ids {
        if let Some(wv) = app.get_webview(&id) {
            if id == active_id {
                let _ = wv.show();
                let _ = wv.set_focus();
            } else {
                let _ = wv.hide();
            }
        }
    }
}

pub fn sync_active_tab_visibility(app: &AppHandle) {
    if let Some(active_id) = app.state::<TabsState>().active_id() {
        sync_tab_visibility(app, &active_id);
    }
}

pub fn show_main_window(app: &AppHandle) {
    if let Some(main) = app.get_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
        // On GTK3, window.show() calls show_all() recursively on children,
        // so re-hide inactive tab webviews immediately afterward.
        sync_active_tab_visibility(app);
    }
}

pub fn spawn_main_window(app: &AppHandle, initial_url: Url) -> tauri::Result<Window> {
    app.state::<TabsState>().clear();
    let window_menu = crate::build_app_menu(app)?;
    let main = WindowBuilder::new(app, "main")
        .title("Notion Linux")
        .inner_size(1280.0, 800.0)
        .min_inner_size(640.0, 480.0)
        .menu(window_menu)
        .focused(true)
        .build()?;

    let (w, _) = current_main_logical_size(&main);
    let tabbar_builder = WebviewBuilder::new(TABBAR_LABEL, WebviewUrl::App("tabbar.html".into()));
    let _tabbar = main.add_child(
        tabbar_builder,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(w, TAB_BAR_HEIGHT),
    )?;

    let _ = create_tab(app, initial_url)?;
    let _ = main.set_focus();
    Ok(main)
}

pub fn create_tab(app: &AppHandle, url: Url) -> tauri::Result<String> {
    let Some(main) = app.get_window("main") else {
        spawn_main_window(app, url)?;
        return Ok(app
            .state::<TabsState>()
            .active_id()
            .unwrap_or_else(|| "tab-1".to_string()));
    };

    let tab_id = next_tab_id();
    let (logical_w, logical_h) = current_main_logical_size(&main);
    let (content_w, content_h) = content_dimensions(logical_w, logical_h);

    let app_for_nav = app.clone();
    let app_for_popup = app.clone();
    let app_for_title = app.clone();
    let tab_id_for_title = tab_id.clone();

    let mut builder = WebviewBuilder::new(&tab_id, WebviewUrl::External(url))
        .on_navigation(move |nav_url| {
            if is_web_navigation_url(nav_url) {
                true
            } else {
                let _ = app_for_nav
                    .opener()
                    .open_url(nav_url.as_str(), None::<&str>);
                false
            }
        })
        .on_new_window(move |new_url, features| {
            handle_new_window(&app_for_popup, new_url, features)
        })
        .on_document_title_changed(move |_webview, title| {
            if let Some(tabs) = app_for_title
                .state::<TabsState>()
                .update_title(&tab_id_for_title, title)
            {
                emit_tabs_updated(&app_for_title, &tabs);
            }
        });
    if let Some(init_script) = crate::storage::notion_init_script() {
        builder = builder.initialization_script(init_script);
    }

    let webview = main.add_child(
        builder,
        LogicalPosition::new(0.0, TAB_BAR_HEIGHT),
        LogicalSize::new(content_w, content_h),
    )?;

    let default_zoom = app.state::<PrefsState>().default_zoom();
    app.state::<ZoomState>().set(&tab_id, default_zoom);
    let _ = webview.set_zoom(default_zoom);

    let snapshot = app
        .state::<TabsState>()
        .add_tab(tab_id.clone(), DEFAULT_TAB_TITLE.to_string());
    emit_tabs_updated(app, &snapshot);

    show_main_window(app);
    Ok(tab_id)
}

pub fn switch_tab(app: &AppHandle, tab_id: &str) {
    if let Some(snapshot) = app.state::<TabsState>().switch_to(tab_id) {
        sync_tab_visibility(app, tab_id);
        emit_tabs_updated(app, &snapshot);
    }
}

pub fn switch_tab_relative(app: &AppHandle, delta: isize) {
    if let Some((next_id, snapshot)) = app.state::<TabsState>().switch_relative(delta) {
        sync_tab_visibility(app, &next_id);
        emit_tabs_updated(app, &snapshot);
    }
}

pub fn close_tab(app: &AppHandle, tab_id: &str) {
    let tabs_state = app.state::<TabsState>();
    if tabs_state.count() <= 1 {
        if let Some(main) = app.get_window("main") {
            if app.state::<PrefsState>().effective_minimize_to_tray() {
                let _ = main.hide();
            } else {
                let _ = main.close();
            }
        }
        return;
    }

    if let Some((next_active, snapshot)) = tabs_state.remove_tab(tab_id) {
        if let Some(wv) = app.get_webview(tab_id) {
            let _ = wv.close();
        }
        app.state::<ZoomState>().remove(tab_id);
        if let Some(active) = next_active {
            sync_tab_visibility(app, &active);
        }
        emit_tabs_updated(app, &snapshot);
    }
}

pub fn relayout_main_window(app: &AppHandle, physical_width: u32, physical_height: u32) {
    let Some(main) = app.get_window("main") else {
        return;
    };
    let scale = main.scale_factor().unwrap_or(1.0);
    let logical_w = (physical_width as f64 / scale).max(320.0);
    let logical_h = (physical_height as f64 / scale).max(240.0);
    let (content_w, content_h) = content_dimensions(logical_w, logical_h);

    if let Some(tabbar) = app.get_webview(TABBAR_LABEL) {
        let _ = tabbar.set_bounds(Rect {
            position: LogicalPosition::new(0.0, 0.0).into(),
            size: LogicalSize::new(logical_w, TAB_BAR_HEIGHT).into(),
        });
    }

    for id in app.state::<TabsState>().tab_ids() {
        if let Some(tab) = app.get_webview(&id) {
            let _ = tab.set_bounds(Rect {
                position: LogicalPosition::new(0.0, TAB_BAR_HEIGHT).into(),
                size: LogicalSize::new(content_w, content_h).into(),
            });
        }
    }
}

pub fn active_main_tab_webview(app: &AppHandle) -> Option<Webview> {
    let active_id = app.state::<TabsState>().active_id()?;
    app.get_webview(&active_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manages_tab_lifecycle_and_active_selection() {
        let state = TabsState::default();
        let s1 = state.add_tab("tab-1".into(), "Notion".into());
        assert_eq!(s1.len(), 1);
        assert!(s1[0].active);

        let s2 = state.add_tab("tab-2".into(), "Docs".into());
        assert_eq!(s2.len(), 2);
        assert!(!s2[0].active);
        assert!(s2[1].active);
        assert_eq!(state.active_id().as_deref(), Some("tab-2"));

        let (next_id, s3) = state.switch_relative(1).unwrap();
        assert_eq!(next_id, "tab-1");
        assert!(s3[0].active);

        let s4 = state
            .update_title("tab-1", "  Roadmap — Notion  ".into())
            .unwrap();
        assert_eq!(s4[0].title, "Roadmap — Notion");

        let (remaining_active, s5) = state.remove_tab("tab-1").unwrap();
        assert_eq!(remaining_active.as_deref(), Some("tab-2"));
        assert_eq!(s5.len(), 1);
        assert!(s5[0].active);
    }

    #[test]
    fn switch_relative_wraps_backward() {
        let state = TabsState::default();
        state.add_tab("tab-1".into(), "A".into());
        state.add_tab("tab-2".into(), "B".into());
        state.add_tab("tab-3".into(), "C".into());
        state.switch_to("tab-1");

        let (prev_id, _) = state.switch_relative(-1).unwrap();
        assert_eq!(prev_id, "tab-3");
    }
}
