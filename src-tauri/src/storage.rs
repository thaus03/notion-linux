use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Injected into Notion webviews before page scripts execute.
///
/// On Linux/WebKitGTK, Notion's experimental OPFS/SQLite PageCache,
/// `SharedWorker` coordinator, and persisted `LRU:KeyValueStore2:lastVisitedRoute*`
/// keys can deadlock boot/routing on reopen or new tabs (#9) and serve stale
/// local page copies after reload or tab restoration (#10).
/// Disabling `OPFS:PageCache:*`, `boot:gate:sqlite_preload*`,
/// `LRU:KeyValueStore2:lastVisitedRoute*`, `navigator.storage.getDirectory`
/// (OPFS), and `SharedWorker` keeps Notion on its standard network-authoritative
/// web path while preserving cookies, theme, preferences, and login.
pub const NOTION_COMPAT_INIT_SCRIPT: &str = r#"
(function () {
  try {
    var host = (window.location && window.location.hostname || '').toLowerCase();
    var isNotion =
      host === 'notion.so' ||
      host === 'notion.com' ||
      host.endsWith('.notion.so') ||
      host.endsWith('.notion.com');
    if (!isNotion) return;

    // 1. Disable OPFS (navigator.storage.getDirectory) so Notion does not
    //    mount its client-side SQLite-WASM page cache on WebKitGTK.
    try {
      if (window.StorageManager && window.StorageManager.prototype && 'getDirectory' in window.StorageManager.prototype) {
        Object.defineProperty(window.StorageManager.prototype, 'getDirectory', {
          configurable: true,
          value: undefined
        });
      }
      if (navigator.storage && 'getDirectory' in navigator.storage) {
        Object.defineProperty(navigator.storage, 'getDirectory', {
          configurable: true,
          value: undefined
        });
      }
    } catch (_) {}

    // 2. Disable SharedWorker so tabs do not share a wedged or stale
    //    WebKitGTK worker across reloads, Ctrl+T, or tab unload/reload.
    try {
      if ('SharedWorker' in window) {
        Object.defineProperty(window, 'SharedWorker', {
          configurable: true,
          value: undefined
        });
      }
    } catch (_) {}

    // 3. Block OPFS:PageCache:*, sqlite preload boot gates, and
    //    LRU:KeyValueStore2:lastVisitedRoute* (causes infinite boot spinner on
    //    WebKitGTK reopen / Ctrl+T / Ctrl+N, #9) in localStorage.
    var OPFS_PREFIX = 'OPFS:PageCache:';
    var SQLITE_PREFIX = 'boot:gate:sqlite_preload';
    var LAST_VISITED_ROUTE_PREFIX = 'LRU:KeyValueStore2:lastVisitedRoute';
    var storage = window.localStorage;
    if (!storage) return;

    var isBlockedKey = function (key) {
      return typeof key === 'string' && (
        key.indexOf(OPFS_PREFIX) === 0 ||
        key.indexOf(SQLITE_PREFIX) === 0 ||
        key.indexOf(LAST_VISITED_ROUTE_PREFIX) === 0
      );
    };

    var toRemove = [];
    for (var i = 0; i < storage.length; i++) {
      var k = storage.key(i);
      if (isBlockedKey(k)) {
        toRemove.push(k);
      }
    }
    for (var j = 0; j < toRemove.length; j++) {
      storage.removeItem(toRemove[j]);
    }

    var origGet = Storage.prototype.getItem;
    var origSet = Storage.prototype.setItem;
    Storage.prototype.getItem = function (key) {
      if (this === storage && isBlockedKey(key)) {
        return null;
      }
      return origGet.apply(this, arguments);
    };
    Storage.prototype.setItem = function (key, value) {
      if (this === storage && isBlockedKey(key)) {
        return;
      }
      return origSet.apply(this, arguments);
    };
  } catch (_) {}
})();
"#;

