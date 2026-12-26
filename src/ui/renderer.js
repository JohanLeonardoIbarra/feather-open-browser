const spacesElement = document.querySelector('#spaces');
const tabsElement = document.querySelector('#tabs');
const tabsBar = document.querySelector('#tabs-bar');
const urlForm = document.querySelector('#url-form');
const urlInput = document.querySelector('#url-input');
const apiStatus = document.querySelector('#api-status');
const agentIndicator = document.querySelector('#agent-indicator');
const agentIndicatorLabel = document.querySelector('#agent-indicator-label');
const standbyView = document.querySelector('#standby-view');
const reloadButton = document.querySelector('#reload');

let state = null;

const iconShapes = {
  page: [['path', { d: 'M5 2.75h7l4 4v10.5H5z' }], ['path', { d: 'M12 2.75v4h4M8 11h5M8 14h5' }]],
  close: [['path', { d: 'm5 5 10 10M15 5 5 15' }]],
  copy: [['rect', { x: '7', y: '7', width: '9', height: '9', rx: '1.5' }], ['path', { d: 'M4 13V5.5A1.5 1.5 0 0 1 5.5 4H13' }]],
  download: [['path', { d: 'M10 3.5v8.5m0 0-3-3m3 3 3-3M4 14.5v1a1.5 1.5 0 0 0 1.5 1.5h9A1.5 1.5 0 0 0 16 15.5v-1' }]],
  check: [['path', { d: 'm4.5 10.5 3.5 3.5 7.5-8' }]]
};

function icon(name, className = '') {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('aria-hidden', 'true');
  if (className) svg.setAttribute('class', className);
  for (const [tag, attributes] of iconShapes[name] || []) {
    const child = document.createElementNS('http://www.w3.org/2000/svg', tag);
    for (const [key, value] of Object.entries(attributes)) child.setAttribute(key, value);
    svg.append(child);
  }
  return svg;
}

function activeSpace() {
  return state?.spaces.find((space) => space.id === state.activeSpaceId);
}

function activeTab() {
  const space = activeSpace();
  return space?.tabs.find((tab) => tab.id === space.activeTabId);
}

function renderSpaces() {
  spacesElement.replaceChildren();
  for (const space of state.spaces) {
    const chip = document.createElement('button');
    chip.type = 'button';
    chip.className = `space-chip${space.id === state.activeSpaceId ? ' active' : ''}`;
    chip.setAttribute('role', 'tab');
    chip.setAttribute('aria-selected', String(space.id === state.activeSpaceId));
    chip.dataset.status = space.status;
    chip.addEventListener('click', () => { void window.browser.activateSpace(space.id); });

    const dot = document.createElement('span');
    dot.className = 'space-dot';

    const label = document.createElement('span');
    label.className = 'space-label';
    label.textContent = space.name;

    const closeBtn = document.createElement('span');
    closeBtn.className = 'space-close-hint';
    closeBtn.title = 'Cerrar Space';
    closeBtn.append(icon('close'));
    closeBtn.addEventListener('click', (e) => {
      e.stopPropagation();
      void window.browser.closeSpace(space.id);
    });

    chip.append(dot, label, closeBtn);
    spacesElement.append(chip);
  }
}

function renderTabs(space) {
  tabsElement.replaceChildren();
  if (!space) return;
  for (const tab of space.tabs) {
    const item = document.createElement('div');
    item.className = `tab${tab.id === space.activeTabId ? ' active' : ''}`;

    const select = document.createElement('button');
    select.type = 'button';
    select.className = 'tab-select';
    select.setAttribute('role', 'tab');
    select.setAttribute('aria-selected', String(tab.id === space.activeTabId));
    select.addEventListener('click', () => { void window.browser.activateTab(space.id, tab.id); });
    select.append(icon('page', 'tab-icon'));

    const title = document.createElement('span');
    title.className = 'tab-title';
    title.textContent = tab.title || 'Nueva pestaña';
    title.title = tab.url;
    select.append(title);

    item.append(select);
    tabsElement.append(item);
  }
}

const deviceBackdrop = document.querySelector('#device-backdrop');
const deviceFrame = document.querySelector('#device-frame');
const deviceTopBar = document.querySelector('#device-top-bar');
const deviceBottomBar = document.querySelector('#device-bottom-bar');
const deviceLabelEl = document.querySelector('#device-label');
const viewportToggle = document.querySelector('#viewport-toggle');
const viewWebButton = document.querySelector('#view-web');
const viewMobileButton = document.querySelector('#view-mobile');

