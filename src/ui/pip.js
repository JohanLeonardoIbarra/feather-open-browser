const pipImg = document.querySelector('#pip-img');
const pipStandby = document.querySelector('#pip-standby');
const pipDot = document.querySelector('#pip-dot');
const pipTitle = document.querySelector('#pip-title');
const pipRestore = document.querySelector('#pip-restore');
const pipClose = document.querySelector('#pip-close');

const tauri = window.__TAURI__;
const invoke = tauri?.core?.invoke;
const listen = tauri?.event?.listen;

function currentWin() {
  return tauri?.window?.getCurrentWindow?.() ?? tauri?.window?.getCurrent?.();
}

if (pipRestore) {
  pipRestore.addEventListener('click', () => {
    void invoke?.('focus_main_window');
  });
}

if (pipClose) {
  pipClose.addEventListener('click', () => {
    void currentWin()?.close();
  });
}

if (listen) {
  void listen('pip:frame', (event) => {
    const payload = event.payload || {};
    if (pipDot) {
      pipDot.className = `pip-dot ${payload.status || 'standby'}`;
    }
    if (pipTitle) {
      const label = payload.deviceName
        ? `${payload.deviceName} · ${payload.url || ''}`
        : (payload.url || 'En espera');
      pipTitle.textContent = label;
      pipTitle.title = label;
    }
    if (payload.dataUrl && pipImg && pipStandby) {
      pipImg.src = payload.dataUrl;
      pipImg.hidden = false;
      pipStandby.hidden = true;
    } else if (pipImg && pipStandby) {
      pipImg.hidden = true;
      pipStandby.hidden = false;
    }
  });
}
