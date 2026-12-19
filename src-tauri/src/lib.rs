pub mod gpu;
pub mod routing;
pub mod window;

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager, WindowEvent,
};
use tauri_plugin_deep_link::DeepLinkExt;
use url::Url;

use crate::routing::{notion_deep_link_to_https, DEFAULT_NOTION_URL};
use crate::window::{
    focused_window, navigate_to, next_window_label, spawn_notion_window, zoom_in, zoom_out,
    zoom_reset, ZoomState,
};

struct AppConfig {
    minimize_to_tray: bool,
    quitting: AtomicBool,
}

fn default_url() -> Url {
    Url::parse(DEFAULT_NOTION_URL).expect("valid default Notion URL")
}

fn extract_deep_link(args: &[String]) -> Option<Url> {
    args.iter()
        .skip(1)
        .find_map(|arg| notion_deep_link_to_https(arg))
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.unminimize();
            let _ = win.set_focus();
        }
    } else {
        let _ = spawn_notion_window(app, "main", "Notion Linux", default_url(), 1280.0, 800.0);
    }
}

fn open_url_in_main(app: &AppHandle, target: Url) {
    if let Some(win) = app.get_webview_window("main") {
        navigate_to(&win, target);
    } else {
        let _ = spawn_notion_window(app, "main", "Notion Linux", target, 1280.0, 800.0);
    }
}

fn quit_app(app: &AppHandle) {
    app.state::<AppConfig>()
        .quitting
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

pub(crate) fn build_app_menu(app: &AppHandle) -> tauri::Result<Menu<tauri::Wry>> {
    let new_window = MenuItem::with_id(app, "new_window", "Nova janela", true, Some("Ctrl+N"))?;
    let close_window =
        MenuItem::with_id(app, "close_window", "Fechar janela", true, Some("Ctrl+W"))?;
    let quit = MenuItem::with_id(app, "quit", "Sair", true, Some("Ctrl+Q"))?;

    let file_menu = Submenu::with_items(
        app,
        "Arquivo",
        true,
        &[
            &new_window,
            &close_window,
            &PredefinedMenuItem::separator(app)?,
            &quit,
        ],
    )?;

    let back = MenuItem::with_id(app, "nav_back", "Voltar", true, Some("Alt+Left"))?;
    let forward = MenuItem::with_id(app, "nav_forward", "Avançar", true, Some("Alt+Right"))?;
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
        "new_window" => {
            let label = next_window_label("window");
            let _ = spawn_notion_window(app, &label, "Notion Linux", default_url(), 1200.0, 780.0);
        }
        "close_window" => {
            if let Some(win) = focused_window(app) {
                if win.label() == "main" && app.state::<AppConfig>().minimize_to_tray {
                    let _ = win.hide();
                } else {
                    let _ = win.close();
                }
            }
        }
        "nav_back" => {
            if let Some(win) = focused_window(app) {
                let _ = win.eval("window.history.back()");
            }
        }
        "nav_forward" => {
            if let Some(win) = focused_window(app) {
                let _ = win.eval("window.history.forward()");
            }
        }
        "nav_reload" => {
            if let Some(win) = focused_window(app) {
                let _ = win.reload();
            }
        }
        "nav_home" => {
            if let Some(win) = focused_window(app) {
                let _ = win.navigate(default_url());
            }
        }
        "zoom_in" => zoom_in(app),
        "zoom_out" => zoom_out(app),
        "zoom_reset" => zoom_reset(app),
        "fullscreen" => {
            if let Some(win) = focused_window(app) {
                let next = !win.is_fullscreen().unwrap_or(false);
                let _ = win.set_fullscreen(next);
            }
        }
        "quit" => quit_app(app),
        _ => {}
    }
}

pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let minimize_to_tray = !args.iter().any(|a| a == "--no-tray-minimize");
    let initial_url = extract_deep_link(&args).unwrap_or_else(default_url);

    tauri::Builder::default()
        .manage(ZoomState::default())
        .manage(AppConfig {
            minimize_to_tray,
            quitting: AtomicBool::new(false),
        })
        .plugin(
            tauri_plugin_opener::Builder::new()
                .open_js_links_on_click(false)
                .build(),
        )
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            if let Some(target) = extract_deep_link(&argv) {
                open_url_in_main(app, target);
            } else if let Some(win) = app.get_webview_window("main") {
                let _ = win.show();
                let _ = win.unminimize();
                let _ = win.set_focus();
            }
        }))
        .setup(move |app| {
            app.on_menu_event(|app, event| handle_menu_action(app, event.id().as_ref()));

            let tray_toggle =
                MenuItem::with_id(app, "toggle_main", "Mostrar / Ocultar", true, None::<&str>)?;
            let tray_new = MenuItem::with_id(app, "new_window", "Nova janela", true, None::<&str>)?;
            let tray_reload =
                MenuItem::with_id(app, "nav_reload", "Recarregar", true, None::<&str>)?;
            let tray_quit = MenuItem::with_id(app, "quit", "Sair", true, None::<&str>)?;
            let tray_menu = Menu::with_items(
                app,
                &[
                    &tray_toggle,
                    &tray_new,
                    &tray_reload,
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

            let _main_win = spawn_notion_window(
                app.handle(),
                "main",
                "Notion Linux",
                initial_url.clone(),
                1280.0,
                800.0,
            )?;

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let config = window.app_handle().state::<AppConfig>();
                if window.label() == "main"
                    && config.minimize_to_tray
                    && !config.quitting.load(Ordering::SeqCst)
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
            }
            _ => {}
        })
        .run(tauri::generate_context!())
        .expect("error while running Notion Linux");
}