function renderResponsiveDevice(space, hasActiveSpace) {
  const mobileVp = hasActiveSpace ? space?.mobileViewport : null;
  if (viewportToggle) {
    viewportToggle.hidden = !mobileVp;
    if (mobileVp) {
      const isMobileActive = Boolean(space?.viewport);
      viewWebButton?.classList.toggle('active', !isMobileActive);
      viewMobileButton?.classList.toggle('active', isMobileActive);
      if (viewMobileButton) {
        viewMobileButton.title = mobileVp.deviceName ? `Vista móvil (${mobileVp.deviceName})` : 'Vista móvil';
      }
    }
  }

  const vp = hasActiveSpace ? space?.viewport : null;
  const active = Boolean(vp);
  document.documentElement.classList.toggle('has-responsive-viewport', active);
  document.body.classList.toggle('has-responsive-viewport', active);
  if (!deviceBackdrop || !deviceFrame) return;
  if (!active) {
    deviceBackdrop.hidden = true;
    return;
  }
  const winW = window.innerWidth || 1380;
  const winH = window.innerHeight || 900;
  const toolbarH = 76;
  const topInset = Math.max(0, Math.min(120, vp.topInset || 0));
  const bottomInset = Math.max(0, Math.min(120, vp.bottomInset || 0));
  const frameW = Math.max(240, Math.min(winW, vp.width));
  const availH = Math.max(200, winH - toolbarH - 16);
  const frameH = Math.max(280, Math.min(availH, vp.height));
  const frameX = Math.max(0, (winW - frameW) / 2);
  const frameY = Math.max(0, (winH - toolbarH - frameH) / 2);

  deviceBackdrop.hidden = false;
  deviceFrame.style.left = `${frameX}px`;
  deviceFrame.style.top = `${frameY}px`;
  deviceFrame.style.width = `${frameW}px`;
  deviceFrame.style.height = `${frameH}px`;
  if (deviceTopBar) {
    deviceTopBar.style.height = `${topInset}px`;
    deviceTopBar.hidden = topInset <= 0;
  }
  if (deviceBottomBar) {
    deviceBottomBar.style.height = `${bottomInset}px`;
    deviceBottomBar.hidden = bottomInset <= 0;
  }
  if (deviceLabelEl) {
    const name = vp.deviceName ? `${vp.deviceName} · ` : '';
    const webH = Math.max(160, Math.round(frameH - topInset - bottomInset));
    deviceLabelEl.textContent = `${name}${Math.round(frameW)}×${webH}`;
  }
}

function render() {
  if (!state) return;

  const space = activeSpace();
  const currentTab = activeTab();
  const hasSpaces = state.spaces.length > 0;
  const hasActiveSpace = Boolean(hasSpaces && space);

  renderResponsiveDevice(space, hasActiveSpace);

  if (standbyView) {
    standbyView.hidden = hasActiveSpace;
    standbyView.style.display = hasActiveSpace ? 'none' : 'flex';
  }
  if (hasActiveSpace) {
    document.documentElement.classList.add('has-active-space');
    document.body.classList.add('has-active-space');
  } else {
    document.documentElement.classList.remove('has-active-space');
    document.body.classList.remove('has-active-space');
  }
  if (tabsBar) {
    tabsBar.style.display = hasActiveSpace ? 'flex' : 'none';
  }

  renderSpaces();
  renderTabs(space);

  if (agentIndicator && agentIndicatorLabel) {
    if (!hasSpaces) {
      agentIndicator.className = 'agent-indicator standby';
      agentIndicatorLabel.textContent = 'En espera';
    } else if (space?.status === 'working') {
      agentIndicator.className = 'agent-indicator working';
      agentIndicatorLabel.textContent = 'Agente trabajando';
    } else if (space?.status === 'needs_user') {
      agentIndicator.className = 'agent-indicator ready';
      agentIndicatorLabel.textContent = 'Requiere intervención';
    } else {
      agentIndicator.className = 'agent-indicator ready';
      agentIndicatorLabel.textContent = `${state.spaces.length} ${state.spaces.length === 1 ? 'Space activo' : 'Spaces activos'}`;
    }
  }

  if (urlInput) {
    const nextUrl = currentTab?.url || (hasSpaces ? 'about:blank' : '');
    if (document.activeElement !== urlInput) {
      urlInput.value = nextUrl;
    }
    urlInput.title = nextUrl;
    urlInput.disabled = !currentTab;
  }

  if (reloadButton) {
    reloadButton.disabled = !currentTab;
    reloadButton.classList.toggle('is-loading', Boolean(currentTab?.loading));
  }
}

async function triggerReload() {
  const space = activeSpace();
  const tab = activeTab();
  if (!space || !tab) return;
  reloadButton?.classList.add('is-loading');
  try {
    await window.browser.reload(space.id, tab.id);
  } catch (err) {
    console.error('Error recargando pestaña:', err);
  } finally {
    window.setTimeout(() => {
      if (!activeTab()?.loading) {
        reloadButton?.classList.remove('is-loading');
      }
    }, 350);
  }
}

if (reloadButton) {
  reloadButton.addEventListener('click', () => {
    void triggerReload();
  });
}

if (urlInput) {
  let selectOnNextMouseUp = false;
  urlInput.addEventListener('focus', () => {
    urlInput.select();
    selectOnNextMouseUp = true;
  });
  urlInput.addEventListener('mouseup', (event) => {
    if (selectOnNextMouseUp) {
      event.preventDefault();
      selectOnNextMouseUp = false;
    }
  });
  urlInput.addEventListener('keydown', (event) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      urlInput.value = activeTab()?.url || '';
      urlForm?.classList.remove('is-error');
      urlInput.blur();
    }
  });
}

if (urlForm && urlInput) {
  urlForm.addEventListener('submit', async (event) => {
    event.preventDefault();
    const space = activeSpace();
    const tab = activeTab();
    const raw = urlInput.value.trim();
    if (!space || !tab || !raw) return;
    urlForm.classList.remove('is-error');
    urlInput.blur();
    try {
      await window.browser.navigate(space.id, tab.id, raw);
    } catch (err) {
      console.error('Error navegando desde la barra de URL:', err);
      urlForm.classList.add('is-error');
      window.setTimeout(() => urlForm.classList.remove('is-error'), 1500);
    }
  });
}

window.addEventListener('keydown', (event) => {
  if (((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'r') || event.key === 'F5') {
    event.preventDefault();
    void triggerReload();
  } else if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'l') {
    if (urlInput && !urlInput.disabled) {
      event.preventDefault();
      urlInput.focus();
      urlInput.select();
    }
  }
});

