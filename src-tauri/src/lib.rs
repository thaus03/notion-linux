pub mod gpu;
pub mod prefs;
pub mod routing;
pub mod shortcut;
pub mod storage;
pub mod tabs;
pub mod window;

use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WindowEvent,
};
use tauri_plugin_deep_link::DeepLinkExt;
use url::Url;

use crate::prefs::{Preferences, PrefsState};
use crate::routing::{notion_deep_link_to_https, DEFAULT_NOTION_URL};
use crate::shortcut::{apply_global_shortcut, parse_shortcut, ShortcutStatus};
use crate::tabs::{
    active_main_tab_webview, close_tab, create_tab, relayout_main_window, show_main_window,
    spawn_main_window, switch_tab, switch_tab_relative, TabInfo, TabsState,
};
use crate::window::{
    active_webview, focused_secondary_window, next_window_label, open_preferences_window,
    spawn_notion_window, zoom_in, zoom_out, zoom_reset, ZoomState,
};

struct AppRuntime {
    quitting: AtomicBool,
}

#[derive(Serialize)]
struct PreferencesView {
    preferences: Preferences,
    shortcut_warning: Option<String>,
}

fn default_url() -> Url {
    Url::parse(DEFAULT_NOTION_URL).expect("valid default Notion URL")
}

fn extract_deep_link(args: &[String]) -> Option<Url> {
    args.iter()
        .skip(1)
        .find_map(|arg| notion_deep_link_to_https(arg))
}

pub(crate) fn toggle_or_focus_main_window(app: &AppHandle) {
    if let Some(win) = app.get_window("main") {
        let visible = win.is_visible().unwrap_or(false);
        let focused = win.is_focused().unwrap_or(false);
        if visible && focused {
            let _ = win.hide();
        } else {
            show_main_window(app);
        }
    } else {
        let _ = spawn_main_window(app, default_url());
    }
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            show_main_window(app);
        }
    } else {
        let _ = spawn_main_window(app, default_url());
    }
}

fn open_url_in_main(app: &AppHandle, target: Url) {
    if app.get_window("main").is_some() {
        if let Some(wv) = active_main_tab_webview(app) {
            let _ = wv.navigate(target);
        } else {
            let _ = create_tab(app, target);
        }
        show_main_window(app);
    } else {
        let _ = spawn_main_window(app, target);
    }
}

fn clear_local_data_keep_login(app: &AppHandle) {
    let data_dir = match app.path().app_data_dir() {
        Ok(dir) => dir,
        Err(err) => {
            eprintln!("notion-linux: não foi possível localizar diretório de dados ({err}); limpeza cancelada.");
            return;
        }
    };
    if let Err(err) = crate::storage::backup_local_storage_dir(&data_dir) {
        eprintln!(
            "notion-linux: falha ao fazer backup de localstorage ({err}); limpeza cancelada."
        );
        return;
    }
    let clear_and_reload =
        "try { window.localStorage.clear(); } catch (_) {} window.location.reload();";
    for tab_id in app.state::<TabsState>().tab_ids() {
        if let Some(wv) = app.get_webview(&tab_id) {
            let _ = wv.eval(clear_and_reload);
        }
    }
    for (label, win) in app.webview_windows() {
        if label.starts_with("window-") {
            let _ = win.eval(clear_and_reload);
        }
    }
}

