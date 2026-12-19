'use strict';

const path = require('node:path');
const {
  app,
  BrowserWindow,
  Menu,
  Tray,
  dialog,
  globalShortcut,
  ipcMain,
  nativeImage,
  session,
  shell,
} = require('electron');

const { applyLinuxGpuCompat } = require('./gpu');
const {
  DEFAULT_NOTION_URL,
  isNotionUrl,
  isAuthPopupUrl,
  isInAppUrl,
  isAllowedExternalUrl,
  isPermissionAutoAllowed,
  isPermissionPromptable,
  notionDeepLinkToHttps,
  extractDeepLinkFromArgv,
} = require('./routing');
const {
  loadPreferences,
  savePreferences,
  resolvePreferencesPath,
  clampZoom,
  validateGlobalShortcut,
} = require('./prefs');
const { TabManager, loadErrorPage, extractErrorRetryUrl } = require('./tabs');

const PREFS_FILE = resolvePreferencesPath();
const ICON_PATH = path.join(__dirname, '..', 'assets', 'icons', 'icon.png');
const TRAY_ICON_PATH = path.join(__dirname, '..', 'assets', 'icons', '32x32.png');

app.setName('Notion Linux');
applyLinuxGpuCompat(app);

const gotLock = app.requestSingleInstanceLock();
if (!gotLock) {
  app.quit();
  process.exit(0);
}

let currentPrefs = loadPreferences(PREFS_FILE);
let shortcutWarning = null;
let mainWindow = null;
let tabManager = null;
let prefsWindow = null;
let tray = null;
let isQuitting = false;
let pendingDeepLink = extractDeepLinkFromArgv(process.argv);
const secondaryWindows = new Set();
const activeDownloadsByWc = new Map();
const activeMediaWcIds = new Set();
const permissionDecisions = new Map();

function cleanUserAgent(rawUa) {
  return rawUa
    .replace(/\s+Electron\/[\d.]+/g, '')
    .replace(/\s+notion-linux\/[\d.]+/gi, '')
    .replace(/\s+Notion Linux\/[\d.]+/gi, '');
}

function isWebContentsBusy(wc) {
  if (!wc || wc.isDestroyed()) return false;
  if ((activeDownloadsByWc.get(wc.id) || 0) > 0) return true;
  if (activeMediaWcIds.has(wc.id)) return true;
  return false;
}

function showAndFocusMain() {
  if (!mainWindow || mainWindow.isDestroyed()) {
    createMainWindow(DEFAULT_NOTION_URL);
    return;
  }
  if (mainWindow.isMinimized()) mainWindow.restore();
  mainWindow.show();
  mainWindow.focus();
}

function toggleMainWindow() {
  if (!mainWindow || mainWindow.isDestroyed()) {
    createMainWindow(DEFAULT_NOTION_URL);
    return;
  }
  if (mainWindow.isVisible() && mainWindow.isFocused()) {
    mainWindow.hide();
    if (tabManager && currentPrefs.inactive_tab_unload_secs > 0) {
      tabManager.unloadAllInactiveTabs();
    }
  } else {
    showAndFocusMain();
  }
}

function handleDeepLink(url) {
  if (!url) return;
  showAndFocusMain();
  if (tabManager) {
    tabManager.newTab(url);
  }
}

function registerConfiguredGlobalShortcut() {
  globalShortcut.unregisterAll();
  shortcutWarning = null;
  const raw = currentPrefs.global_shortcut;
  if (!raw) return;

  const validation = validateGlobalShortcut(raw);
  if (!validation.valid) {
    shortcutWarning = validation.error;
    return;
  }
  if (!validation.accelerator) return;

  try {
    const ok = globalShortcut.register(validation.accelerator, () => toggleMainWindow());
    if (!ok) {
      shortcutWarning = `Não foi possível registrar o atalho global "${raw}" (pode já estar em uso ou bloqueado pelo Wayland).`;
    }
  } catch (err) {
    shortcutWarning = `Atalho inválido "${raw}": ${err.message || err}`;
  }
}