window.browser.onState((nextState) => {
  state = nextState;
  render();
  if (historyModal && !historyModal.hidden) {
    void refreshHistory();
  }
});

const [initialState, initialApiInfo] = await Promise.all([
  window.browser.getState(),
  window.browser.getApiInfo()
]);
void window.browser.setModalOpen?.(false);
state = initialState;
if (apiStatus && initialApiInfo) {
  apiStatus.title = `Servidor local en 127.0.0.1:${initialApiInfo.port}`;
}
render();
window.__openBrowserUiReady = true;

// ── Configuración del agente (MCP + Skill) ────────────────────────────────────
const settingsButton = document.querySelector('#settings');
const settingsModal = document.querySelector('#settings-modal');
const settingsTabs = document.querySelectorAll('.settings-tab');
const settingsPanes = document.querySelectorAll('.settings-pane');
const mcpConfigElement = document.querySelector('#mcp-config');
const skillTextElement = document.querySelector('#skill-text');
const apiHintElement = document.querySelector('#api-hint');
const copyConfigButton = document.querySelector('#copy-config');
const copySkillButton = document.querySelector('#copy-skill');

let skillTextPromise = null;

function buildMcpConfig(apiInfo) {
  if (!apiInfo) {
    mcpConfigElement.textContent = 'La API local no está disponible en este momento.';
    if (apiHintElement) apiHintElement.textContent = '';
    return null;
  }
  const config = {
    mcpServers: {
      'feather-open-browser': {
        type: 'http',
        url: `http://127.0.0.1:${apiInfo.port}/mcp`,
        headers: { Authorization: `Bearer ${apiInfo.token}` }
      }
    }
  };
  const text = JSON.stringify(config, null, 2);
  mcpConfigElement.textContent = text;
  if (apiHintElement) apiHintElement.textContent = `http://127.0.0.1:${apiInfo.port}/mcp`;
  return text;
}

function selectSettingsTab(name) {
  for (const tab of settingsTabs) {
    const active = tab.dataset.settingsTab === name;
    tab.classList.toggle('active', active);
    tab.setAttribute('aria-selected', String(active));
  }
  for (const pane of settingsPanes) {
    pane.hidden = pane.dataset.settingsPane !== name;
  }
}

function setOverlayOpenState(isOpen) {
  document.documentElement.classList.toggle('has-modal-open', isOpen);
  document.body.classList.toggle('has-modal-open', isOpen);
  void window.browser.setModalOpen?.(isOpen);
}

function openSettings() {
  if (!settingsModal) return;
  closeHistory();
  settingsModal.hidden = false;
  setOverlayOpenState(true);
  if (mcpConfigElement && !mcpConfigElement.textContent) {
    buildMcpConfig(initialApiInfo);
  }
  if (skillTextElement && !skillTextElement.textContent) {
    loadSkillText();
  }
  const closeButton = settingsModal.querySelector('.settings-close');
  if (closeButton) closeButton.focus();
}

function loadSkillText() {
  if (!skillTextElement || skillTextPromise) return;
  skillTextPromise = window.browser.getSkillText();
  skillTextPromise
    .then((text) => {
      skillTextElement.textContent = text;
    })
    .catch(() => {
      skillTextElement.textContent = 'No se pudo cargar el texto de la skill.';
      skillTextPromise = null;
    });
}

function closeSettings() {
  if (settingsModal && !settingsModal.hidden) {
    settingsModal.hidden = true;
    if (!historyModal || historyModal.hidden) {
      setOverlayOpenState(false);
    }
  }
}

// ── Historial de acciones ─────────────────────────────────────────────────────
const historyButton = document.querySelector('#history');
const historyModal = document.querySelector('#history-modal');
const historySessionsEl = document.querySelector('#history-sessions');
const historyDetailTitle = document.querySelector('#history-detail-title');
const historyDetailUrl = document.querySelector('#history-detail-url');
const historyActionsList = document.querySelector('#history-actions-list');
const historyScreenshotsEl = document.querySelector('#history-screenshots');
const historyScreenshotsGrid = document.querySelector('#history-screenshots-grid');
const copyHistoryButton = document.querySelector('#copy-history-actions');
const historyLightbox = document.querySelector('#history-lightbox');
const historyLightboxStage = document.querySelector('#history-lightbox-stage');
const historyLightboxImg = document.querySelector('#history-lightbox-img');
const historyLightboxCaption = document.querySelector('#history-lightbox-caption');
const historyLightboxClose = document.querySelector('#history-lightbox-close');
const historyCopyImage = document.querySelector('#history-copy-image');
const historyDownloadImage = document.querySelector('#history-download-image');
const historyZoomOut = document.querySelector('#history-zoom-out');
const historyZoomReset = document.querySelector('#history-zoom-reset');
const historyZoomIn = document.querySelector('#history-zoom-in');

let lightboxZoom = null; // null = fit to modal
let currentLightboxShot = null;
let spacePanKey = false;
let suppressNextImgClick = false;

function buildHistoryShotFilename(shot) {
  const session = historySessions.find((s) => s.id === selectedHistoryId);
  const rawName = (session?.name || 'captura').toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '').slice(0, 32) || 'captura';
  const ext = shot?.screenshotDataUrl?.startsWith('data:image/jpeg') ? 'jpg' : 'png';
  return `${rawName}-paso-${shot?.seq || 1}.${ext}`;
}

