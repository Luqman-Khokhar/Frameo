// Window and tray icons follow the system theme (the panel's colour), not Frameo's own light/dark setting.
// Window list (panel, left): the colour app tile, dark or light. Tray (panel, right): a plain white glyph on a dark panel, black on a light one.
// Sources: assets/src/*.svg.
const { nativeImage, nativeTheme, BrowserWindow } = require('electron');
const path = require('path');

const A = (n) => path.join(__dirname, '..', 'assets', n);
const ink = () => (nativeTheme.shouldUseDarkColors ? 'white' : 'black');
const windowIcon = () => nativeImage.createFromPath(A(nativeTheme.shouldUseDarkColors ? 'icon-dark.png' : 'icon-light.png'));
/* state: 'idle' | 'rec' | 'saved' */
const trayIcon = (state = 'idle') => nativeImage.createFromPath(A(`tray${state === 'idle' ? '' : '-' + state}-${ink()}.png`)).resize({ width: 22, height: 22 });
/* Re-apply icons when the system theme flips; onChange lets the caller refresh the tray. */
function watch(onChange) {
  nativeTheme.on('updated', () => {
    const ic = windowIcon();
    for (const w of BrowserWindow.getAllWindows()) if (!w.isDestroyed()) w.setIcon(ic);
    if (onChange) onChange();
  });
}
module.exports = { windowIcon, trayIcon, watch };