function attachInputShortcuts(wc, { isTab = false, win = null } = {}) {
  wc.on('before-input-event', (event, input) => {
    if (input.type !== 'keyDown') return;
    const ctrl = input.control && !input.alt && !input.meta;
    const key = (input.key || '').toLowerCase();

    if (input.key === 'F11') {
      const targetWin = win || mainWindow;
      if (targetWin && !targetWin.isDestroyed()) {
        event.preventDefault();
        targetWin.setFullScreen(!targetWin.isFullScreen());
      }
      return;
    }

    if (input.key === 'F5' || (ctrl && key === 'r')) {
      event.preventDefault();
      if (isTab && tabManager) {
        tabManager.reloadActive(Boolean(input.shift));
      } else if (wc.getURL().startsWith('file:')) {
        wc.loadURL(extractErrorRetryUrl(wc.getURL(), DEFAULT_NOTION_URL));
      } else if (input.shift) {
        wc.reloadIgnoringCache();
      } else {
        wc.reload();
      }
      return;
    }

    if (input.alt && !input.control && !input.meta && input.key === 'ArrowLeft') {
      event.preventDefault();
      if (isTab && tabManager) tabManager.goBack();
      else if (wc.navigationHistory.canGoBack()) wc.navigationHistory.goBack();
      return;
    }

    if (input.alt && !input.control && !input.meta && input.key === 'ArrowRight') {
      event.preventDefault();
      if (isTab && tabManager) tabManager.goForward();
      else if (wc.navigationHistory.canGoForward()) wc.navigationHistory.goForward();
      return;
    }

    if (input.alt && !input.control && !input.meta && input.key === 'Home') {
      event.preventDefault();
      if (isTab && tabManager) tabManager.goHome();
      else wc.loadURL(DEFAULT_NOTION_URL);
      return;
    }

    if (!ctrl) return;

    if (input.key === 'PageUp' && !input.shift && isTab && tabManager) {
      event.preventDefault();
      tabManager.switchRelative(-1);
      return;
    }

    if (input.key === 'PageDown' && !input.shift && isTab && tabManager) {
      event.preventDefault();
      tabManager.switchRelative(1);
      return;
    }

    if (key === 't' && !input.shift) {
      event.preventDefault();
      showAndFocusMain();
      if (tabManager) tabManager.newTab(DEFAULT_NOTION_URL);
      return;
    }

    if (key === 'n' && !input.shift) {
      event.preventDefault();
      createSecondaryWindow(DEFAULT_NOTION_URL);
      return;
    }

    if (key === 'w' && !input.shift) {
      event.preventDefault();
      if (isTab && tabManager) {
        tabManager.closeTab();
      } else if (win && !win.isDestroyed()) {
        win.close();
      }
      return;
    }

    if (key === 'tab' && isTab && tabManager) {
      event.preventDefault();
      tabManager.switchRelative(input.shift ? -1 : 1);
      return;
    }

    if (key === ',' && !input.shift) {
      event.preventDefault();
      openPreferencesWindow();
      return;
    }

    if (key === '=' || key === '+') {
      event.preventDefault();
      if (isTab && tabManager) {
        tabManager.adjustZoom(0.1);
      } else {
        wc.setZoomFactor(clampZoom(wc.getZoomFactor() + 0.1));
      }
      return;
    }

    if (key === '-') {
      event.preventDefault();
      if (isTab && tabManager) {
        tabManager.adjustZoom(-0.1);
      } else {
        wc.setZoomFactor(clampZoom(wc.getZoomFactor() - 0.1));
      }
      return;
    }

    if (key === '0') {
      event.preventDefault();
      if (isTab && tabManager) {
        tabManager.resetZoom(currentPrefs.default_zoom);
      } else {
        wc.setZoomFactor(currentPrefs.default_zoom);
      }
      return;
    }

    if (isTab && tabManager && !input.shift && key >= '1' && key <= '9') {
      event.preventDefault();
      tabManager.selectByIndex(Number(key) - 1);
    }
  });
}

function popupWindowOptions() {
  return {
    width: 560,
    height: 700,
    minWidth: 420,
    minHeight: 420,
    title: 'Autenticação — Notion Linux',
    icon: ICON_PATH,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      spellcheck: true,
    },
  };
}