async function dataUrlToPngBlob(dataUrl) {
  const img = new Image();
  img.decoding = 'async';
  const loaded = new Promise((resolve, reject) => {
    img.onload = resolve;
    img.onerror = () => reject(new Error('No se pudo cargar la imagen.'));
  });
  img.src = dataUrl;
  await loaded;
  const canvas = document.createElement('canvas');
  canvas.width = img.naturalWidth || img.width || 1;
  canvas.height = img.naturalHeight || img.height || 1;
  const ctx = canvas.getContext('2d');
  ctx.drawImage(img, 0, 0);
  const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'));
  if (!blob) throw new Error('No se pudo convertir la imagen a PNG.');
  return blob;
}

async function copyHistoryShotImage(shot, button, isIconOnly = false) {
  if (!shot?.screenshotDataUrl) return;
  const prevText = !isIconOnly && button ? button.textContent : '';
  try {
    if (!navigator.clipboard?.write || typeof ClipboardItem === 'undefined') {
      throw new Error('Clipboard de imágenes no disponible.');
    }
    // Chromium/WebView2 clipboard image write requires image/png (converts JPEG captures cleanly)
    const pngBlob = await dataUrlToPngBlob(shot.screenshotDataUrl);
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': pngBlob })]);
    if (button) {
      if (isIconOnly) {
        button.classList.add('is-done');
        button.replaceChildren(icon('check'));
        window.setTimeout(() => {
          button.classList.remove('is-done');
          button.replaceChildren(icon('copy'));
        }, 1500);
      } else {
        button.textContent = 'Imagen copiada ✓';
        window.setTimeout(() => { button.textContent = prevText; }, 1600);
      }
    }
  } catch (err) {
    console.error('Error copiando imagen:', err);
    if (button && !isIconOnly) {
      button.textContent = 'Error al copiar';
      window.setTimeout(() => { button.textContent = prevText; }, 1800);
    }
  }
}

async function downloadHistoryShotImage(shot, button, isIconOnly = false) {
  if (!shot?.screenshotDataUrl) return;
  const filename = buildHistoryShotFilename(shot);
  const prevText = !isIconOnly && button ? button.textContent : '';
  try {
    if (window.browser?.saveHistoryImage) {
      const savedPath = await window.browser.saveHistoryImage(shot.screenshotDataUrl, filename);
      if (button) {
        button.title = `Guardada en: ${savedPath}`;
        if (isIconOnly) {
          button.classList.add('is-done');
          button.replaceChildren(icon('check'));
          window.setTimeout(() => {
            button.classList.remove('is-done');
            button.replaceChildren(icon('download'));
          }, 1600);
        } else {
          button.textContent = 'Descargada ✓';
          window.setTimeout(() => { button.textContent = prevText; }, 1800);
        }
      }
      return;
    }
    const link = document.createElement('a');
    link.href = shot.screenshotDataUrl;
    link.download = filename;
    document.body.append(link);
    link.click();
    link.remove();
  } catch (err) {
    console.error('Error descargando imagen:', err);
    if (button && !isIconOnly) {
      button.textContent = 'Error al descargar';
      window.setTimeout(() => { button.textContent = prevText; }, 1800);
    }
  }
}

function applyLightboxZoom() {
  if (!historyLightboxImg || !historyLightboxStage) return;
  if (lightboxZoom === null) {
    historyLightboxStage.classList.remove('is-zoomed');
    historyLightboxImg.style.width = '';
    if (historyZoomReset) historyZoomReset.textContent = 'Ajustar';
    return;
  }
  const baseWidth = historyLightboxImg.naturalWidth || historyLightboxImg.clientWidth || 800;
  historyLightboxStage.classList.add('is-zoomed');
  historyLightboxImg.style.width = `${Math.round(baseWidth * lightboxZoom)}px`;
  if (historyZoomReset) historyZoomReset.textContent = `${Math.round(lightboxZoom * 100)}%`;
}

function stepLightboxZoom(delta) {
  const current = lightboxZoom ?? 1;
  const next = Math.max(0.5, Math.min(4, Math.round((current + delta) * 100) / 100));
  lightboxZoom = next;
  applyLightboxZoom();
}

function openHistoryLightbox(shot) {
  if (!historyLightbox || !historyLightboxImg || !shot?.screenshotDataUrl) return;
  currentLightboxShot = shot;
  lightboxZoom = null;
  historyLightboxImg.src = shot.screenshotDataUrl;
  applyLightboxZoom();
  if (historyLightboxCaption) {
    historyLightboxCaption.textContent = `Captura #${shot.seq}${shot.url ? ` · ${shot.url}` : ''}`;
  }
  historyLightbox.hidden = false;
  historyLightboxClose?.focus();
}

function closeHistoryLightbox() {
  currentLightboxShot = null;
  lightboxZoom = null;
  spacePanKey = false;
  suppressNextImgClick = false;
  if (historyLightbox) historyLightbox.hidden = true;
  if (historyLightboxImg) {
    historyLightboxImg.removeAttribute('src');
    historyLightboxImg.style.width = '';
  }
  historyLightboxStage?.classList.remove('is-zoomed', 'is-space-pan', 'is-panning');
}

let historySessions = [];
let selectedHistoryId = null;

function formatActionSummary(action) {
  const parts = [];
  if (action.url) parts.push(`url=${action.url}`);
  if (action.selector) parts.push(`selector=${action.selector}`);
  if (action.text) parts.push(`text="${action.text}"`);
  if (action.ref) parts.push(`ref=${action.ref}`);
  if (typeof action.x === 'number' && typeof action.y === 'number') parts.push(`pos=(${action.x}, ${action.y})`);
  if (action.value !== undefined) parts.push(`value="${action.value}"`);
  if (action.key) parts.push(`key=${action.key}`);
  if (action.until) parts.push(`until=${action.until}`);
  if (typeof action.ms === 'number') parts.push(`ms=${action.ms}`);
  if (!action.ok && action.error) parts.push(`error="${action.error}"`);
  return parts.join(' · ') || '—';
}

