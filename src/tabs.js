'use strict';

const path = require('node:path');
const { WebContentsView, shell } = require('electron');
const { TabModel } = require('./tab-model');
const { DEFAULT_NOTION_URL, isInAppUrl, isAllowedExternalUrl } = require('./routing');
const { clampZoom } = require('./prefs');

const TAB_BAR_HEIGHT = 36;
const ERROR_PAGE_PATH = path.join(__dirname, 'error.html');

function loadErrorPage(wc, { kind, url, detail }) {
  if (!wc || wc.isDestroyed()) return;
  wc.loadFile(ERROR_PAGE_PATH, {
    query: {
      kind: kind || 'offline',
      url: url || DEFAULT_NOTION_URL,
      detail: detail || '',
    },
  }).catch(() => {});
}

function extractErrorRetryUrl(currentUrl, fallbackUrl) {
  try {
    const parsed = new URL(currentUrl);
    if (parsed.protocol === 'file:') {
      const target = parsed.searchParams.get('url');
      if (target && isInAppUrl(target)) {
        const candidate = new URL(target);
        if (candidate.protocol === 'http:' || candidate.protocol === 'https:') {
          return candidate.toString();
        }
      }
    }
  } catch {
    // ignore malformed URL
  }
  return fallbackUrl || DEFAULT_NOTION_URL;
}

class TabManager {
  constructor(mainWindow, options) {
    this.win = mainWindow;
    this.options = options;
    this.model = new TabModel();
    this.views = new Map();
    this.tabBarView = null;
    this.tabBarAttached = false;
    this.layoutTimers = new Set();

    const relayout = () => this.scheduleLayout();
    this.win.on('resize', relayout);
    this.win.on('maximize', relayout);
    this.win.on('unmaximize', relayout);
    this.win.on('enter-full-screen', relayout);
    this.win.on('leave-full-screen', relayout);
    this.win.on('restore', relayout);
    this.win.on('show', relayout);
    if (this.win.contentView && typeof this.win.contentView.on === 'function') {
      this.win.contentView.on('bounds-changed', () => this.layout());
    }
    this.win.on('closed', () => this.destroyAll());
  }

  clearLayoutTimers() {
    for (const timer of this.layoutTimers) {
      clearTimeout(timer);
    }
    this.layoutTimers.clear();
  }

  scheduleLayout() {
    this.layout();
    this.clearLayoutTimers();
    for (const delay of [50, 180]) {
      const timer = setTimeout(() => {
        this.layoutTimers.delete(timer);
        this.layout();
      }, delay);
      this.layoutTimers.add(timer);
    }
  }

  ensureTabBar() {
    if (this.tabBarView) return;
    this.tabBarView = new WebContentsView({
      webPreferences: {
        preload: path.join(__dirname, 'preload-tabbar.js'),
        contextIsolation: true,
        nodeIntegration: false,
        sandbox: true,
      },
    });
    this.tabBarView.webContents.loadFile(path.join(__dirname, 'tabbar.html'));
    this.tabBarView.webContents.on('did-finish-load', () => {
      this.syncTabBar();
    });
  }

  hasVisibleTabBar() {
    return this.model.tabs.length >= 2;
  }

  layout() {
    if (!this.win || this.win.isDestroyed()) return;
    const contentBounds =
      this.win.contentView && typeof this.win.contentView.getBounds === 'function'
        ? this.win.contentView.getBounds()
        : null;
    const [fallbackWidth, fallbackHeight] = this.win.getContentSize();
    const width = contentBounds && contentBounds.width > 0 ? contentBounds.width : fallbackWidth;
    const height = contentBounds && contentBounds.height > 0 ? contentBounds.height : fallbackHeight;
    const showBar = this.hasVisibleTabBar();

    if (showBar) {
      this.ensureTabBar();
      if (!this.tabBarAttached) {
        this.win.contentView.addChildView(this.tabBarView);
        this.tabBarAttached = true;
      }
      this.tabBarView.setVisible(true);
      this.tabBarView.setBounds({ x: 0, y: 0, width, height: TAB_BAR_HEIGHT });
    } else if (this.tabBarView && this.tabBarAttached) {
      this.tabBarView.setVisible(false);
      this.win.contentView.removeChildView(this.tabBarView);
      this.tabBarAttached = false;
    }

    const top = showBar ? TAB_BAR_HEIGHT : 0;
    const contentHeight = Math.max(0, height - top);

    for (const [id, view] of this.views.entries()) {
      const isActive = id === this.model.activeId;
      view.setVisible(isActive);
      if (isActive) {
        view.setBounds({ x: 0, y: top, width, height: contentHeight });
      }
    }
  }