function attachWindowOpenPolicy(wc) {
  wc.setWindowOpenHandler(({ url: targetUrl }) => {
    if (isNotionUrl(targetUrl)) {
      if (tabManager && mainWindow && !mainWindow.isDestroyed()) {
        showAndFocusMain();
        tabManager.newTab(targetUrl);
      } else {
        createSecondaryWindow(targetUrl, { isPopup: false });
      }
      return { action: 'deny' };
    }
    if (isAuthPopupUrl(targetUrl)) {
      return {
        action: 'allow',
        overrideBrowserWindowOptions: popupWindowOptions(),
      };
    }
    if (isAllowedExternalUrl(targetUrl)) {
      shell.openExternal(targetUrl).catch(() => {});
    }
    return { action: 'deny' };
  });

  wc.on('did-create-window', (childWin) => {
    configureSecondaryWindow(childWin, { isPopup: true });
  });
}

function currentEffectiveZoom() {
  if (tabManager) {
    const wc = tabManager.getActiveWebContents();
    if (wc) return clampZoom(wc.getZoomFactor());
  }
  return currentPrefs.default_zoom;
}

function configureSecondaryWindow(win, { isPopup = false } = {}) {
  const wc = win.webContents;
  const initialZoom = currentEffectiveZoom();
  wc.setZoomFactor(initialZoom);
  wc.once('did-finish-load', () => {
    wc.setZoomFactor(initialZoom);
  });

  wc.on('will-navigate', (event, targetUrl) => {
    if (targetUrl && targetUrl.startsWith('file:')) return;
    if (!isInAppUrl(targetUrl)) {
      event.preventDefault();
      if (isAllowedExternalUrl(targetUrl)) {
        shell.openExternal(targetUrl).catch(() => {});
      }
      const current = wc.getURL();
      if (isPopup && (!current || current === 'about:blank') && !win.isDestroyed()) {
        win.close();
      }
    }
  });

  if (!isPopup) {
    wc.on('did-fail-load', (_event, errorCode, errorDescription, validatedURL, isMainFrame) => {
      if (!isMainFrame || errorCode === -3) return;
      if (validatedURL && validatedURL.startsWith('file:')) return;
      loadErrorPage(wc, {
        kind: 'offline',
        url: validatedURL || DEFAULT_NOTION_URL,
        detail: `${errorDescription} (${errorCode})`,
      });
    });

    wc.on('render-process-gone', (_event, details) => {
      if (details && details.reason === 'clean-exit') return;
      loadErrorPage(wc, {
        kind: 'crash',
        url: DEFAULT_NOTION_URL,
        detail: details ? details.reason : 'crashed',
      });
    });
  }

  attachWindowOpenPolicy(wc);
  attachInputShortcuts(wc, { isTab: false, win });

  secondaryWindows.add(win);
  win.on('closed', () => secondaryWindows.delete(win));
  return win;
}

function createSecondaryWindow(url, { isPopup = false } = {}) {
  const win = new BrowserWindow({
    width: isPopup ? 560 : 1200,
    height: isPopup ? 700 : 820,
    minWidth: 420,
    minHeight: 420,
    title: isPopup ? 'Autenticação — Notion Linux' : 'Notion Linux',
    icon: ICON_PATH,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      spellcheck: true,
    },
  });

  configureSecondaryWindow(win, { isPopup });
  win.loadURL(url || DEFAULT_NOTION_URL);
  return win;
}