function buildCopyableActionsJson(session) {
  if (!session) return '';
  const cleanActions = (session.actions || [])
    .filter((act) => act.type !== 'screenshot')
    .map((act) => {
      const entry = { type: act.type };
      for (const field of ['url', 'ref', 'selector', 'text', 'x', 'y', 'value', 'key', 'until', 'ms']) {
        if (act[field] !== undefined && act[field] !== null) {
          entry[field] = act[field];
        }
      }
      if (act.ok === false && act.error) {
        entry.error = act.error;
      }
      return entry;
    });
  return JSON.stringify(cleanActions, null, 2);
}

function renderHistoryDetail(session) {
  historyActionsList.textContent = '';
  historyScreenshotsGrid.textContent = '';
  if (!session) {
    historyDetailTitle.textContent = 'Sin sesiones registradas';
    historyDetailUrl.textContent = '';
    copyHistoryButton.disabled = true;
    historyScreenshotsEl.hidden = true;
    return;
  }

  historyDetailTitle.textContent = session.name || 'Sesión';
  historyDetailUrl.textContent = session.lastUrl || session.initialUrl || '';
  const actions = session.actions || [];
  const copyableCount = actions.filter((a) => a.type !== 'screenshot').length;
  copyHistoryButton.disabled = copyableCount === 0;

  if (actions.length === 0) {
    const empty = document.createElement('div');
    empty.className = 'history-empty';
    empty.textContent = 'Esta sesión aún no tiene acciones registradas.';
    historyActionsList.append(empty);
  } else {
    for (const action of actions) {
      const row = document.createElement('div');
      row.className = 'history-action-row';
      const seq = document.createElement('span');
      seq.className = 'history-action-seq';
      seq.textContent = `#${action.seq}`;
      const badge = document.createElement('span');
      badge.className = `history-action-type${action.ok === false ? ' is-error' : ''}`;
      badge.textContent = action.type;
      const desc = document.createElement('span');
      desc.className = 'history-action-desc';
      desc.textContent = formatActionSummary(action);
      row.append(seq, badge, desc);
      historyActionsList.append(row);
    }
  }

  const shots = actions.filter((a) => a.type === 'screenshot' && a.screenshotDataUrl);
  if (shots.length > 0) {
    historyScreenshotsEl.hidden = false;
    for (const shot of shots) {
      const card = document.createElement('div');
      card.className = 'history-shot-card';

      const preview = document.createElement('button');
      preview.type = 'button';
      preview.className = 'history-shot-preview';
      preview.title = 'Ver captura ampliada';
      const img = document.createElement('img');
      img.src = shot.screenshotDataUrl;
      img.alt = `Captura #${shot.seq}`;
      const cap = document.createElement('div');
      cap.className = 'history-shot-cap';
      cap.textContent = `#${shot.seq} · ${shot.url || ''}`;
      preview.append(img, cap);
      preview.addEventListener('click', () => openHistoryLightbox(shot));

      const shotActions = document.createElement('div');
      shotActions.className = 'history-shot-actions';

      const copyBtn = document.createElement('button');
      copyBtn.type = 'button';
      copyBtn.className = 'history-shot-action';
      copyBtn.title = 'Copiar imagen al portapapeles';
      copyBtn.setAttribute('aria-label', `Copiar captura #${shot.seq}`);
      copyBtn.append(icon('copy'));
      copyBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        void copyHistoryShotImage(shot, copyBtn, true);
      });

      const dlBtn = document.createElement('button');
      dlBtn.type = 'button';
      dlBtn.className = 'history-shot-action';
      dlBtn.title = 'Descargar imagen en Descargas';
      dlBtn.setAttribute('aria-label', `Descargar captura #${shot.seq}`);
      dlBtn.append(icon('download'));
      dlBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        void downloadHistoryShotImage(shot, dlBtn, true);
      });

      shotActions.append(copyBtn, dlBtn);
      card.append(shotActions, preview);
      historyScreenshotsGrid.append(card);
    }
  } else {
    historyScreenshotsEl.hidden = true;
  }
}

function renderHistorySessions() {
  historySessionsEl.textContent = '';
  if (!historySessions.length) {
    const empty = document.createElement('div');
    empty.className = 'history-empty';
    empty.textContent = 'Todavía no hay sesiones en el historial.';
    historySessionsEl.append(empty);
    renderHistoryDetail(null);
    return;
  }

  if (!selectedHistoryId || !historySessions.some((s) => s.id === selectedHistoryId)) {
    selectedHistoryId = historySessions[0].id;
  }

  for (const session of historySessions) {
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.className = `history-session-item${session.id === selectedHistoryId ? ' active' : ''}`;
    const nameEl = document.createElement('span');
    nameEl.className = 'history-session-name';
    nameEl.textContent = session.name || 'Sesión';
    const metaEl = document.createElement('span');
    metaEl.className = 'history-session-meta';
    const count = (session.actions || []).length;
    const when = session.updatedAt ? new Date(session.updatedAt).toLocaleTimeString() : '';
    metaEl.textContent = `${count} acc. · ${when}`;
    btn.append(nameEl, metaEl);
    btn.addEventListener('click', () => {
      selectedHistoryId = session.id;
      renderHistorySessions();
    });
    historySessionsEl.append(btn);
  }

  const active = historySessions.find((s) => s.id === selectedHistoryId) || historySessions[0];
  renderHistoryDetail(active);
}

