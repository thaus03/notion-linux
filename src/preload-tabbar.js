'use strict';

const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('notionTabBar', {
  onUpdate: (callback) => {
    ipcRenderer.on('tabs:update', (_event, tabs) => callback(tabs));
  },
  requestState: () => ipcRenderer.invoke('tabs:list'),
  selectTab: (id) => ipcRenderer.invoke('tabs:select', id),
  closeTab: (id) => ipcRenderer.invoke('tabs:close', id),
  newTab: () => ipcRenderer.invoke('tabs:new'),
});
