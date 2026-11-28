const spacesElement = document.querySelector('#spaces');
const tabsElement = document.querySelector('#tabs');
const tabsBar = document.querySelector('#tabs-bar');
const urlText = document.querySelector('#url-text');
const apiStatus = document.querySelector('#api-status');
const agentIndicator = document.querySelector('#agent-indicator');
const agentIndicatorLabel = document.querySelector('#agent-indicator-label');
const standbyView = document.querySelector('#standby-view');
const reloadButton = document.querySelector('#reload');

let state = null;

const iconShapes = {
  page: [['path', { d: 'M5 2.75h7l4 4v10.5H5z' }], ['path', { d: 'M12 2.75v4h4M8 11h5M8 14h5' }]],
  close: [['path', { d: 'm5 5 10 10M15 5 5 15' }]]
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

    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'tab-close';
    close.setAttribute('aria-label', 'Cerrar pestaña');
    close.append(icon('close'));
    close.addEventListener('click', () => { void window.browser.closeTab(space.id, tab.id); });

    item.append(select, close);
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

  if (urlText) {
    urlText.textContent = currentTab?.url || (hasSpaces ? 'about:blank' : '');
    urlText.title = currentTab?.url || '';
  }

  if (reloadButton) {
    reloadButton.disabled = !currentTab;
  }
}

if (reloadButton) {
  reloadButton.addEventListener('click', () => {
    const space = activeSpace();
    const tab = activeTab();
    if (space && tab) void window.browser.reload(space.id, tab.id);
  });
}

window.addEventListener('keydown', (event) => {
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'r') {
    event.preventDefault();
    const space = activeSpace();
    const tab = activeTab();
    if (space && tab) void window.browser.reload(space.id, tab.id);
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
const historyZoomOut = document.querySelector('#history-zoom-out');
const historyZoomReset = document.querySelector('#history-zoom-reset');
const historyZoomIn = document.querySelector('#history-zoom-in');

let lightboxZoom = null; // null = fit to modal
let spacePanKey = false;
let suppressNextImgClick = false;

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
      const card = document.createElement('button');
      card.type = 'button';
      card.className = 'history-shot-card';
      card.title = 'Ver captura ampliada';
      const img = document.createElement('img');
      img.src = shot.screenshotDataUrl;
      img.alt = `Captura #${shot.seq}`;
      const cap = document.createElement('div');
      cap.className = 'history-shot-cap';
      cap.textContent = `#${shot.seq} · ${shot.url || ''}`;
      card.append(img, cap);
      card.addEventListener('click', () => openHistoryLightbox(shot));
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