async function refreshHistory() {
  if (!historyModal || historyModal.hidden) return;
  try {
    historySessions = (await window.browser.getActionHistory?.()) || [];
  } catch {
    historySessions = [];
  }
  renderHistorySessions();
}

async function openHistory() {
  if (!historyModal) return;
  if (!historyModal.hidden) {
    closeHistory();
    return;
  }
  closeSettings();
  historyModal.hidden = false;
  setOverlayOpenState(true);
  await refreshHistory();
  const closeButton = historyModal.querySelector('[data-history-close]');
  if (closeButton) closeButton.focus();
}

function closeHistory() {
  closeHistoryLightbox();
  if (historyModal && !historyModal.hidden) {
    historyModal.hidden = true;
    if (!settingsModal || settingsModal.hidden) {
      setOverlayOpenState(false);
    }
  }
}

if (historyButton) {
  historyButton.addEventListener('click', () => { void openHistory(); });
}
for (const element of historyModal?.querySelectorAll('[data-history-close]') || []) {
  element.addEventListener('click', closeHistory);
}
if (copyHistoryButton) {
  copyHistoryButton.addEventListener('click', () => {
    const active = historySessions.find((s) => s.id === selectedHistoryId);
    const jsonText = buildCopyableActionsJson(active);
    void copyText(copyHistoryButton, jsonText, 'Copiar acciones');
  });
}

async function copyText(button, text, originalLabel) {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
  } catch {
    const helper = document.createElement('textarea');
    helper.value = text;
    helper.style.position = 'fixed';
    helper.style.opacity = '0';
    document.body.append(helper);
    helper.select();
    document.execCommand('copy');
    helper.remove();
  }
  button.textContent = '¡Copiado!';
  button.classList.add('copied');
  setTimeout(() => {
    button.textContent = originalLabel;
    button.classList.remove('copied');
  }, 1600);
}

if (settingsButton) {
  settingsButton.addEventListener('click', openSettings);
}
for (const tab of settingsTabs) {
  tab.addEventListener('click', () => selectSettingsTab(tab.dataset.settingsTab));
}
if (copyConfigButton) {
  copyConfigButton.addEventListener('click', () => {
    void copyText(copyConfigButton, mcpConfigElement?.textContent, 'Copiar JSON');
  });
}
if (copySkillButton) {
  copySkillButton.addEventListener('click', async () => {
    if (!skillTextElement.textContent) {
      loadSkillText();
      await skillTextPromise;
    }
    void copyText(copySkillButton, skillTextElement.textContent, 'Copiar skill');
  });
}
for (const element of settingsModal?.querySelectorAll('[data-settings-close]') || []) {
  element.addEventListener('click', closeSettings);
}
if (historyLightboxClose) {
  historyLightboxClose.addEventListener('click', closeHistoryLightbox);
}
if (historyCopyImage) {
  historyCopyImage.addEventListener('click', () => {
    if (currentLightboxShot) void copyHistoryShotImage(currentLightboxShot, historyCopyImage, false);
  });
}
if (historyDownloadImage) {
  historyDownloadImage.addEventListener('click', () => {
    if (currentLightboxShot) void downloadHistoryShotImage(currentLightboxShot, historyDownloadImage, false);
  });
}
if (historyZoomIn) {
  historyZoomIn.addEventListener('click', () => stepLightboxZoom(0.25));
}
if (historyZoomOut) {
  historyZoomOut.addEventListener('click', () => stepLightboxZoom(-0.25));
}
if (historyZoomReset) {
  historyZoomReset.addEventListener('click', () => {
    lightboxZoom = null;
    applyLightboxZoom();
  });
}
if (historyLightboxImg) {
  historyLightboxImg.draggable = false;
  historyLightboxImg.addEventListener('click', () => {
    if (suppressNextImgClick) {
      suppressNextImgClick = false;
      return;
    }
    if (spacePanKey) return;
    lightboxZoom = lightboxZoom === null ? 1.75 : null;
    applyLightboxZoom();
  });
}
if (historyLightboxStage) {
  let panActive = false;
  let panMoved = false;
  let panStartX = 0;
  let panStartY = 0;
  let scrollStartX = 0;
  let scrollStartY = 0;

  historyLightboxStage.addEventListener('mousedown', (event) => {
    if (lightboxZoom === null || (!spacePanKey && event.button !== 1)) return;
    if (event.button !== 0 && event.button !== 1) return;
    event.preventDefault();
    panActive = true;
    panMoved = false;
    panStartX = event.clientX;
    panStartY = event.clientY;
    scrollStartX = historyLightboxStage.scrollLeft;
    scrollStartY = historyLightboxStage.scrollTop;
    historyLightboxStage.classList.add('is-panning');
  });

  window.addEventListener('mousemove', (event) => {
    if (!panActive) return;
    const dx = event.clientX - panStartX;
    const dy = event.clientY - panStartY;
    if (Math.abs(dx) > 3 || Math.abs(dy) > 3) panMoved = true;
    historyLightboxStage.scrollLeft = scrollStartX - dx;
    historyLightboxStage.scrollTop = scrollStartY - dy;
  });

  window.addEventListener('mouseup', () => {
    if (!panActive) return;
    if (panMoved) suppressNextImgClick = true;
    panActive = false;
    historyLightboxStage.classList.remove('is-panning');
  });

  historyLightboxStage.addEventListener('wheel', (event) => {
    if (!event.ctrlKey && !event.metaKey) return;
    event.preventDefault();
    stepLightboxZoom(event.deltaY < 0 ? 0.25 : -0.25);
  }, { passive: false });
}
window.addEventListener('keydown', (event) => {
  if (event.code === 'Space' && historyLightbox && !historyLightbox.hidden && lightboxZoom !== null) {
    event.preventDefault();
    if (!spacePanKey) {
      spacePanKey = true;
      historyLightboxStage?.classList.add('is-space-pan');
    }
  }
});
window.addEventListener('keyup', (event) => {
  if (event.code === 'Space' && spacePanKey) {
    spacePanKey = false;
    historyLightboxStage?.classList.remove('is-space-pan');
  }
});
if (viewWebButton) {
  viewWebButton.addEventListener('click', () => {
    const space = activeSpace();
    if (space) void window.browser.setViewportMode?.(space.id, false);
  });
}
if (viewMobileButton) {
  viewMobileButton.addEventListener('click', () => {
    const space = activeSpace();
    if (space) void window.browser.setViewportMode?.(space.id, true);
  });
}
window.addEventListener('resize', () => {
  if (state) renderResponsiveDevice(activeSpace(), Boolean(state.spaces.length > 0 && activeSpace()));
});
window.addEventListener('blur', () => {
  if (spacePanKey) {
    spacePanKey = false;
    historyLightboxStage?.classList.remove('is-space-pan', 'is-panning');
  }
});
window.addEventListener('keydown', (event) => {
  if (tutorialOverlay && !tutorialOverlay.hidden) {
    if (event.key === 'Escape') {
      event.preventDefault();
      closeTutorial();
      return;
    }
    if (event.key === 'ArrowRight' || event.key === 'Enter') {
      event.preventDefault();
      nextTutorialStep();
      return;
    }
    if (event.key === 'ArrowLeft') {
      event.preventDefault();
      prevTutorialStep();
      return;
    }
  }
  if (event.key === 'Escape') {
    if (historyLightbox && !historyLightbox.hidden) {
      closeHistoryLightbox();
      return;
    }
    if (settingsModal && !settingsModal.hidden) closeSettings();
    if (historyModal && !historyModal.hidden) closeHistory();
  }
});

