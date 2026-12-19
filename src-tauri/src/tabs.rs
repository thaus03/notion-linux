use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{
    webview::WebviewBuilder, AppHandle, LogicalPosition, LogicalSize, Manager, Rect, Webview,
    WebviewUrl, Window, WindowBuilder,
};
use tauri_plugin_opener::OpenerExt;
use url::Url;

use crate::prefs::PrefsState;
use crate::routing::{is_notion_host, is_web_navigation_url};
use crate::window::{handle_new_window, ZoomState};

pub const TAB_BAR_HEIGHT: f64 = 36.0;
const MENU_BAR_OFFSET: f64 = 26.0;
const DEFAULT_TAB_TITLE: &str = "Notion";
const REAPER_POLL_SECS: u64 = 5;

static TAB_COUNTER: AtomicUsize = AtomicUsize::new(1);

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct TabInfo {
    pub id: String,
    pub title: String,
    pub active: bool,
    pub unloaded: bool,
}

#[derive(Debug, Clone)]
pub struct RemovedTabResult {
    pub next_active: Option<(String, Option<Url>)>,
    pub snapshot: Vec<TabInfo>,
}

#[derive(Debug, Clone)]
struct TabEntry {
    id: String,
    title: String,
    url: Url,
    loaded: bool,
    inactive_since: Option<Instant>,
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
    pub fn add_tab(&self, id: String, title: String, url: Url) -> Vec<TabInfo> {
        let now = Instant::now();
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        mark_previous_active_inactive(&mut inner, now);
        inner.tabs.push(TabEntry {
            id: id.clone(),
            title,
            url,
            loaded: true,
            inactive_since: None,
        });
        inner.active_id = Some(id);
        snapshot_inner(&inner)
    }

    pub fn switch_to(&self, id: &str) -> Option<(Option<Url>, Vec<TabInfo>)> {
        let now = Instant::now();
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        let idx = inner.tabs.iter().position(|t| t.id == id)?;
        if inner.active_id.as_deref() != Some(id) {
            mark_previous_active_inactive(&mut inner, now);
        }
        inner.tabs[idx].inactive_since = None;
        let reload_url = if !inner.tabs[idx].loaded {
            Some(inner.tabs[idx].url.clone())
        } else {
            None
        };
        inner.active_id = Some(id.to_string());
        Some((reload_url, snapshot_inner(&inner)))
    }

    pub fn switch_relative(&self, delta: isize) -> Option<(String, Option<Url>, Vec<TabInfo>)> {
        let now = Instant::now();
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
        if next_idx != current_idx {
            mark_previous_active_inactive(&mut inner, now);
        }
        inner.tabs[next_idx].inactive_since = None;
        let next_id = inner.tabs[next_idx].id.clone();
        let reload_url = if !inner.tabs[next_idx].loaded {
            Some(inner.tabs[next_idx].url.clone())
        } else {
            None
        };
        inner.active_id = Some(next_id.clone());
        Some((next_id, reload_url, snapshot_inner(&inner)))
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

    pub fn update_url(&self, id: &str, url: Url) {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        if let Some(entry) = inner.tabs.iter_mut().find(|t| t.id == id) {
            entry.url = url;
        }
    }

    pub fn mark_loaded(&self, id: &str) -> Option<Vec<TabInfo>> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        if let Some(entry) = inner.tabs.iter_mut().find(|t| t.id == id) {
            entry.loaded = true;
            return Some(snapshot_inner(&inner));
        }
        None
    }

