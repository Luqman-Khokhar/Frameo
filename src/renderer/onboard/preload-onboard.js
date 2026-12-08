const { contextBridge, ipcRenderer } = require('electron');
contextBridge.exposeInMainWorld('tour', {
  init: () => ipcRenderer.invoke('onboard:init'),
  done: () => ipcRenderer.send('onboard:done')
});