function openPreferencesWindow() {
  if (prefsWindow && !prefsWindow.isDestroyed()) {
    prefsWindow.show();
    prefsWindow.focus();
    return;
  }

  prefsWindow = new BrowserWindow({
    width: 560,
    height: 670,
    minWidth: 480,
    minHeight: 620,
    useContentSize: true,
    resizable: true,
    title: 'Preferências — Notion Linux',
    icon: ICON_PATH,
    autoHideMenuBar: true,
    webPreferences: {
      preload: path.join(__dirname, 'preload-prefs.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });

  prefsWindow.on('closed', () => {
    prefsWindow = null;
  });
  prefsWindow.loadFile(path.join(__dirname, 'preferences.html'));
}

function createMainWindow(initialUrl) {
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 860,
    minWidth: 800,
    minHeight: 600,
    title: 'Notion Linux',
    icon: ICON_PATH,
    show: true,
    webPreferences: {
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
    },
  });

  tabManager = new TabManager(mainWindow, {
    getDefaultZoom: () => currentPrefs.default_zoom,
    attachWindowOpenPolicy,
    attachInputShortcuts,
    isWebContentsBusy,
    onCloseLastTab: () => {
      if (mainWindow && !mainWindow.isDestroyed()) {
        mainWindow.close();
      }
    },
  });

  mainWindow.on('close', (event) => {
    if (!isQuitting && currentPrefs.minimize_to_tray) {
      event.preventDefault();
      mainWindow.hide();
      if (tabManager && currentPrefs.inactive_tab_unload_secs > 0) {
        tabManager.unloadAllInactiveTabs();
      }
    }
  });

  mainWindow.on('closed', () => {
    mainWindow = null;
    tabManager = null;
  });

  tabManager.newTab(initialUrl || DEFAULT_NOTION_URL);
}

function permissionCacheKey(rawUrl, permission) {
  try {
    return `${new URL(rawUrl).origin}|${permission}`;
  } catch {
    return `${rawUrl || ''}|${permission}`;
  }
}

function setupPermissionsAndDownloads() {
  const ses = session.defaultSession;

  ses.setPermissionCheckHandler((_wc, permission, requestingOrigin) => {
    if (isPermissionAutoAllowed(requestingOrigin, permission)) {
      return true;
    }
    if (isPermissionPromptable(requestingOrigin, permission)) {
      return permissionDecisions.get(permissionCacheKey(requestingOrigin, permission)) === true;
    }
    return false;
  });

  ses.setPermissionRequestHandler((wc, permission, callback, details) => {
    const originUrl = (details && details.requestingUrl) || (wc && wc.getURL()) || '';
    if (isPermissionAutoAllowed(originUrl, permission)) {
      callback(true);
      return;
    }
    if (!isPermissionPromptable(originUrl, permission)) {
      callback(false);
      return;
    }

    const key = permissionCacheKey(originUrl, permission);
    if (permissionDecisions.has(key)) {
      const allowed = permissionDecisions.get(key);
      if (allowed && permission === 'media' && wc && !wc.isDestroyed()) {
        activeMediaWcIds.add(wc.id);
        wc.once('destroyed', () => activeMediaWcIds.delete(wc.id));
      }
      callback(allowed);
      return;
    }

    const label = permission === 'media' ? 'câmera / microfone' : 'notificações';
    const parent = BrowserWindow.getFocusedWindow() || mainWindow || undefined;
    dialog
      .showMessageBox(parent, {
        type: 'question',
        buttons: ['Negar', 'Permitir'],
        defaultId: 0,
        cancelId: 0,
        title: 'Permissão solicitada — Notion Linux',
        message: `O Notion solicitou permissão para usar ${label}.`,
        detail: originUrl,
      })
      .then(({ response }) => {
        const allowed = response === 1;
        permissionDecisions.set(key, allowed);
        if (allowed && permission === 'media' && wc && !wc.isDestroyed()) {
          activeMediaWcIds.add(wc.id);
          wc.once('destroyed', () => activeMediaWcIds.delete(wc.id));
        }
        callback(allowed);
      })
      .catch(() => callback(false));
  });

  ses.on('will-download', (_event, item, wc) => {
    if (!wc || wc.isDestroyed()) return;
    const wcId = wc.id;
    activeDownloadsByWc.set(wcId, (activeDownloadsByWc.get(wcId) || 0) + 1);
    const cleanup = () => {
      const next = (activeDownloadsByWc.get(wcId) || 1) - 1;
      if (next <= 0) activeDownloadsByWc.delete(wcId);
      else activeDownloadsByWc.set(wcId, next);
    };
    item.once('done', cleanup);
  });
}

function buildAppMenu() {
  const template = [
    {
      label: 'Arquivo',
      submenu: [
        {
          label: 'Nova aba',
          accelerator: 'CmdOrCtrl+T',
          click: () => {
            showAndFocusMain();
            if (tabManager) tabManager.newTab(DEFAULT_NOTION_URL);
          },
        },
        {
          label: 'Nova janela',
          accelerator: 'CmdOrCtrl+N',
          click: () => createSecondaryWindow(DEFAULT_NOTION_URL),
        },
        {
          label: 'Fechar aba',
          accelerator: 'CmdOrCtrl+W',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.closeTab();
            } else if (focused) {
              focused.close();
            }
          },
        },
        { type: 'separator' },
        {
          label: 'Preferências...',
          accelerator: 'CmdOrCtrl+,',
          click: () => openPreferencesWindow(),
        },
        { type: 'separator' },
        {
          label: 'Sair',
          accelerator: 'CmdOrCtrl+Q',
          click: () => {
            isQuitting = true;
            app.quit();
          },
        },
      ],
    },
    {
      label: 'Editar',
      submenu: [
        { role: 'undo', label: 'Desfazer' },
        { role: 'redo', label: 'Refazer' },
        { type: 'separator' },
        { role: 'cut', label: 'Recortar' },
        { role: 'copy', label: 'Copiar' },
        { role: 'paste', label: 'Colar' },
        { role: 'selectAll', label: 'Selecionar tudo' },
      ],
    },
    {
      label: 'Exibir',
      submenu: [
        {
          label: 'Recarregar',
          accelerator: 'CmdOrCtrl+R',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.reloadActive(false);
            } else if (focused && focused !== prefsWindow) {
              const currentUrl = focused.webContents.getURL();
              if (currentUrl.startsWith('file:')) {
                focused.webContents.loadURL(extractErrorRetryUrl(currentUrl, DEFAULT_NOTION_URL));
              } else {
                focused.webContents.reload();
              }
            }
          },
        },
        {
          label: 'Forçar recarregamento',
          accelerator: 'CmdOrCtrl+Shift+R',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.reloadActive(true);
            } else if (focused && focused !== prefsWindow) {
              const currentUrl = focused.webContents.getURL();
              if (currentUrl.startsWith('file:')) {
                focused.webContents.loadURL(extractErrorRetryUrl(currentUrl, DEFAULT_NOTION_URL));
              } else {
                focused.webContents.reloadIgnoringCache();
              }
            }
          },
        },
        { type: 'separator' },
        {
          label: 'Aumentar zoom',
          accelerator: 'CmdOrCtrl+Plus',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.adjustZoom(0.1);
            } else if (focused && focused !== prefsWindow) {
              focused.webContents.setZoomFactor(
                clampZoom(focused.webContents.getZoomFactor() + 0.1)
              );
            }
          },
        },
        {
          label: 'Diminuir zoom',
          accelerator: 'CmdOrCtrl+-',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.adjustZoom(-0.1);
            } else if (focused && focused !== prefsWindow) {
              focused.webContents.setZoomFactor(
                clampZoom(focused.webContents.getZoomFactor() - 0.1)
              );
            }
          },
        },
        {
          label: 'Zoom padrão',
          accelerator: 'CmdOrCtrl+0',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.resetZoom(currentPrefs.default_zoom);
            } else if (focused && focused !== prefsWindow) {
              focused.webContents.setZoomFactor(currentPrefs.default_zoom);
            }
          },
        },
        { type: 'separator' },
        {
          label: 'Tela cheia',
          accelerator: 'F11',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused) focused.setFullScreen(!focused.isFullScreen());
          },
        },
      ],
    },
    {
      label: 'Navegação',
      submenu: [
        {
          label: 'Voltar',
          accelerator: 'Alt+Left',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.goBack();
            } else if (focused && focused.webContents.navigationHistory.canGoBack()) {
              focused.webContents.navigationHistory.goBack();
            }
          },
        },
        {
          label: 'Avançar',
          accelerator: 'Alt+Right',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.goForward();
            } else if (focused && focused.webContents.navigationHistory.canGoForward()) {
              focused.webContents.navigationHistory.goForward();
            }
          },
        },
        {
          label: 'Início',
          accelerator: 'Alt+Home',
          click: () => {
            const focused = BrowserWindow.getFocusedWindow();
            if (focused === mainWindow && tabManager) {
              tabManager.goHome();
            } else if (focused && focused !== prefsWindow) {
              focused.webContents.loadURL(DEFAULT_NOTION_URL);
            }
          },
        },
        { type: 'separator' },
        {
          label: 'Próxima aba',
          accelerator: 'Ctrl+Tab',
          click: () => tabManager && tabManager.switchRelative(1),
        },
        {
          label: 'Aba anterior',
          accelerator: 'Ctrl+Shift+Tab',
          click: () => tabManager && tabManager.switchRelative(-1),
        },
      ],
    },
  ];

  Menu.setApplicationMenu(Menu.buildFromTemplate(template));
}

