use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const MIN_ZOOM: f64 = 0.5;
pub const MAX_ZOOM: f64 = 2.5;
pub const DEFAULT_ZOOM: f64 = 1.0;
pub const DEFAULT_GLOBAL_SHORTCUT: &str = "Ctrl+Alt+N";
pub const DEFAULT_INACTIVE_TAB_UNLOAD_SECS: u64 = 30;
pub const MIN_INACTIVE_TAB_UNLOAD_SECS: u64 = 10;
pub const MAX_INACTIVE_TAB_UNLOAD_SECS: u64 = 3600;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Preferences {
    pub minimize_to_tray: bool,
    pub default_zoom: f64,
    pub global_shortcut: String,
    pub inactive_tab_unload_secs: u64,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            minimize_to_tray: true,
            default_zoom: DEFAULT_ZOOM,
            global_shortcut: DEFAULT_GLOBAL_SHORTCUT.to_string(),
            inactive_tab_unload_secs: DEFAULT_INACTIVE_TAB_UNLOAD_SECS,
        }
    }
}

impl Preferences {
    pub fn sanitized(mut self) -> Self {
        if !self.default_zoom.is_finite() {
            self.default_zoom = DEFAULT_ZOOM;
        }
        self.default_zoom = ((self.default_zoom * 10.0).round() / 10.0).clamp(MIN_ZOOM, MAX_ZOOM);
        self.global_shortcut = self.global_shortcut.trim().to_string();
        if self.inactive_tab_unload_secs > 0 {
            self.inactive_tab_unload_secs = self
                .inactive_tab_unload_secs
                .clamp(MIN_INACTIVE_TAB_UNLOAD_SECS, MAX_INACTIVE_TAB_UNLOAD_SECS);
        }
        self
    }
}

pub fn load_from_path(path: &Path) -> Preferences {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Preferences>(&raw).ok())
        .map(Preferences::sanitized)
        .unwrap_or_default()
}

pub fn save_to_path(path: &Path, prefs: &Preferences) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("falha ao criar diretório de config: {e}"))?;
    }
    let json = serde_json::to_string_pretty(prefs)
        .map_err(|e| format!("falha ao serializar preferências: {e}"))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("preferences.json");
    let tmp_path = path.with_file_name(format!(".{file_name}.tmp.{}", std::process::id()));
    if let Err(e) = fs::write(&tmp_path, json) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("falha ao gravar arquivo temporário: {e}"));
    }
    fs::rename(&tmp_path, path).map_err(|e| {
        let _ = fs::remove_file(&tmp_path);
        format!("falha ao substituir preferências: {e}")
    })
}

pub struct PrefsState {
    path: PathBuf,
    prefs: Mutex<Preferences>,
    cli_no_tray_minimize: bool,
}

impl PrefsState {
    pub fn load(path: PathBuf, cli_no_tray_minimize: bool) -> Self {
        let prefs = load_from_path(&path);
        Self {
            path,
            prefs: Mutex::new(prefs),
            cli_no_tray_minimize,
        }
    }

    pub fn get(&self) -> Preferences {
        self.prefs.lock().expect("prefs mutex poisoned").clone()
    }

    pub fn effective_minimize_to_tray(&self) -> bool {
        !self.cli_no_tray_minimize && self.get().minimize_to_tray
    }

    pub fn default_zoom(&self) -> f64 {
        self.get().default_zoom
    }

    pub fn inactive_tab_unload_secs(&self) -> u64 {
        self.get().inactive_tab_unload_secs
    }

    pub fn update(&self, next: Preferences) -> Result<Preferences, String> {
        let sanitized = next.sanitized();
        save_to_path(&self.path, &sanitized)?;
        *self.prefs.lock().expect("prefs mutex poisoned") = sanitized.clone();
        Ok(sanitized)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_prefs_path(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("notion-linux-{name}-{nanos}/preferences.json"))
    }

    #[test]
    fn sanitize_clamps_zoom_and_trims_shortcut() {
        let p = Preferences {
            minimize_to_tray: false,
            default_zoom: 9.9,
            global_shortcut: "  Ctrl+Alt+Space  ".into(),
            inactive_tab_unload_secs: 3,
        }
        .sanitized();
        assert_eq!(p.default_zoom, MAX_ZOOM);
        assert_eq!(p.global_shortcut, "Ctrl+Alt+Space");
        assert_eq!(p.inactive_tab_unload_secs, MIN_INACTIVE_TAB_UNLOAD_SECS);

        let disabled = Preferences {
            inactive_tab_unload_secs: 0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(disabled.inactive_tab_unload_secs, 0);

        let nan = Preferences {
            default_zoom: f64::NAN,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(nan.default_zoom, DEFAULT_ZOOM);
    }

    #[test]
    fn persists_and_reloads_preferences() {
        let path = temp_prefs_path("roundtrip");
        let state = PrefsState::load(path.clone(), false);
        assert_eq!(state.get(), Preferences::default());

        let updated = state
            .update(Preferences {
                minimize_to_tray: false,
                default_zoom: 1.2,
                global_shortcut: "Super+Shift+N".into(),
                inactive_tab_unload_secs: 60,
            })
            .expect("save preferences");
        assert_eq!(updated.default_zoom, 1.2);
        assert_eq!(updated.inactive_tab_unload_secs, 60);
        assert!(!state.effective_minimize_to_tray());

        let reloaded = PrefsState::load(path.clone(), false);
        assert_eq!(reloaded.get(), updated);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn cli_flag_overrides_effective_minimize_to_tray() {
        let path = temp_prefs_path("cli-override");
        let state = PrefsState::load(path, true);
        assert!(state.get().minimize_to_tray);
        assert!(!state.effective_minimize_to_tray());
    }

    #[test]
    fn invalid_json_falls_back_to_defaults() {
        let path = temp_prefs_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{not valid json").unwrap();
        assert_eq!(load_from_path(&path), Preferences::default());
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }
}
