'use strict';

const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('notionPrefs', {
  getPreferencesView: () => ipcRenderer.invoke('prefs:get'),
  savePreferences: (prefs) => ipcRenderer.invoke('prefs:save', prefs),
  closePreferences: () => ipcRenderer.invoke('prefs:close'),
});