function setupTray() {
  try {
    const icon = nativeImage.createFromPath(TRAY_ICON_PATH);
    tray = new Tray(icon);
    tray.setToolTip('Notion Linux');
    tray.on('click', () => toggleMainWindow());

    const contextMenu = Menu.buildFromTemplate([
      { label: 'Mostrar / Ocultar', click: () => toggleMainWindow() },
      { type: 'separator' },
      {
        label: 'Nova aba',
        click: () => {
          showAndFocusMain();
          if (tabManager) tabManager.newTab(DEFAULT_NOTION_URL);
        },
      },
      { label: 'Nova janela', click: () => createSecondaryWindow(DEFAULT_NOTION_URL) },
      { label: 'Preferências...', click: () => openPreferencesWindow() },
      { type: 'separator' },
      {
        label: 'Sair',
        click: () => {
          isQuitting = true;
          app.quit();
        },
      },
    ]);
    tray.setContextMenu(contextMenu);
  } catch (err) {
    console.warn('[notion-linux] tray unavailable:', err.message || err);
  }
}

function setupIpc() {
  ipcMain.handle('tabs:list', () => (tabManager ? tabManager.listInfo() : []));
  ipcMain.handle('tabs:select', (_event, id) => {
    if (tabManager) tabManager.selectTab(id);
  });
  ipcMain.handle('tabs:close', (_event, id) => {
    if (tabManager) tabManager.closeTab(id);
  });
  ipcMain.handle('tabs:new', () => {
    if (tabManager) tabManager.newTab(DEFAULT_NOTION_URL);
  });

  ipcMain.handle('prefs:get', () => ({
    prefs: currentPrefs,
    shortcut_warning: shortcutWarning,
  }));

  ipcMain.handle('prefs:save', (_event, nextPrefs) => {
    const rawShortcut =
      nextPrefs && typeof nextPrefs.global_shortcut === 'string'
        ? nextPrefs.global_shortcut.trim()
        : '';
    const validation = validateGlobalShortcut(rawShortcut);
    if (!validation.valid) {
      return {
        saved: false,
        prefs: currentPrefs,
        shortcut_warning: validation.error,
      };
    }

    const prevZoom = currentPrefs.default_zoom;
    currentPrefs = savePreferences(PREFS_FILE, nextPrefs);
    registerConfiguredGlobalShortcut();

    if (currentPrefs.default_zoom !== prevZoom) {
      if (tabManager) {
        tabManager.applyDefaultZoomToAll(currentPrefs.default_zoom);
      }
      for (const win of secondaryWindows) {
        if (!win.isDestroyed()) {
          win.webContents.setZoomFactor(currentPrefs.default_zoom);
        }
      }
    }
    return {
      saved: true,
      prefs: currentPrefs,
      shortcut_warning: shortcutWarning,
    };
  });

  ipcMain.handle('prefs:close', () => {
    if (prefsWindow && !prefsWindow.isDestroyed()) {
      prefsWindow.close();
    }
  });
}

