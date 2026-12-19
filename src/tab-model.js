'use strict';

const { clampZoom, DEFAULT_ZOOM } = require('./prefs');

class TabModel {
  constructor() {
    this.nextId = 1;
    this.tabs = [];
    this.activeId = null;
  }

  createTab(url, zoom = DEFAULT_ZOOM, now = Date.now()) {
    if (this.activeId) {
      const prev = this.getTab(this.activeId);
      if (prev) prev.lastActiveAt = now;
    }
    const id = `tab-${this.nextId++}`;
    const entry = {
      id,
      title: 'Notion',
      url,
      zoom: clampZoom(zoom),
      loaded: true,
      lastActiveAt: now,
      history: null,
    };
    this.tabs.push(entry);
    this.activeId = id;
    return entry;
  }

  getTab(id) {
    return this.tabs.find((t) => t.id === id) || null;
  }

  getActiveTab() {
    return this.getTab(this.activeId);
  }

  activateTab(id, now = Date.now()) {
    const target = this.getTab(id);
    if (!target) return null;
    if (this.activeId && this.activeId !== id) {
      const prev = this.getTab(this.activeId);
      if (prev) prev.lastActiveAt = now;
    }
    this.activeId = id;
    target.lastActiveAt = now;
    return target;
  }

  switchRelative(delta, now = Date.now()) {
    if (this.tabs.length <= 1) return this.getActiveTab();
    const idx = this.tabs.findIndex((t) => t.id === this.activeId);
    const cur = idx >= 0 ? idx : 0;
    const nextIdx = (cur + delta + this.tabs.length) % this.tabs.length;
    return this.activateTab(this.tabs[nextIdx].id, now);
  }

  removeTab(id, now = Date.now()) {
    const idx = this.tabs.findIndex((t) => t.id === id);
    if (idx === -1) return null;
    const [removed] = this.tabs.splice(idx, 1);
    if (this.activeId === id) {
      if (this.tabs.length === 0) {
        this.activeId = null;
      } else {
        const nextIdx = Math.min(idx, this.tabs.length - 1);
        this.activeId = this.tabs[nextIdx].id;
        this.tabs[nextIdx].lastActiveAt = now;
      }
    }
    return {
      removed,
      nextActive: this.getActiveTab(),
    };
  }

  updateTitle(id, title) {
    const tab = this.getTab(id);
    if (!tab) return false;
    const clean = typeof title === 'string' && title.trim() ? title.trim() : 'Notion';
    if (tab.title === clean) return false;
    tab.title = clean;
    return true;
  }

  updateUrl(id, url) {
    const tab = this.getTab(id);
    if (!tab || typeof url !== 'string' || !url) return false;
    tab.url = url;
    return true;
  }

  setZoom(id, zoom) {
    const tab = this.getTab(id);
    if (!tab) return null;
    tab.zoom = clampZoom(zoom);
    return tab.zoom;
  }

  findTabsToUnload(timeoutSecs, now = Date.now()) {
    if (!timeoutSecs || timeoutSecs <= 0) return [];
    const thresholdMs = timeoutSecs * 1000;
    return this.tabs.filter(
      (t) => t.id !== this.activeId && t.loaded && now - t.lastActiveAt >= thresholdMs
    );
  }

  findAllInactiveLoadedTabs() {
    return this.tabs.filter((t) => t.id !== this.activeId && t.loaded);
  }

  markUnloaded(id, savedUrl, savedHistory = null) {
    const tab = this.getTab(id);
    if (!tab) return false;
    if (savedUrl) tab.url = savedUrl;
    tab.history =
      savedHistory && Array.isArray(savedHistory.entries) && savedHistory.entries.length > 0
        ? { entries: savedHistory.entries, index: savedHistory.index }
        : null;
    tab.loaded = false;
    return true;
  }

  markLoaded(id, now = Date.now()) {
    const tab = this.getTab(id);
    if (!tab) return false;
    tab.loaded = true;
    tab.lastActiveAt = now;
    return true;
  }

  listInfo() {
    return this.tabs.map((t) => ({
      id: t.id,
      title: t.title,
      active: t.id === this.activeId,
      unloaded: !t.loaded,
    }));
  }
}

module.exports = { TabModel };