pub const NOTION_SW_DISABLE_INIT_SCRIPT: &str = r#"
(function () {
  try {
    var host = (window.location && window.location.hostname || '').toLowerCase();
    var isNotion =
      host === 'notion.so' ||
      host === 'notion.com' ||
      host.endsWith('.notion.so') ||
      host.endsWith('.notion.com');
    if (!isNotion) return;

    try {
      if (navigator.serviceWorker) {
        var sw = navigator.serviceWorker;
        if (typeof sw.getRegistrations === 'function') {
          sw.getRegistrations().then(function (regs) {
            for (var i = 0; i < regs.length; i++) {
              try { regs[i].unregister(); } catch (_) {}
            }
          }).catch(function () {});
        }
        Object.defineProperty(navigator, 'serviceWorker', {
          configurable: true,
          value: undefined
        });
      }
    } catch (_) {}

    try {
      if (window.caches && typeof window.caches.keys === 'function') {
        window.caches.keys().then(function (keys) {
          for (var i = 0; i < keys.length; i++) {
            try { window.caches.delete(keys[i]); } catch (_) {}
          }
        }).catch(function () {});
      }
    } catch (_) {}
  } catch (_) {}
})();
"#;

pub const NOTION_DISABLE_IDB_INIT_SCRIPT: &str = r#"
(function () {
  try {
    var host = (window.location && window.location.hostname || '').toLowerCase();
    var isNotion =
      host === 'notion.so' ||
      host === 'notion.com' ||
      host.endsWith('.notion.so') ||
      host.endsWith('.notion.com');
    if (!isNotion) return;

    if ('indexedDB' in window) {
      Object.defineProperty(window, 'indexedDB', {
        configurable: true,
        value: undefined
      });
    }
  } catch (_) {}
})();
"#;

pub const NOTION_DEBUG_CONSOLE_INIT_SCRIPT: &str = r#"
(function () {
  try {
    var host = (window.location && window.location.hostname) || '';
    var hasGetDir = !!(navigator.storage && typeof navigator.storage.getDirectory === 'function');
    var hasSharedWorker = typeof window.SharedWorker !== 'undefined';
    var hasServiceWorker = !!navigator.serviceWorker;
    var hasIDB = typeof window.indexedDB !== 'undefined';
    var lsCount = 0;
    try { lsCount = window.localStorage ? window.localStorage.length : -1; } catch (_) { lsCount = -2; }
    var stripInfo = window.__notionLinuxStripped
      ? (' stripped=' + window.__notionLinuxStripped.count + ' stripPrefixes=' + JSON.stringify(window.__notionLinuxStripped.prefixes))
      : '';
    console.log('[notion-debug] init host=' + host + ' href=' + (window.location && window.location.href || '') + ' getDirectory=' + hasGetDir + ' SharedWorker=' + hasSharedWorker + ' serviceWorker=' + hasServiceWorker + ' indexedDB=' + hasIDB + ' lsKeys=' + lsCount + stripInfo);

    var navLogs = 0;
    ['pushState', 'replaceState'].forEach(function (fn) {
      try {
        var orig = history[fn];
        if (typeof orig === 'function') {
          history[fn] = function () {
            if (navLogs < 20) {
              navLogs++;
              console.log('[notion-debug] history.' + fn + ' #' + navLogs + ' -> ' + String(arguments[2] || ''));
            }
            return orig.apply(this, arguments);
          };
        }
      } catch (_) {}
    });

    // Trace Notion sync/page fetch endpoints (pathname + status + ms only).
    try {
      var origFetch = window.fetch;
      if (typeof origFetch === 'function') {
        var tracked = [
          '/api/v3/saveTransactions',
          '/api/v3/submitTransaction',
          '/api/v3/loadCachedPageChunk',
          '/api/v3/loadPageChunk',
          '/api/v3/syncRecordValues',
          '/api/v3/getRecordValues'
        ];
        window.fetch = function (input) {
          var urlStr = typeof input === 'string' ? input : (input && input.url ? String(input.url) : '');
          var matchedPath = null;
          for (var i = 0; i < tracked.length; i++) {
            if (urlStr.indexOf(tracked[i]) !== -1) {
              matchedPath = tracked[i];
              break;
            }
          }
          if (!matchedPath) {
            return origFetch.apply(this, arguments);
          }
          var t0 = performance.now();
          return origFetch.apply(this, arguments).then(function (resp) {
            console.log('[notion-debug] fetch ' + matchedPath + ' status=' + resp.status + ' dt=' + Math.round(performance.now() - t0) + 'ms');
            return resp;
          }, function (err) {
            console.log('[notion-debug] fetch ' + matchedPath + ' err=' + String(err) + ' dt=' + Math.round(performance.now() - t0) + 'ms');
            throw err;
          });
        };
      }
    } catch (_) {}

    // Track Worker creations and rAF rate to diagnose idle CPU (#5).
    var workerCount = 0;
    try {
      var OrigWorker = window.Worker;
      if (typeof OrigWorker === 'function') {
        window.Worker = function (scriptUrl, opts) {
          workerCount++;
          var label = String(scriptUrl || '').slice(0, 120);
          console.log('[notion-debug] new Worker #' + workerCount + ' url=' + label);
          return new OrigWorker(scriptUrl, opts);
        };
        window.Worker.prototype = OrigWorker.prototype;
      }
    } catch (_) {}

    var rafCount = 0;
    try {
      var origRaf = window.requestAnimationFrame;
      if (typeof origRaf === 'function') {
        window.requestAnimationFrame = function (cb) {
          rafCount++;
          return origRaf.call(window, cb);
        };
        window.setInterval(function () {
          console.log('[notion-debug] activity 10s raf=' + rafCount + ' workers=' + workerCount);
          rafCount = 0;
        }, 10000);
      }
    } catch (_) {}

    window.addEventListener('error', function (e) {
      console.error('[notion-debug] error:', e.message, e.filename, e.lineno);
    });
    window.addEventListener('unhandledrejection', function (e) {
      console.error('[notion-debug] unhandledrejection:', e.reason && (e.reason.stack || e.reason.message || String(e.reason)));
    });
    document.addEventListener('DOMContentLoaded', function () {
      console.log('[notion-debug] DOMContentLoaded t=' + Math.round(performance.now()) + 'ms');
    });
    window.addEventListener('load', function () {
      console.log('[notion-debug] load t=' + Math.round(performance.now()) + 'ms');
    });
  } catch (_) {}
})();
"#;

