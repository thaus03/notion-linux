#[cfg(target_os = "linux")]
use std::cell::RefCell;

use tauri::{AppHandle, Window};

use crate::tabs::TabInfo;

#[cfg(target_os = "linux")]
const TABBAR_CSS: &str = r#"
.notion-tabbar {
    background-color: #1e1e1e;
    border-bottom: 1px solid #2f2f2f;
    padding: 3px 6px;
}
.notion-tab {
    background-color: #262626;
    border: 1px solid transparent;
    border-radius: 6px;
    padding: 0 2px;
}
.notion-tab-active {
    background-color: #333333;
    border: 1px solid #484848;
    border-radius: 6px;
    padding: 0 2px;
}
.notion-tab-unloaded {
    background-color: #212121;
    border: 1px dashed #3a3a3a;
    border-radius: 6px;
    padding: 0 2px;
}
.notion-tab-btn,
.notion-tab-close,
.notion-tabbar-action {
    background-image: none;
    background-color: transparent;
    border: none;
    box-shadow: none;
    color: #9a9a9a;
    min-height: 24px;
    min-width: 0;
    padding: 0 6px;
}
.notion-tab-active .notion-tab-btn {
    color: #ebebeb;
    font-weight: 600;
}
.notion-tab-unloaded .notion-tab-btn {
    color: #777777;
    font-style: italic;
}
.notion-tab-btn:hover,
.notion-tab-close:hover,
.notion-tabbar-action:hover {
    color: #ffffff;
}
.notion-tab-close {
    padding: 0 4px;
    border-radius: 4px;
}
.notion-tab-close:hover {
    background-color: rgba(255, 255, 255, 0.12);
}
.notion-tabbar-action {
    min-width: 26px;
    border-radius: 6px;
}
.notion-tabbar-action:hover {
    background-color: #2d2d2d;
}
"#;

#[cfg(target_os = "linux")]
struct NativeTabBar {
    tabs_box: gtk::Box,
}

#[cfg(target_os = "linux")]
thread_local! {
    static NATIVE_TABBAR: RefCell<Option<NativeTabBar>> = const { RefCell::new(None) };
    static CSS_LOADED: RefCell<bool> = const { RefCell::new(false) };
}

#[cfg(target_os = "linux")]
fn ensure_css_loaded() {
    use gtk::prelude::*;

    CSS_LOADED.with(|loaded| {
        if *loaded.borrow() {
            return;
        }
        let provider = gtk::CssProvider::new();
        if provider.load_from_data(TABBAR_CSS.as_bytes()).is_ok() {
            if let Some(screen) = gtk::gdk::Screen::default() {
                gtk::StyleContext::add_provider_for_screen(
                    &screen,
                    &provider,
                    gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
                );
            }
        }
        *loaded.borrow_mut() = true;
    });
}

#[cfg(target_os = "linux")]
pub fn attach(main: &Window, app: &AppHandle) -> tauri::Result<()> {
    if gtk::is_initialized_main_thread() {
        return attach_on_main_thread(main, app);
    }

    let main_clone = main.clone();
    let app_clone = app.clone();
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    app.run_on_main_thread(move || {
        let res = attach_on_main_thread(&main_clone, &app_clone);
        let _ = tx.send(res);
    })?;
    rx.recv().unwrap_or(Ok(()))
}

#[cfg(target_os = "linux")]
fn attach_on_main_thread(main: &Window, app: &AppHandle) -> tauri::Result<()> {
    use gtk::prelude::*;

    ensure_css_loaded();

    let vbox = main.default_vbox()?;

    let bar = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    bar.style_context().add_class("notion-tabbar");
    bar.set_size_request(-1, crate::tabs::TAB_BAR_HEIGHT as i32);

    let scroller = gtk::ScrolledWindow::new(gtk::Adjustment::NONE, gtk::Adjustment::NONE);
    scroller.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
    scroller.set_shadow_type(gtk::ShadowType::None);
    scroller.set_hexpand(true);

    let tabs_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    scroller.add(&tabs_box);
    bar.pack_start(&scroller, true, true, 0);

    let new_btn = gtk::Button::with_label("+");
    new_btn.style_context().add_class("notion-tabbar-action");
    new_btn.set_tooltip_text(Some("Nova aba (Ctrl+T)"));
    new_btn.set_can_focus(false);
    let app_for_new = app.clone();
    new_btn.connect_clicked(move |_| {
        let _ = crate::tabs::create_tab(&app_for_new, crate::default_url());
    });
    bar.pack_start(&new_btn, false, false, 0);

    let prefs_btn = gtk::Button::with_label("⚙");
    prefs_btn.style_context().add_class("notion-tabbar-action");
    prefs_btn.set_tooltip_text(Some("Preferências (Ctrl+,)"));
    prefs_btn.set_can_focus(false);
    let app_for_prefs = app.clone();
    prefs_btn.connect_clicked(move |_| {
        let _ = crate::window::open_preferences_window(&app_for_prefs);
    });
    bar.pack_start(&prefs_btn, false, false, 0);

    vbox.pack_start(&bar, false, false, 0);
    // Keep the tab bar directly beneath the GTK menu bar (index 0) and above the webview container.
    let child_count = vbox.children().len();
    if child_count > 1 {
        vbox.reorder_child(&bar, 1);
    }
    bar.show_all();

    NATIVE_TABBAR.with(|slot| {
        *slot.borrow_mut() = Some(NativeTabBar { tabs_box });
    });

    Ok(())
}