  syncTabBar() {
    const info = this.model.listInfo();
    if (this.tabBarView && !this.tabBarView.webContents.isDestroyed()) {
      this.tabBarView.webContents.send('tabs:update', info);
    }
    const active = this.model.getActiveTab();
    if (active && !this.win.isDestroyed()) {
      const title = active.title && active.title !== 'Notion'
        ? `${active.title} — Notion Linux`
        : 'Notion Linux';
      this.win.setTitle(title);
    }
  }

  createViewForTab(tab) {
    const view = new WebContentsView({
      webPreferences: {
        contextIsolation: true,
        nodeIntegration: false,
        sandbox: true,
        spellcheck: true,
      },
    });

    const wc = view.webContents;
    wc.setZoomFactor(tab.zoom);

    wc.on('page-title-updated', (_event, title) => {
      if (this.model.updateTitle(tab.id, title)) {
        this.syncTabBar();
      }
    });

    wc.on('did-navigate', (_event, url) => {
      if (url && !url.startsWith('file:')) {
        this.model.updateUrl(tab.id, url);
      }
    });

    wc.on('did-navigate-in-page', (_event, url) => {
      if (url && !url.startsWith('file:')) {
        this.model.updateUrl(tab.id, url);
      }
    });

    wc.on('did-finish-load', () => {
      wc.setZoomFactor(tab.zoom);
    });

    wc.on('did-fail-load', (_event, errorCode, errorDescription, validatedURL, isMainFrame) => {
      if (!isMainFrame || errorCode === -3) return;
      if (validatedURL && validatedURL.startsWith('file:')) return;
      loadErrorPage(wc, {
        kind: 'offline',
        url: validatedURL || tab.url || DEFAULT_NOTION_URL,
        detail: `${errorDescription} (${errorCode})`,
      });
    });

    wc.on('render-process-gone', (_event, details) => {
      if (details && details.reason === 'clean-exit') return;
      loadErrorPage(wc, {
        kind: 'crash',
        url: tab.url || DEFAULT_NOTION_URL,
        detail: details ? details.reason : 'crashed',
      });
    });

    wc.on('will-navigate', (event, url) => {
      if (!isInAppUrl(url)) {
        event.preventDefault();
        if (isAllowedExternalUrl(url)) {
          shell.openExternal(url).catch(() => {});
        }
      }
    });

    this.options.attachWindowOpenPolicy(wc);
    this.options.attachInputShortcuts(wc, { isTab: true });

    this.win.contentView.addChildView(view);
    this.views.set(tab.id, view);
    if (tab.history && Array.isArray(tab.history.entries) && tab.history.entries.length > 0) {
      const saved = tab.history;
      tab.history = null;
      wc.navigationHistory
        .restore({ entries: saved.entries, index: saved.index })
        .catch(() => {
          if (!wc.isDestroyed()) {
            wc.loadURL(tab.url || DEFAULT_NOTION_URL);
          }
        });
    } else {
      wc.loadURL(tab.url || DEFAULT_NOTION_URL);
    }
    return view;
  }

  newTab(url) {
    const targetUrl = url || DEFAULT_NOTION_URL;
    const active = this.model.getActiveTab();
    const zoom = active ? active.zoom : this.options.getDefaultZoom();
    const tab = this.model.createTab(targetUrl, zoom);
    const view = this.createViewForTab(tab);
    this.layout();
    this.syncTabBar();
    view.webContents.focus();
    return tab;
  }

  selectTab(id) {
    const tab = this.model.activateTab(id);
    if (!tab) return;
    if (!tab.loaded || !this.views.has(tab.id)) {
      this.model.markLoaded(tab.id);
      this.createViewForTab(tab);
    }
    this.layout();
    this.syncTabBar();
    const view = this.views.get(tab.id);
    if (view && !view.webContents.isDestroyed()) {
      view.webContents.focus();
    }
  }

  selectByIndex(index) {
    if (index < 0 || index >= this.model.tabs.length) return;
    this.selectTab(this.model.tabs[index].id);
  }

  switchRelative(delta) {
    const next = this.model.switchRelative(delta);
    if (next) this.selectTab(next.id);
  }

  closeTab(id) {
    if (this.model.tabs.length <= 1) {
      this.options.onCloseLastTab();
      return;
    }
    const targetId = id || this.model.activeId;
    const result = this.model.removeTab(targetId);
    if (!result) return;
    this.destroyView(targetId);
    if (result.nextActive) {
      this.selectTab(result.nextActive.id);
    } else {
      this.layout();
      this.syncTabBar();
    }
  }

  destroyView(id) {
    const view = this.views.get(id);
    if (!view) return;
    this.views.delete(id);
    if (this.win && !this.win.isDestroyed()) {
      try {
        this.win.contentView.removeChildView(view);
      } catch {
        // already removed
      }
    }
    if (!view.webContents.isDestroyed()) {
      view.webContents.close();
    }
  }