    pub fn mark_unloaded(&self, id: &str, final_url: Option<Url>) -> Option<Vec<TabInfo>> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        if inner.active_id.as_deref() == Some(id) {
            return None;
        }
        if let Some(entry) = inner.tabs.iter_mut().find(|t| t.id == id) {
            if !entry.loaded {
                return None;
            }
            if let Some(url) = final_url {
                entry.url = url;
            }
            entry.loaded = false;
            return Some(snapshot_inner(&inner));
        }
        None
    }

    pub fn stale_loaded_tabs(&self, now: Instant, timeout: Duration) -> Vec<String> {
        let inner = self.inner.lock().expect("tabs mutex poisoned");
        inner
            .tabs
            .iter()
            .filter(|t| {
                t.loaded
                    && inner.active_id.as_deref() != Some(t.id.as_str())
                    && t.inactive_since
                        .is_some_and(|since| now.saturating_duration_since(since) >= timeout)
            })
            .map(|t| t.id.clone())
            .collect()
    }

    pub fn inactive_loaded_tabs(&self) -> Vec<String> {
        let inner = self.inner.lock().expect("tabs mutex poisoned");
        inner
            .tabs
            .iter()
            .filter(|t| t.loaded && inner.active_id.as_deref() != Some(t.id.as_str()))
            .map(|t| t.id.clone())
            .collect()
    }

    pub fn remove_tab(&self, id: &str) -> Option<RemovedTabResult> {
        let mut inner = self.inner.lock().expect("tabs mutex poisoned");
        let pos = inner.tabs.iter().position(|t| t.id == id)?;
        inner.tabs.remove(pos);
        if inner.active_id.as_deref() == Some(id) {
            let next_active = if inner.tabs.is_empty() {
                None
            } else {
                let next_idx = pos.min(inner.tabs.len() - 1);
                inner.tabs[next_idx].inactive_since = None;
                Some(inner.tabs[next_idx].id.clone())
            };
            inner.active_id = next_active;
        }
        let next_active = inner.active_id.clone().map(|aid| {
            let reload_url = inner
                .tabs
                .iter()
                .find(|t| t.id == aid && !t.loaded)
                .map(|t| t.url.clone());
            (aid, reload_url)
        });
        Some(RemovedTabResult {
            next_active,
            snapshot: snapshot_inner(&inner),
        })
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

fn mark_previous_active_inactive(inner: &mut TabsInner, now: Instant) {
    if let Some(prev_id) = inner.active_id.as_deref() {
        if let Some(prev) = inner.tabs.iter_mut().find(|t| t.id == prev_id) {
            prev.inactive_since = Some(now);
        }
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
            unloaded: !t.loaded,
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

fn refresh_tabbar(app: &AppHandle, tabs: &[TabInfo]) {
    crate::tabbar_gtk::update(app, tabs);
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

fn attach_tab_webview(
    app: &AppHandle,
    main: &Window,
    tab_id: &str,
    url: Url,
) -> tauri::Result<Webview> {
    let (logical_w, logical_h) = current_main_logical_size(main);
    let (content_w, content_h) = content_dimensions(logical_w, logical_h);

    let app_for_nav = app.clone();
    let tab_id_for_nav = tab_id.to_string();
    let app_for_popup = app.clone();
    let app_for_title = app.clone();
    let tab_id_for_title = tab_id.to_string();

    let mut builder = WebviewBuilder::new(tab_id, WebviewUrl::External(url))
        .on_navigation(move |nav_url| {
            if is_web_navigation_url(nav_url) {
                if nav_url.host_str().is_some_and(is_notion_host) {
                    app_for_nav
                        .state::<TabsState>()
                        .update_url(&tab_id_for_nav, nav_url.clone());
                }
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
                refresh_tabbar(&app_for_title, &tabs);
            }
        });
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

    // Native GTK3 tab bar sits above the WebviewContainer in default_vbox,
    // so child webviews start at (0, 0) inside the container.
    let webview = main.add_child(
        builder,
        LogicalPosition::new(0.0, 0.0),
        LogicalSize::new(content_w, content_h),
    )?;
    crate::webkit_opt::apply_webview_optimizations(&webview);

    let zoom = app
        .state::<ZoomState>()
        .get(tab_id)
        .unwrap_or_else(|| app.state::<PrefsState>().default_zoom());
    app.state::<ZoomState>().set(tab_id, zoom);
    let _ = webview.set_zoom(zoom);

    Ok(webview)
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

    crate::tabbar_gtk::attach(&main, app)?;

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
    attach_tab_webview(app, &main, &tab_id, url.clone())?;

    let snapshot =
        app.state::<TabsState>()
            .add_tab(tab_id.clone(), DEFAULT_TAB_TITLE.to_string(), url);
    refresh_tabbar(app, &snapshot);

    show_main_window(app);
    Ok(tab_id)
}

fn ensure_tab_loaded_if_needed(app: &AppHandle, tab_id: &str, reload_url: Option<Url>) {
    if let Some(url) = reload_url {
        if let Some(main) = app.get_window("main") {
            if app.get_webview(tab_id).is_none()
                && attach_tab_webview(app, &main, tab_id, url).is_ok()
            {
                if let Some(snapshot) = app.state::<TabsState>().mark_loaded(tab_id) {
                    refresh_tabbar(app, &snapshot);
                }
            }
        }
    }
}

pub fn switch_tab(app: &AppHandle, tab_id: &str) {
    if let Some((reload_url, snapshot)) = app.state::<TabsState>().switch_to(tab_id) {
        ensure_tab_loaded_if_needed(app, tab_id, reload_url);
        sync_tab_visibility(app, tab_id);
        let latest = app.state::<TabsState>().snapshot();
        refresh_tabbar(
            app,
            if latest.is_empty() {
                &snapshot
            } else {
                &latest
            },
        );
    }
}

pub fn switch_tab_relative(app: &AppHandle, delta: isize) {
    if let Some((next_id, reload_url, snapshot)) = app.state::<TabsState>().switch_relative(delta) {
        ensure_tab_loaded_if_needed(app, &next_id, reload_url);
        sync_tab_visibility(app, &next_id);
        let latest = app.state::<TabsState>().snapshot();
        refresh_tabbar(
            app,
            if latest.is_empty() {
                &snapshot
            } else {
                &latest
            },
        );
    }
}

pub fn unload_tab(app: &AppHandle, tab_id: &str) {
    // Capture the live URL (including SPA history.pushState routes) before closing.
    let final_url = app
        .get_webview(tab_id)
        .and_then(|wv| wv.url().ok())
        .filter(is_web_navigation_url);

    if let Some(snapshot) = app.state::<TabsState>().mark_unloaded(tab_id, final_url) {
        if let Some(wv) = app.get_webview(tab_id) {
            let _ = wv.close();
        }
        refresh_tabbar(app, &snapshot);
    }
}

pub fn unload_all_inactive_tabs(app: &AppHandle) {
    let ids = app.state::<TabsState>().inactive_loaded_tabs();
    for id in ids {
        unload_tab(app, &id);
    }
}

pub fn start_inactive_tab_reaper(app: AppHandle) {
    std::thread::Builder::new()
        .name("notion-tab-reaper".into())
        .spawn(move || loop {
            std::thread::sleep(Duration::from_secs(REAPER_POLL_SECS));
            let timeout_secs = app.state::<PrefsState>().inactive_tab_unload_secs();
            if timeout_secs == 0 {
                continue;
            }
            let stale = app
                .state::<TabsState>()
                .stale_loaded_tabs(Instant::now(), Duration::from_secs(timeout_secs));
            if stale.is_empty() {
                continue;
            }
            let app_for_main = app.clone();
            let _ = app.run_on_main_thread(move || {
                for id in stale {
                    unload_tab(&app_for_main, &id);
                }
            });
        })
        .ok();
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

    if let Some(removed) = tabs_state.remove_tab(tab_id) {
        if let Some(wv) = app.get_webview(tab_id) {
            let _ = wv.close();
        }
        app.state::<ZoomState>().remove(tab_id);
        if let Some((active, reload_url)) = removed.next_active {
            ensure_tab_loaded_if_needed(app, &active, reload_url);
            sync_tab_visibility(app, &active);
        }
        let latest = app.state::<TabsState>().snapshot();
        refresh_tabbar(
            app,
            if latest.is_empty() {
                &removed.snapshot
            } else {
                &latest
            },
        );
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

    for id in app.state::<TabsState>().tab_ids() {
        if let Some(tab) = app.get_webview(&id) {
            let _ = tab.set_bounds(Rect {
                position: LogicalPosition::new(0.0, 0.0).into(),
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

    fn test_url(path: &str) -> Url {
        Url::parse(&format!("https://www.notion.so/{path}")).unwrap()
    }

    #[test]
    fn manages_tab_lifecycle_and_active_selection() {
        let state = TabsState::default();
        let s1 = state.add_tab("tab-1".into(), "Notion".into(), test_url("a"));
        assert_eq!(s1.len(), 1);
        assert!(s1[0].active);
        assert!(!s1[0].unloaded);

        let s2 = state.add_tab("tab-2".into(), "Docs".into(), test_url("b"));
        assert_eq!(s2.len(), 2);
        assert!(!s2[0].active);
        assert!(s2[1].active);
        assert_eq!(state.active_id().as_deref(), Some("tab-2"));

        let (next_id, reload_url, s3) = state.switch_relative(1).unwrap();
        assert_eq!(next_id, "tab-1");
        assert!(reload_url.is_none());
        assert!(s3[0].active);

        let s4 = state
            .update_title("tab-1", "  Roadmap — Notion  ".into())
            .unwrap();
        assert_eq!(s4[0].title, "Roadmap — Notion");

        let removed = state.remove_tab("tab-1").unwrap();
        assert_eq!(removed.next_active.unwrap().0, "tab-2");
        assert_eq!(removed.snapshot.len(), 1);
        assert!(removed.snapshot[0].active);
    }

    #[test]
    fn switch_relative_wraps_backward() {
        let state = TabsState::default();
        state.add_tab("tab-1".into(), "A".into(), test_url("1"));
        state.add_tab("tab-2".into(), "B".into(), test_url("2"));
        state.add_tab("tab-3".into(), "C".into(), test_url("3"));
        state.switch_to("tab-1");

        let (prev_id, _, _) = state.switch_relative(-1).unwrap();
        assert_eq!(prev_id, "tab-3");
    }

    #[test]
    fn unloads_stale_inactive_tabs_and_reloads_saved_url_on_return() {
        let state = TabsState::default();
        state.add_tab("tab-1".into(), "Page A".into(), test_url("page-a"));
        state.add_tab("tab-2".into(), "Page B".into(), test_url("page-b"));

        // tab-1 is now inactive; check stale detection with a future timestamp.
        let future = Instant::now() + Duration::from_secs(35);
        assert_eq!(
            state.stale_loaded_tabs(future, Duration::from_secs(30)),
            vec!["tab-1".to_string()]
        );

        // Active tab cannot be unloaded.
        assert!(state.mark_unloaded("tab-2", None).is_none());

        // Unloading tab-1 stores its latest SPA URL.
        let updated_url = test_url("page-a-edited");
        let snap = state
            .mark_unloaded("tab-1", Some(updated_url.clone()))
            .unwrap();
        assert!(snap[0].unloaded);
        assert!(!snap[1].unloaded);

        // Switching back to tab-1 returns the saved URL to reload.
        let (reload_url, _) = state.switch_to("tab-1").unwrap();
        assert_eq!(reload_url, Some(updated_url));

        let loaded_snap = state.mark_loaded("tab-1").unwrap();
        assert!(!loaded_snap[0].unloaded);
    }
}