#[cfg(not(target_os = "linux"))]
pub fn attach(_main: &Window, _app: &AppHandle) -> tauri::Result<()> {
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn update(app: &AppHandle, tabs: &[TabInfo]) {
    let app_clone = app.clone();
    let tabs_owned = tabs.to_vec();
    let _ = app.run_on_main_thread(move || {
        render_on_main_thread(&app_clone, &tabs_owned);
    });
}

#[cfg(not(target_os = "linux"))]
pub fn update(_app: &AppHandle, _tabs: &[TabInfo]) {}

#[cfg(target_os = "linux")]
fn render_on_main_thread(app: &AppHandle, tabs: &[TabInfo]) {
    use gtk::prelude::*;

    NATIVE_TABBAR.with(|slot| {
        let borrow = slot.borrow();
        let Some(bar) = borrow.as_ref() else {
            return;
        };

        for child in bar.tabs_box.children() {
            bar.tabs_box.remove(&child);
        }

        for tab in tabs {
            let pill = gtk::Box::new(gtk::Orientation::Horizontal, 2);
            let ctx = pill.style_context();
            if tab.active {
                ctx.add_class("notion-tab-active");
            } else if tab.unloaded {
                ctx.add_class("notion-tab-unloaded");
            } else {
                ctx.add_class("notion-tab");
            }

            let title_label = gtk::Label::new(Some(&tab.title));
            title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
            title_label.set_max_width_chars(24);
            title_label.set_xalign(0.0);

            let title_btn = gtk::Button::new();
            title_btn.add(&title_label);
            title_btn.style_context().add_class("notion-tab-btn");
            title_btn.set_can_focus(false);
            if tab.unloaded {
                title_btn.set_tooltip_text(Some(&format!(
                    "{} — suspensa para economizar memória (clique para recarregar)",
                    tab.title
                )));
            } else {
                title_btn.set_tooltip_text(Some(&tab.title));
            }

            let app_for_switch = app.clone();
            let id_for_switch = tab.id.clone();
            title_btn.connect_clicked(move |_| {
                crate::tabs::switch_tab(&app_for_switch, &id_for_switch);
            });

            let app_for_mid = app.clone();
            let id_for_mid = tab.id.clone();
            title_btn.connect_button_release_event(move |_, ev| {
                if ev.button() == 2 {
                    crate::tabs::close_tab(&app_for_mid, &id_for_mid);
                    gtk::glib::Propagation::Stop
                } else {
                    gtk::glib::Propagation::Proceed
                }
            });

            let close_btn = gtk::Button::with_label("×");
            close_btn.style_context().add_class("notion-tab-close");
            close_btn.set_tooltip_text(Some("Fechar aba (Ctrl+W)"));
            close_btn.set_can_focus(false);
            let app_for_close = app.clone();
            let id_for_close = tab.id.clone();
            close_btn.connect_clicked(move |_| {
                crate::tabs::close_tab(&app_for_close, &id_for_close);
            });

            pill.pack_start(&title_btn, true, true, 0);
            pill.pack_start(&close_btn, false, false, 0);
            bar.tabs_box.pack_start(&pill, false, false, 0);
        }

        bar.tabs_box.show_all();
    });
}

#[cfg(target_os = "linux")]
pub fn detach(app: &AppHandle) {
    if gtk::is_initialized_main_thread() {
        NATIVE_TABBAR.with(|slot| {
            *slot.borrow_mut() = None;
        });
    } else {
        let _ = app.run_on_main_thread(|| {
            NATIVE_TABBAR.with(|slot| {
                *slot.borrow_mut() = None;
            });
        });
    }
}

#[cfg(not(target_os = "linux"))]
pub fn detach(_app: &AppHandle) {}