  isTabBusy(tab) {
    const view = this.views.get(tab.id);
    if (!view || view.webContents.isDestroyed()) return false;
    const wc = view.webContents;
    if (wc.isCurrentlyAudible()) return true;
    if (this.options.isWebContentsBusy && this.options.isWebContentsBusy(wc)) {
      return true;
    }
    return false;
  }

  unloadTab(tab) {
    const view = this.views.get(tab.id);
    let savedUrl = tab.url;
    let savedHistory = null;
    if (view && !view.webContents.isDestroyed()) {
      const wc = view.webContents;
      const current = wc.getURL();
      if (current && current !== 'about:blank' && !current.startsWith('file:')) {
        savedUrl = current;
      }
      try {
        const rawEntries = wc.navigationHistory.getAllEntries();
        const rawIndex = wc.navigationHistory.getActiveIndex();
        const entries = [];
        let keptUpToActive = 0;
        for (let i = 0; i < rawEntries.length; i += 1) {
          const entry = rawEntries[i];
          if (entry && entry.url && !entry.url.startsWith('file:')) {
            entries.push(entry);
            if (i <= rawIndex) {
              keptUpToActive += 1;
            }
          }
        }
        if (entries.length > 0) {
          const index = Math.max(0, Math.min(keptUpToActive - 1, entries.length - 1));
          savedHistory = { entries, index };
        }
      } catch {
        // ignore if navigationHistory is unavailable
      }
    }
    this.destroyView(tab.id);
    this.model.markUnloaded(tab.id, savedUrl, savedHistory);
  }

  unloadStaleTabs(timeoutSecs) {
    const stale = this.model.findTabsToUnload(timeoutSecs).filter((t) => !this.isTabBusy(t));
    if (stale.length === 0) return;
    for (const tab of stale) {
      this.unloadTab(tab);
    }
    this.syncTabBar();
  }

  unloadAllInactiveTabs() {
    const inactive = this.model.findAllInactiveLoadedTabs().filter((t) => !this.isTabBusy(t));
    if (inactive.length === 0) return;
    for (const tab of inactive) {
      this.unloadTab(tab);
    }
    this.syncTabBar();
  }

  getActiveWebContents() {
    const active = this.model.getActiveTab();
    if (!active) return null;
    const view = this.views.get(active.id);
    if (!view || view.webContents.isDestroyed()) return null;
    return view.webContents;
  }

  reloadActive(bypassCache = false) {
    const wc = this.getActiveWebContents();
    const active = this.model.getActiveTab();
    if (!wc) return;
    const currentUrl = wc.getURL();
    if (currentUrl.startsWith('file:')) {
      wc.loadURL(extractErrorRetryUrl(currentUrl, active && active.url));
      return;
    }
    if (bypassCache) {
      wc.reloadIgnoringCache();
    } else {
      wc.reload();
    }
  }

  goBack() {
    const wc = this.getActiveWebContents();
    if (wc && wc.navigationHistory.canGoBack()) {
      wc.navigationHistory.goBack();
    }
  }

  goForward() {
    const wc = this.getActiveWebContents();
    if (wc && wc.navigationHistory.canGoForward()) {
      wc.navigationHistory.goForward();
    }
  }

  goHome() {
    const wc = this.getActiveWebContents();
    if (wc) {
      wc.loadURL(DEFAULT_NOTION_URL);
    }
  }

  syncZoomState(nextZoom) {
    const clamped = clampZoom(nextZoom);
    for (const tab of this.model.tabs) {
      tab.zoom = clamped;
      const view = this.views.get(tab.id);
      if (view && !view.webContents.isDestroyed()) {
        view.webContents.setZoomFactor(clamped);
      }
    }
    return clamped;
  }

  adjustZoom(delta) {
    const wc = this.getActiveWebContents();
    const active = this.model.getActiveTab();
    if (!active) return;
    const base = wc ? wc.getZoomFactor() : active.zoom;
    this.syncZoomState(base + delta);
  }

  resetZoom(targetZoom) {
    const active = this.model.getActiveTab();
    if (!active) return;
    this.syncZoomState(targetZoom);
  }

  applyDefaultZoomToAll(zoom) {
    this.syncZoomState(zoom);
  }

  listInfo() {
    return this.model.listInfo();
  }

  destroyAll() {
    this.clearLayoutTimers();
    for (const id of [...this.views.keys()]) {
      this.destroyView(id);
    }
    if (this.tabBarView && !this.tabBarView.webContents.isDestroyed()) {
      this.tabBarView.webContents.close();
    }
    this.tabBarView = null;
    this.tabBarAttached = false;
  }
}

module.exports = { TabManager, TAB_BAR_HEIGHT, loadErrorPage, extractErrorRetryUrl };