/* Controles de ventana (la ventana no tiene decoraciones nativas) */
function currentWindow() {
  const tauriWindow = window.__TAURI__?.window;
  return tauriWindow?.getCurrentWindow?.() ?? tauriWindow?.getCurrent?.();
}
const isMac = /Mac|iPod|iPhone|iPad/.test(navigator.platform);
const isWindows = /Win/i.test(navigator.platform) || /Windows/i.test(navigator.userAgent);
if (isMac) {
  document.body.classList.add('is-macos');
}
const pipToggleButton = document.querySelector('#pip-toggle');
if (pipToggleButton) {
  pipToggleButton.hidden = !isWindows;
  pipToggleButton.addEventListener('click', () => {
    void window.browser.togglePipWindow?.();
  });
}
const winMinimize = document.querySelector('#win-minimize');
const winMaximize = document.querySelector('#win-maximize');
const winClose = document.querySelector('#win-close');
if (winMinimize) {
  winMinimize.addEventListener('click', () => { void currentWindow()?.minimize(); });
}
if (winMaximize) {
  winMaximize.addEventListener('click', async (event) => {
    const win = currentWindow();
    if (!win) return;
    // En macOS, el botón verde entra a pantalla completa (estándar de macOS),
    // o maximiza la ventana si se pulsa con la tecla Option (Alt), igual que las apps nativas.
    if (isMac && !event.altKey) {
      try {
        const isFull = await win.isFullscreen();
        await win.setFullscreen(!isFull);
      } catch {
        void win.toggleMaximize();
      }
    } else {
      void win.toggleMaximize();
    }
  });
}
if (winClose) {
  winClose.addEventListener('click', () => { void currentWindow()?.close(); });
}

// ── Tutorial guiado paso a paso ───────────────────────────────────────────────
const tutorialTrigger = document.querySelector('#tutorial-trigger');
const tutorialOverlay = document.querySelector('#tutorial-overlay');
const tutorialBackdrop = document.querySelector('#tutorial-backdrop');
const tutorialSpotlight = document.querySelector('#tutorial-spotlight');
const tutorialPopover = document.querySelector('#tutorial-popover');
const tutorialArrow = document.querySelector('#tutorial-arrow');
const tutorialStepBadge = document.querySelector('#tutorial-step-badge');
const tutorialTitle = document.querySelector('#tutorial-title');
const tutorialDesc = document.querySelector('#tutorial-desc');
const tutorialSkip = document.querySelector('#tutorial-skip');
const tutorialPrev = document.querySelector('#tutorial-prev');
const tutorialNext = document.querySelector('#tutorial-next');

const TUTORIAL_STORAGE_KEY = 'fob_tutorial_seen';
let tutorialSteps = [];
let tutorialIndex = 0;

