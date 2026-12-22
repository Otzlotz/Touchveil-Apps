const { contextBridge, ipcRenderer } = require('electron')

contextBridge.exposeInMainWorld('touchveil', {
    search: (text) => ipcRenderer.send('search', text),
    close: () => ipcRenderer.send('close')
})