app.on('second-instance', (_event, argv) => {
  const link = extractDeepLinkFromArgv(argv);
  if (link) {
    handleDeepLink(link);
  } else {
    showAndFocusMain();
  }
});

app.on('open-url', (event, rawUrl) => {
  event.preventDefault();
  const converted = notionDeepLinkToHttps(rawUrl);
  if (converted) {
    if (app.isReady()) {
      handleDeepLink(converted);
    } else {
      pendingDeepLink = converted;
    }
  }
});

app.on('before-quit', () => {
  isQuitting = true;
});

app.on('will-quit', () => {
  globalShortcut.unregisterAll();
});

app.on('window-all-closed', () => {
  if (isQuitting || !currentPrefs.minimize_to_tray) {
    app.quit();
  }
});

app.whenReady().then(() => {
  app.setAsDefaultProtocolClient('notion');
  session.defaultSession.setUserAgent(cleanUserAgent(session.defaultSession.getUserAgent()));
  setupPermissionsAndDownloads();

  setupIpc();
  buildAppMenu();
  setupTray();
  registerConfiguredGlobalShortcut();

  createMainWindow(pendingDeepLink || DEFAULT_NOTION_URL);
  pendingDeepLink = null;

  setInterval(() => {
    if (tabManager && currentPrefs.inactive_tab_unload_secs > 0) {
      tabManager.unloadStaleTabs(currentPrefs.inactive_tab_unload_secs);
    }
  }, 10_000).unref();
});