fn is_opt_in_env(val: Option<&str>) -> bool {
    val.map(str::trim)
        .is_some_and(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

pub fn should_disable_opfs_page_cache(allow_env: Option<&str>) -> bool {
    !is_opt_in_env(allow_env)
}

pub fn should_disable_service_worker(allow_env: Option<&str>) -> bool {
    !is_opt_in_env(allow_env)
}

pub fn notion_init_script() -> Option<&'static str> {
    let allow_env = std::env::var("NOTION_LINUX_ALLOW_OPFS_CACHE").ok();
    if should_disable_opfs_page_cache(allow_env.as_deref()) {
        Some(NOTION_COMPAT_INIT_SCRIPT)
    } else {
        None
    }
}

pub fn notion_sw_disable_script() -> Option<&'static str> {
    let allow_env = std::env::var("NOTION_LINUX_ALLOW_SERVICE_WORKER").ok();
    if should_disable_service_worker(allow_env.as_deref()) {
        Some(NOTION_SW_DISABLE_INIT_SCRIPT)
    } else {
        None
    }
}

pub fn notion_disable_idb_script() -> Option<&'static str> {
    let env_val = std::env::var("NOTION_LINUX_DISABLE_IDB").ok();
    if is_opt_in_env(env_val.as_deref()) {
        Some(NOTION_DISABLE_IDB_INIT_SCRIPT)
    } else {
        None
    }
}