function collectTutorialSteps() {
  const rawSteps = [
    {
      selector: state.spaces.length > 0 ? '#spaces' : '.brand',
      title: 'Spaces aislados del agente',
      desc: 'Cada vez que una IA abre una web, crea un Space temporal y aislado con sus propias cookies y pestañas, sin tocar tu navegador personal.',
    },
    {
      selector: '#agent-indicator',
      title: 'Estado en tiempo real',
      desc: 'Muestra si FOB está en espera, si un agente está trabajando (bloqueando la página con su logo) o si requiere tu intervención.',
    },
    {
      selector: '#api-status',
      title: 'Servidor MCP y API local',
      desc: 'Indica que el servidor local autenticado está activo y listo para recibir comandos desde Claude, Antigravity, Codex, OpenCode o Kiro.',
    },
    {
      selector: '#pip-toggle',
      title: 'Mini ventana flotante (PiP)',
      desc: 'Abre un minireproductor siempre visible encima de tus otras apps para seguir viendo al agente trabajar en tiempo real.',
    },
    {
      selector: '#history',
      title: 'Historial y capturas',
      desc: 'Consulta los últimos pasos ejecutados por el agente, inspecciona sus capturas de pantalla y cópialos como código de prueba.',
    },
    {
      selector: '#settings',
      title: 'Configuración MCP y Skill',
      desc: 'Aquí obtienes el JSON de conexión MCP (puerto y token) y el archivo SKILL.md para conectar cualquier agente compatible.',
    },
    {
      selector: '#viewport-toggle',
      title: 'Vista Web / Móvil',
      desc: 'Cuando un agente simula un teléfono o tablet, puedes alternar entre la vista móvil con marco y la vista de escritorio.',
    },
    {
      selector: '#reload',
      title: 'Recargar vista activa',
      desc: 'Refresca manualmente la pestaña del Space activo cuando necesites reiniciar el estado de la página.',
    },
    {
      selector: '#tutorial-trigger',
      title: 'Guía siempre disponible',
      desc: 'Puedes volver a abrir este recorrido paso a paso en cualquier momento haciendo clic en este botón.',
    },
  ];

  return rawSteps.filter((step) => {
    const el = document.querySelector(step.selector);
    if (!el || el.hidden || el.closest('[hidden]')) return false;
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  });
}

function positionTutorialStep() {
  if (!tutorialOverlay || tutorialOverlay.hidden) return;
  const step = tutorialSteps[tutorialIndex];
  const target = step ? document.querySelector(step.selector) : null;
  if (!target || !tutorialSpotlight || !tutorialPopover || !tutorialArrow) return;

  const rect = target.getBoundingClientRect();
  const pad = 5;
  tutorialSpotlight.style.top = `${Math.max(4, rect.top - pad)}px`;
  tutorialSpotlight.style.left = `${Math.max(4, rect.left - pad)}px`;
  tutorialSpotlight.style.width = `${rect.width + pad * 2}px`;
  tutorialSpotlight.style.height = `${rect.height + pad * 2}px`;

  const popRect = tutorialPopover.getBoundingClientRect();
  const popW = popRect.width || 310;
  const targetCenterX = rect.left + rect.width / 2;
  const left = Math.max(12, Math.min(window.innerWidth - popW - 12, targetCenterX - popW / 2));
  const top = Math.min(window.innerHeight - (popRect.height || 180) - 12, rect.bottom + 14);

  tutorialPopover.style.left = `${left}px`;
  tutorialPopover.style.top = `${top}px`;

  const arrowLeft = Math.max(16, Math.min(popW - 26, targetCenterX - left - 6));
  tutorialArrow.style.left = `${arrowLeft}px`;
}

function renderTutorialStep() {
  const step = tutorialSteps[tutorialIndex];
  if (!step) {
    closeTutorial();
    return;
  }
  if (tutorialStepBadge) tutorialStepBadge.textContent = `Paso ${tutorialIndex + 1} de ${tutorialSteps.length}`;
  if (tutorialTitle) tutorialTitle.textContent = step.title;
  if (tutorialDesc) tutorialDesc.textContent = step.desc;
  if (tutorialPrev) tutorialPrev.disabled = tutorialIndex === 0;
  if (tutorialNext) {
    tutorialNext.textContent = tutorialIndex === tutorialSteps.length - 1 ? 'Finalizar ✓' : 'Siguiente →';
  }
  requestAnimationFrame(positionTutorialStep);
}

function startTutorial() {
  if (!tutorialOverlay) return;
  closeSettings();
  closeHistory();
  tutorialSteps = collectTutorialSteps();
  if (tutorialSteps.length === 0) return;
  tutorialIndex = 0;
  tutorialOverlay.hidden = false;
  setOverlayOpenState(true);
  renderTutorialStep();
}

function closeTutorial() {
  if (!tutorialOverlay || tutorialOverlay.hidden) return;
  tutorialOverlay.hidden = true;
  try { localStorage.setItem(TUTORIAL_STORAGE_KEY, '1'); } catch {}
  if ((!settingsModal || settingsModal.hidden) && (!historyModal || historyModal.hidden)) {
    setOverlayOpenState(false);
  }
}

function nextTutorialStep() {
  if (tutorialIndex < tutorialSteps.length - 1) {
    tutorialIndex += 1;
    renderTutorialStep();
  } else {
    closeTutorial();
  }
}

function prevTutorialStep() {
  if (tutorialIndex > 0) {
    tutorialIndex -= 1;
    renderTutorialStep();
  }
}

tutorialTrigger?.addEventListener('click', startTutorial);
tutorialSkip?.addEventListener('click', closeTutorial);
tutorialBackdrop?.addEventListener('click', closeTutorial);
tutorialNext?.addEventListener('click', nextTutorialStep);
tutorialPrev?.addEventListener('click', prevTutorialStep);
window.addEventListener('resize', () => {
  if (tutorialOverlay && !tutorialOverlay.hidden) positionTutorialStep();
});

try {
  if (!localStorage.getItem(TUTORIAL_STORAGE_KEY)) {
    setTimeout(() => {
      if (!settingsModal?.hidden || !historyModal?.hidden) return;
      startTutorial();
    }, 550);
  }
} catch {}