fn quit_app(app: &AppHandle) {
    app.state::<AppRuntime>()
        .quitting
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

#[tauri::command]
fn list_tabs_cmd(app: AppHandle) -> Vec<TabInfo> {
    app.state::<TabsState>().snapshot()
}

#[tauri::command]
fn create_tab_cmd(app: AppHandle) -> Result<String, String> {
    create_tab(&app, default_url()).map_err(|e| e.to_string())
}

#[tauri::command]
fn switch_tab_cmd(app: AppHandle, tab_id: String) {
    switch_tab(&app, &tab_id);
}

#[tauri::command]
fn close_tab_cmd(app: AppHandle, tab_id: String) {
    close_tab(&app, &tab_id);
}

#[tauri::command]
fn open_preferences_cmd(app: AppHandle) -> Result<(), String> {
    open_preferences_window(&app).map_err(|e| e.to_string())
}

#[tauri::command]
fn close_preferences_cmd(app: AppHandle) {
    if let Some(win) = app.get_webview_window("preferences") {
        let _ = win.close();
    }
}

#[tauri::command]
fn get_preferences_view(app: AppHandle) -> PreferencesView {
    PreferencesView {
        preferences: app.state::<PrefsState>().get(),
        shortcut_warning: app.state::<ShortcutStatus>().get_warning(),
    }
}

#[tauri::command]
fn save_preferences(app: AppHandle, prefs: Preferences) -> Result<PreferencesView, String> {
    parse_shortcut(&prefs.global_shortcut)?;
    let saved = app.state::<PrefsState>().update(prefs)?;
    let shortcut_warning = apply_global_shortcut(&app, &saved.global_shortcut)?;
    Ok(PreferencesView {
        preferences: saved,
        shortcut_warning,
    })
}

pub(crate) fn build_app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let new_tab = MenuItem::with_id(app, "new_tab", "Nova aba", true, Some("Ctrl+T"))?;
    let new_window = MenuItem::with_id(app, "new_window", "Nova janela", true, Some("Ctrl+N"))?;
    let close_item = MenuItem::with_id(
        app,
        "close_window",
        "Fechar aba / janela",
        true,
        Some("Ctrl+W"),
    )?;
    let preferences = MenuItem::with_id(app, "preferences", "Preferências…", true, Some("Ctrl+,"))?;
    let clear_local_data = MenuItem::with_id(
        app,
        "clear_local_data",
        "Limpar dados locais (manter login)",
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, Some("Ctrl+Q"))?;

    let file_menu = Submenu::with_items(
        app,
        "Arquivo",
        true,
        &[
            &new_tab,
            &new_window,
            &close_item,
            &PredefinedMenuItem::separator(app)?,
            &preferences,
            &clear_local_data,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let back = MenuItem::with_id(app, "nav_back", "Voltar", true, Some("Alt+Left"))?;
    let forward = MenuItem::with_id(app, "nav_forward", "Avançar", true, Some("Alt+Right"))?;
    let next_tab = MenuItem::with_id(app, "next_tab", "Próxima aba", true, Some("Ctrl+PageDown"))?;
    let prev_tab = MenuItem::with_id(app, "prev_tab", "Aba anterior", true, Some("Ctrl+PageUp"))?;
    let reload = MenuItem::with_id(app, "nav_reload", "Recarregar", true, Some("Ctrl+R"))?;
    let home = MenuItem::with_id(app, "nav_home", "Início", true, Some("Alt+Home"))?;

    let nav_menu = Submenu::with_items(
        app,
        "Navegação",
        true,
        &[
            &back,
            &forward,
            &PredefinedMenuItem::separator(app)?,
            &next_tab,
            &prev_tab,
            &PredefinedMenuItem::separator(app)?,
            &reload,
            &home,
        ],
    )?;

    let zoom_in_item = MenuItem::with_id(app, "zoom_in", "Aumentar zoom", true, Some("Ctrl+="))?;
    let zoom_out_item = MenuItem::with_id(app, "zoom_out", "Diminuir zoom", true, Some("Ctrl+-"))?;
    let zoom_reset_item =
        MenuItem::with_id(app, "zoom_reset", "Zoom padrão", true, Some("Ctrl+0"))?;
    let fullscreen = MenuItem::with_id(app, "fullscreen", "Tela cheia", true, Some("F11"))?;

    let view_menu = Submenu::with_items(
        app,
        "Visualizar",
        true,
        &[
            &zoom_in_item,
            &zoom_out_item,
            &zoom_reset_item,
            &PredefinedMenuItem::separator(app)?,
            &fullscreen,
        ],
    )?;

    Menu::with_items(app, &[&file_menu, &nav_menu, &view_menu])
}

fn handle_menu_action(app: &AppHandle, id: &str) {
    match id {
        "toggle_main" => toggle_main_window(app),
        "new_tab" => {
            let _ = create_tab(app, default_url());
        }
        "new_window" => {
            let label = next_window_label("window");
            let _ = spawn_notion_window(app, &label, "Notion Linux", default_url(), 1200.0, 780.0);
        }
        "close_window" => {
            if let Some(sec) = focused_secondary_window(app) {
                let _ = sec.close();
            } else if let Some(active_tab) = app.state::<TabsState>().active_id() {
                close_tab(app, &active_tab);
            } else if let Some(main) = app.get_window("main") {
                if app.state::<PrefsState>().effective_minimize_to_tray() {
                    let _ = main.hide();
                } else {
                    let _ = main.close();
                }
            }
        }
        "preferences" => {
            let _ = open_preferences_window(app);
        }
        "clear_local_data" => clear_local_data_keep_login(app),
        "next_tab" => switch_tab_relative(app, 1),
        "prev_tab" => switch_tab_relative(app, -1),
        "nav_back" => {
            if let Some(wv) = active_webview(app) {
                let _ = wv.eval("window.history.back()");
            }
        }
        "nav_forward" => {
            if let Some(wv) = active_webview(app) {
                let _ = wv.eval("window.history.forward()");
            }
        }
        "nav_reload" => {
            if let Some(wv) = active_webview(app) {
                let _ = wv.reload();
            }
        }
        "nav_home" => {
            if let Some(wv) = active_webview(app) {
                let _ = wv.navigate(default_url());
            }
        }
        "zoom_in" => zoom_in(app),
        "zoom_out" => zoom_out(app),
        "zoom_reset" => zoom_reset(app),
        "fullscreen" => {
            if let Some(sec) = focused_secondary_window(app) {
                let next = !sec.is_fullscreen().unwrap_or(false);
                let _ = sec.set_fullscreen(next);
            } else if let Some(main) = app.get_window("main") {
                let next = !main.is_fullscreen().unwrap_or(false);
                let _ = main.set_fullscreen(next);
            }
        }
        "quit" => quit_app(app),
        _ => {}
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let cli_no_tray_minimize = args.iter().any(|a| a == "--no-tray-minimize");
    let cli_reset_local_storage = args.iter().any(|a| a == "--reset-local-storage");
    let initial_url = extract_deep_link(&args).unwrap_or_else(default_url);

    tauri::Builder::default()
        .manage(ZoomState::default())
        .manage(TabsState::default())
        .manage(ShortcutStatus::default())
        .manage(AppRuntime {
            quitting: AtomicBool::new(false),
        })
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if argv.iter().any(|a| a == "--reset-local-storage") {
                clear_local_data_keep_login(app);
            }
            if let Some(target) = extract_deep_link(&argv) {
                open_url_in_main(app, target);
            } else if app.get_window("main").is_some() {
                show_main_window(app);
            }
        }))
        .invoke_handler(tauri::generate_handler![
            list_tabs_cmd,
            create_tab_cmd,
            switch_tab_cmd,
            close_tab_cmd,
            open_preferences_cmd,
            close_preferences_cmd,
            get_preferences_view,
            save_preferences
        ])
        .setup(move |app| {
            if cli_reset_local_storage {
                if let Ok(data_dir) = app.path().app_data_dir() {
                    match crate::storage::backup_and_clear_local_storage_dir(&data_dir) {
                        Ok(Some(backup)) => {
                            eprintln!(
                                "notion-linux: localstorage movido para {}",
                                backup.display()
                            );
                        }
                        Ok(None) => {}
                        Err(err) => {
                            eprintln!("notion-linux: aviso ao limpar localstorage: {err}");
                        }
                    }
                }
            }

            let prefs_path = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir().join("notion-linux"))
                .join("preferences.json");
            let prefs_state = PrefsState::load(prefs_path, cli_no_tray_minimize);
            let initial_shortcut = prefs_state.get().global_shortcut;
            app.manage(prefs_state);

            app.on_menu_event(|app, event| handle_menu_action(app, event.id().as_ref()));

            let tray_toggle =
                MenuItem::with_id(app, "toggle_main", "Mostrar / Ocultar", true, None::<&str>)?;
            let tray_new_tab = MenuItem::with_id(app, "new_tab", "Nova aba", true, None::<&str>)?;
            let tray_new_win =
                MenuItem::with_id(app, "new_window", "Nova janela", true, None::<&str>)?;
            let tray_reload =
                MenuItem::with_id(app, "nav_reload", "Recarregar", true, None::<&str>)?;
            let tray_prefs =
                MenuItem::with_id(app, "preferences", "Preferências…", true, None::<&str>)?;
            let tray_quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let tray_menu = Menu::with_items(
                app,
                &[
                    &tray_toggle,
                    &tray_new_tab,
                    &tray_new_win,
                    &tray_reload,
                    &tray_prefs,
                    &PredefinedMenuItem::separator(app)?,
                    &tray_quit,
                ],
            )?;

            let mut tray_builder = TrayIconBuilder::with_id("main-tray")
                .tooltip("Notion Linux")
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            let handle_for_dl = app.handle().clone();
            app.deep_link().on_open_url(move |event| {
                for url in event.urls() {
                    if let Some(target) = notion_deep_link_to_https(url.as_str()) {
                        open_url_in_main(&handle_for_dl, target);
                    }
                }
            });

            let _ = apply_global_shortcut(app.handle(), &initial_shortcut);
            let _main_win = spawn_main_window(app.handle(), initial_url.clone())?;

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::Resized(size) if window.label() == "main" => {
                relayout_main_window(window.app_handle(), size.width, size.height);
            }
            WindowEvent::CloseRequested { api, .. } => {
                let runtime = window.app_handle().state::<AppRuntime>();
                let minimize = window
                    .app_handle()
                    .state::<PrefsState>()
                    .effective_minimize_to_tray();
                if window.label() == "main" && minimize && !runtime.quitting.load(Ordering::SeqCst)
                {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    let _ = window.remove_menu();
                }
            }
            WindowEvent::Destroyed => {
                let _ = window.remove_menu();
                window
                    .app_handle()
                    .state::<ZoomState>()
                    .remove(window.label());
                if window.label() == "main" {
                    window.app_handle().state::<TabsState>().clear();
                }
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Notion Linux");
}
