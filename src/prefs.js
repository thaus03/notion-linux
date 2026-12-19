'use strict';

const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const APP_CONFIG_DIR_NAME = 'dev.thaus03.notion-linux';

function resolvePreferencesPath(env = process.env, homeDir = os.homedir()) {
  const xdg = typeof env.XDG_CONFIG_HOME === 'string' ? env.XDG_CONFIG_HOME.trim() : '';
  const baseDir = xdg && path.isAbsolute(xdg) ? xdg : path.join(homeDir, '.config');
  return path.join(baseDir, APP_CONFIG_DIR_NAME, 'preferences.json');
}

const MIN_ZOOM = 0.5;
const MAX_ZOOM = 2.5;
const DEFAULT_ZOOM = 1.0;
const DEFAULT_GLOBAL_SHORTCUT = 'Ctrl+Alt+N';
const DEFAULT_INACTIVE_TAB_UNLOAD_SECS = 30;
const MIN_INACTIVE_TAB_UNLOAD_SECS = 10;
const MAX_INACTIVE_TAB_UNLOAD_SECS = 3600;

function defaultPreferences() {
  return {
    minimize_to_tray: true,
    default_zoom: DEFAULT_ZOOM,
    global_shortcut: DEFAULT_GLOBAL_SHORTCUT,
    inactive_tab_unload_secs: DEFAULT_INACTIVE_TAB_UNLOAD_SECS,
  };
}

function clampZoom(val) {
  const num = Number(val);
  if (!Number.isFinite(num)) return DEFAULT_ZOOM;
  const rounded = Math.round(num * 10) / 10;
  return Math.min(MAX_ZOOM, Math.max(MIN_ZOOM, rounded));
}

function sanitizePreferences(input) {
  const base = defaultPreferences();
  const src = input && typeof input === 'object' ? input : {};
  const minimizeToTray =
    typeof src.minimize_to_tray === 'boolean' ? src.minimize_to_tray : base.minimize_to_tray;
  const defaultZoom = clampZoom(
    src.default_zoom !== undefined ? src.default_zoom : base.default_zoom
  );
  const globalShortcut =
    typeof src.global_shortcut === 'string' ? src.global_shortcut.trim() : base.global_shortcut;

  let unloadSecs = Number.isFinite(Number(src.inactive_tab_unload_secs))
    ? Math.trunc(Number(src.inactive_tab_unload_secs))
    : base.inactive_tab_unload_secs;
  if (unloadSecs < 0) unloadSecs = 0;
  if (unloadSecs > 0) {
    unloadSecs = Math.min(
      MAX_INACTIVE_TAB_UNLOAD_SECS,
      Math.max(MIN_INACTIVE_TAB_UNLOAD_SECS, unloadSecs)
    );
  }

  return {
    minimize_to_tray: minimizeToTray,
    default_zoom: defaultZoom,
    global_shortcut: globalShortcut,
    inactive_tab_unload_secs: unloadSecs,
  };
}

function loadPreferences(filePath) {
  try {
    const raw = fs.readFileSync(filePath, 'utf8');
    return sanitizePreferences(JSON.parse(raw));
  } catch {
    return defaultPreferences();
  }
}

function savePreferences(filePath, nextPrefs) {
  const sanitized = sanitizePreferences(nextPrefs);
  const dir = path.dirname(filePath);
  fs.mkdirSync(dir, { recursive: true });
  const tmpPath = path.join(dir, `.${path.basename(filePath)}.tmp.${process.pid}`);
  try {
    fs.writeFileSync(tmpPath, `${JSON.stringify(sanitized, null, 2)}\n`, 'utf8');
    fs.renameSync(tmpPath, filePath);
  } catch (err) {
    try {
      fs.unlinkSync(tmpPath);
    } catch {
      // ignore cleanup error
    }
    throw err;
  }
  return sanitized;
}

const PRIMARY_MODIFIERS = new Set(['Control', 'Alt', 'Super']);
const ALL_MODIFIERS = new Set(['Control', 'Alt', 'Super', 'Shift']);

function toElectronAccelerator(raw) {
  if (typeof raw !== 'string') return '';
  const trimmed = raw.trim();
  if (!trimmed) return '';
  return trimmed
    .split('+')
    .map((part) => {
      const token = part.trim();
      const lower = token.toLowerCase();
      if (lower === 'ctrl' || lower === 'control') return 'Control';
      if (lower === 'alt') return 'Alt';
      if (lower === 'shift') return 'Shift';
      if (lower === 'super' || lower === 'meta' || lower === 'cmd' || lower === 'command') {
        return 'Super';
      }
      if (lower === 'space') return 'Space';
      return token.length === 1 ? token.toUpperCase() : token;
    })
    .filter(Boolean)
    .join('+');
}

function validateGlobalShortcut(raw) {
  if (typeof raw !== 'string' || !raw.trim()) {
    return { valid: true, accelerator: '', error: null };
  }
  const accelerator = toElectronAccelerator(raw);
  const parts = accelerator.split('+').filter(Boolean);
  const hasPrimaryModifier = parts.some((p) => PRIMARY_MODIFIERS.has(p));
  const nonModifiers = parts.filter((p) => !ALL_MODIFIERS.has(p));

  if (!hasPrimaryModifier || nonModifiers.length !== 1) {
    return {
      valid: false,
      accelerator: '',
      error:
        'O atalho global precisa incluir pelo menos um modificador (Ctrl, Alt ou Super) e uma tecla (ex.: Ctrl+Alt+N).',
    };
  }
  return { valid: true, accelerator, error: null };
}

module.exports = {
  MIN_ZOOM,
  MAX_ZOOM,
  DEFAULT_ZOOM,
  DEFAULT_GLOBAL_SHORTCUT,
  DEFAULT_INACTIVE_TAB_UNLOAD_SECS,
  MIN_INACTIVE_TAB_UNLOAD_SECS,
  MAX_INACTIVE_TAB_UNLOAD_SECS,
  defaultPreferences,
  clampZoom,
  sanitizePreferences,
  loadPreferences,
  savePreferences,
  resolvePreferencesPath,
  toElectronAccelerator,
  validateGlobalShortcut,
};