/// Parses `NOTION_LINUX_STRIP_LS_PREFIXES` (comma-separated prefixes, or `*`
/// for all keys) for bisecting `localStorage` boot issues (#9).
pub fn parse_strip_ls_prefixes(raw: Option<&str>) -> Vec<String> {
    let Some(raw) = raw else {
        return Vec::new();
    };
    raw.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

pub fn build_strip_ls_script(prefixes: &[String]) -> Option<String> {
    if prefixes.is_empty() {
        return None;
    }
    let prefixes_json = serde_json::to_string(prefixes).ok()?;
    Some(format!(
        r#"(function () {{
  try {{
    var host = (window.location && window.location.hostname || '').toLowerCase();
    var isNotion =
      host === 'notion.so' ||
      host === 'notion.com' ||
      host.endsWith('.notion.so') ||
      host.endsWith('.notion.com');
    if (!isNotion) return;

    var prefixes = {prefixes_json};
    var stripAll = prefixes.indexOf('*') !== -1;
    var matches = function (key) {{
      if (typeof key !== 'string') return false;
      if (stripAll) return true;
      for (var i = 0; i < prefixes.length; i++) {{
        if (key.indexOf(prefixes[i]) === 0) return true;
      }}
      return false;
    }};

    var storage = window.localStorage;
    if (!storage) return;
    var matchedCount = 0;
    for (var i = 0; i < storage.length; i++) {{
      if (matches(storage.key(i))) matchedCount++;
    }}
    window.__notionLinuxStripped = {{ count: matchedCount, prefixes: prefixes }};

    var visibleKeys = function () {{
      var keys = [];
      for (var i = 0; i < storage.length; i++) {{
        var k = storage.key(i);
        if (!matches(k)) keys.push(k);
      }}
      return keys;
    }};

    var proxy = new Proxy(storage, {{
      get: function (target, prop) {{
        if (prop === 'length') return visibleKeys().length;
        if (prop === 'getItem') {{
          return function (key) {{
            return matches(String(key)) ? null : target.getItem(key);
          }};
        }}
        if (prop === 'setItem') {{
          return function (key, value) {{
            if (matches(String(key))) return;
            return target.setItem(key, value);
          }};
        }}
        if (prop === 'removeItem') {{
          return function (key) {{
            if (matches(String(key))) return;
            return target.removeItem(key);
          }};
        }}
        if (prop === 'clear') {{
          return function () {{
            var keys = visibleKeys();
            for (var i = 0; i < keys.length; i++) target.removeItem(keys[i]);
          }};
        }}
        if (prop === 'key') {{
          return function (index) {{
            var keys = visibleKeys();
            return (index >= 0 && index < keys.length) ? keys[index] : null;
          }};
        }}
        if (typeof prop === 'string' && matches(prop)) return undefined;
        var val = target[prop];
        return typeof val === 'function' ? val.bind(target) : val;
      }},
      set: function (target, prop, value) {{
        if (typeof prop === 'string' && matches(prop)) return true;
        target[prop] = value;
        return true;
      }},
      deleteProperty: function (target, prop) {{
        if (typeof prop === 'string' && matches(prop)) return true;
        delete target[prop];
        return true;
      }},
      has: function (target, prop) {{
        if (typeof prop === 'string' && matches(prop)) return false;
        return prop in target;
      }},
      ownKeys: function (target) {{
        return Reflect.ownKeys(target).filter(function (k) {{
          return typeof k !== 'string' || !matches(k);
        }});
      }},
      getOwnPropertyDescriptor: function (target, prop) {{
        if (typeof prop === 'string' && matches(prop)) return undefined;
        return Reflect.getOwnPropertyDescriptor(target, prop);
      }}
    }});

    Object.defineProperty(window, 'localStorage', {{
      configurable: true,
      get: function () {{ return proxy; }}
    }});
  }} catch (_) {{}}
}})();"#
    ))
}

pub fn notion_strip_ls_script() -> Option<String> {
    let raw = std::env::var("NOTION_LINUX_STRIP_LS_PREFIXES").ok();
    let prefixes = parse_strip_ls_prefixes(raw.as_deref());
    build_strip_ls_script(&prefixes)
}

pub fn notion_debug_init_script() -> Option<&'static str> {
    if crate::webkit_opt::debug_console_enabled() {
        Some(NOTION_DEBUG_CONSOLE_INIT_SCRIPT)
    } else {
        None
    }
}

fn unix_timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn unique_backup_path(data_dir: &Path) -> PathBuf {
    let ts = unix_timestamp();
    let base = data_dir.join(format!("localstorage.backup-{ts}"));
    if !base.exists() {
        return base;
    }
    for i in 1..1000u32 {
        let candidate = data_dir.join(format!("localstorage.backup-{ts}-{i}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    data_dir.join(format!("localstorage.backup-{ts}-{}", std::process::id()))
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("falha ao criar backup: {e}"))?;
    for entry in fs::read_dir(src).map_err(|e| format!("falha ao ler diretório: {e}"))? {
        let entry = entry.map_err(|e| format!("falha ao listar entrada: {e}"))?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path).map_err(|e| format!("falha ao copiar arquivo: {e}"))?;
        }
    }
    Ok(())
}

