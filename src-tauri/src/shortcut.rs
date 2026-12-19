use std::str::FromStr;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{
    GlobalShortcutExt, Shortcut, ShortcutState as PluginShortcutState,
};

#[derive(Default)]
pub struct ShortcutStatus {
    warning: Mutex<Option<String>>,
}

impl ShortcutStatus {
    pub fn get_warning(&self) -> Option<String> {
        self.warning
            .lock()
            .expect("shortcut mutex poisoned")
            .clone()
    }

    pub fn set_warning(&self, warning: Option<String>) {
        *self.warning.lock().expect("shortcut mutex poisoned") = warning;
    }
}

pub fn parse_shortcut(raw: &str) -> Result<Option<Shortcut>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    Shortcut::from_str(trimmed)
        .map(Some)
        .map_err(|e| format!("atalho inválido '{trimmed}': {e}"))
}

pub fn apply_global_shortcut(app: &AppHandle, raw: &str) -> Result<Option<String>, String> {
    let parsed = parse_shortcut(raw)?;
    let gs = app.global_shortcut();
    let _ = gs.unregister_all();

    let warning = if let Some(shortcut) = parsed {
        match gs.on_shortcut(shortcut, |app, _shortcut, event| {
            if event.state == PluginShortcutState::Pressed {
                crate::toggle_or_focus_main_window(app);
            }
        }) {
            Ok(()) => None,
            Err(err) => {
                let msg = format!("não foi possível registrar '{raw}': {err}");
                eprintln!("[notion-linux] {msg}");
                Some(msg)
            }
        }
    } else {
        None
    };

    if let Some(status) = app.try_state::<ShortcutStatus>() {
        status.set_warning(warning.clone());
    }
    Ok(warning)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_shortcut_disables_registration() {
        assert_eq!(parse_shortcut("").unwrap(), None);
        assert_eq!(parse_shortcut("   ").unwrap(), None);
    }

    #[test]
    fn parses_standard_shortcuts() {
        assert!(parse_shortcut("Ctrl+Alt+N").unwrap().is_some());
        assert!(parse_shortcut("Super+Shift+N").unwrap().is_some());
    }

    #[test]
    fn rejects_invalid_shortcut_syntax() {
        assert!(parse_shortcut("NotAModifier+InvalidKeyName").is_err());
    }
}