/// Copies `data_dir/localstorage` into a timestamped backup folder while leaving
/// the live directory intact for an active WebKitNetworkProcess.
pub fn backup_local_storage_dir(data_dir: &Path) -> Result<Option<PathBuf>, String> {
    let src = data_dir.join("localstorage");
    if !src.exists() {
        return Ok(None);
    }
    let dst = unique_backup_path(data_dir);
    copy_dir_recursive(&src, &dst)?;
    Ok(Some(dst))
}

/// Moves `data_dir/localstorage` into a timestamped backup folder before WebKitGTK
/// starts, preserving `cookies`, `databases`, and `storage`.
pub fn backup_and_clear_local_storage_dir(data_dir: &Path) -> Result<Option<PathBuf>, String> {
    let src = data_dir.join("localstorage");
    if !src.exists() {
        return Ok(None);
    }
    let dst = unique_backup_path(data_dir);
    fs::rename(&src, &dst).map_err(|e| format!("falha ao mover localstorage para backup: {e}"))?;
    Ok(Some(dst))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "notion-linux-storage-test-{name}-{}-{}",
            std::process::id(),
            unix_timestamp()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn opfs_page_cache_disabled_by_default_and_overridable() {
        assert!(should_disable_opfs_page_cache(None));
        assert!(should_disable_opfs_page_cache(Some("0")));
        assert!(should_disable_opfs_page_cache(Some("off")));
        assert!(!should_disable_opfs_page_cache(Some("1")));
        assert!(!should_disable_opfs_page_cache(Some("true")));
        assert!(should_disable_service_worker(None));
        assert!(should_disable_service_worker(Some("false")));
        assert!(should_disable_service_worker(Some("off")));
        assert!(!should_disable_service_worker(Some("1")));
        assert!(NOTION_COMPAT_INIT_SCRIPT.contains("OPFS:PageCache:"));
        assert!(NOTION_COMPAT_INIT_SCRIPT.contains("boot:gate:sqlite_preload"));
        assert!(NOTION_COMPAT_INIT_SCRIPT.contains("LRU:KeyValueStore2:lastVisitedRoute"));
        assert!(NOTION_SW_DISABLE_INIT_SCRIPT.contains("serviceWorker"));
    }

    #[test]
    fn backup_and_clear_moves_only_localstorage_preserving_cookies() {
        let dir = temp_dir("clear");
        fs::write(dir.join("cookies"), "session=ok").unwrap();
        fs::create_dir_all(dir.join("databases")).unwrap();
        fs::create_dir_all(dir.join("localstorage")).unwrap();
        fs::write(dir.join("localstorage/test.sqlite"), "data").unwrap();

        let backup = backup_and_clear_local_storage_dir(&dir).unwrap().unwrap();
        assert!(!dir.join("localstorage").exists());
        assert!(backup.join("test.sqlite").exists());
        assert_eq!(
            fs::read_to_string(dir.join("cookies")).unwrap(),
            "session=ok"
        );
        assert!(dir.join("databases").exists());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn backup_only_copies_localstorage_without_removing_live_dir() {
        let dir = temp_dir("copy");
        fs::write(dir.join("cookies"), "session=ok").unwrap();
        fs::create_dir_all(dir.join("localstorage")).unwrap();
        fs::write(dir.join("localstorage/test.sqlite"), "data").unwrap();

        let backup = backup_local_storage_dir(&dir).unwrap().unwrap();
        assert!(dir.join("localstorage/test.sqlite").exists());
        assert!(backup.join("test.sqlite").exists());
        assert_eq!(
            fs::read_to_string(dir.join("cookies")).unwrap(),
            "session=ok"
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_strip_ls_prefixes_and_builds_script() {
        assert!(parse_strip_ls_prefixes(None).is_empty());
        assert!(parse_strip_ls_prefixes(Some(" ,  , ")).is_empty());
        let prefixes = parse_strip_ls_prefixes(Some(" LRU:KeyValueStore2:lastVisited , statsig. "));
        assert_eq!(prefixes, vec!["LRU:KeyValueStore2:lastVisited", "statsig."]);
        assert!(build_strip_ls_script(&[]).is_none());
        let script = build_strip_ls_script(&prefixes).unwrap();
        assert!(script.contains("LRU:KeyValueStore2:lastVisited"));
        assert!(script.contains("statsig."));
    }
}
