use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, WebviewBuilder, WebviewUrl};
use tokio::sync::Mutex;
use url::Url;
use uuid::Uuid;

use crate::state::{
  BrowserState, ExtractOptions, GetHtmlOptions, NavigationStatus, SnapshotOptions, SpaceState,
  TabState,
};

pub const TOOLBAR_HEIGHT: f64 = 76.0;

pub const INIT_DIAGNOSTICS_SCRIPT: &str = r#"
(function() {
  if (window.__openBrowserDiagnosticsInstalled) return;
  window.__openBrowserDiagnosticsInstalled = true;

  const diag = window.__openBrowserDiag = window.__openBrowserDiag || {
    consoleLogs: [],
    networkRequests: [],
    inFlightRequests: 0,
    htmxInFlight: 0,
    lastNetworkActivityAt: Date.now(),
    mutationCount: 0,
    lastMutationAt: Date.now(),
    nextReqId: 1
  };

  const pushLog = (level, args) => {
    try {
      const msg = Array.from(args).map((a) => {
        if (typeof a === 'string') return a;
        if (a instanceof Error) return a.stack || a.message || String(a);
        try { return JSON.stringify(a); } catch (_) { return String(a); }
      }).join(' ');
      diag.consoleLogs.push({
        level,
        message: msg.slice(0, 2000),
        timestamp: Date.now()
      });
      if (diag.consoleLogs.length > 200) diag.consoleLogs.shift();
    } catch (_) {}
  };

  ['log', 'info', 'warn', 'error'].forEach((fn) => {
    const orig = console[fn];
    if (typeof orig === 'function') {
      console[fn] = function() {
        pushLog(fn === 'warn' ? 'warning' : fn, arguments);
        return orig.apply(this, arguments);
      };
    }
  });

  window.addEventListener('error', (e) => {
    pushLog('error', [e.message || 'Runtime Error', e.filename || '', e.lineno || '']);
  });

  window.addEventListener('unhandledrejection', (e) => {
    pushLog('error', ['UnhandledRejection:', e.reason]);
  });

  window.addEventListener('beforeunload', () => {
    try {
      window.__openBrowserUnloading = Date.now();
    } catch (_) {}
  });

  const recordRequestStart = (method, url, resourceType) => {
    const entry = {
      id: diag.nextReqId++,
      method: String(method || 'GET').toUpperCase(),
      url: String(url || ''),
      resourceType: resourceType || 'fetch',
      status: 'pending',
      ok: null,
      timestamp: Date.now()
    };
    diag.networkRequests.push(entry);
    if (diag.networkRequests.length > 200) diag.networkRequests.shift();
    diag.inFlightRequests = Math.max(0, (diag.inFlightRequests || 0) + 1);
    diag.lastNetworkActivityAt = Date.now();
    return entry;
  };

  const recordRequestEnd = (entry, status, ok, errorMsg) => {
    diag.inFlightRequests = Math.max(0, (diag.inFlightRequests || 1) - 1);
    diag.lastNetworkActivityAt = Date.now();
    if (entry) {
      entry.status = status;
      entry.ok = ok;
      entry.durationMs = Date.now() - entry.timestamp;
      if (errorMsg) entry.error = String(errorMsg).slice(0, 500);
    }
  };

  if (typeof window.fetch === 'function') {
    const origFetch = window.fetch;
    window.fetch = function(input, init) {
      let url = '';
      let method = (init && init.method) || 'GET';
      try {
        if (typeof input === 'string') url = input;
        else if (input && typeof input.url === 'string') {
          url = input.url;
          if (input.method) method = input.method;
        } else url = String(input);
      } catch (_) {}
      const entry = recordRequestStart(method, url, 'fetch');
      return origFetch.apply(this, arguments).then(
        (res) => {
          recordRequestEnd(entry, res.status, res.ok, null);
          return res;
        },
        (err) => {
          recordRequestEnd(entry, 'error', false, err && (err.message || String(err)));
          throw err;
        }
      );
    };
  }

  if (typeof XMLHttpRequest !== 'undefined') {
    const origOpen = XMLHttpRequest.prototype.open;
    const origSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.open = function(method, url) {
      this.__obMethod = method || 'GET';
      this.__obUrl = url || '';
      return origOpen.apply(this, arguments);
    };
    XMLHttpRequest.prototype.send = function() {
      const entry = recordRequestStart(this.__obMethod, this.__obUrl, 'xhr');
      const onDone = () => {
        const status = this.status || 'error';
        const ok = typeof this.status === 'number' && this.status >= 200 && this.status < 400;
        recordRequestEnd(entry, status, ok, ok ? null : (this.statusText || null));
      };
      this.addEventListener('loadend', onDone, { once: true });
      return origSend.apply(this, arguments);
    };
  }

  // HTMX lifecycle listeners for accurate settle detection
  ['htmx:beforeRequest', 'htmx:configRequest'].forEach((evt) => {
    window.addEventListener(evt, () => {
      if (evt === 'htmx:beforeRequest') {
        diag.htmxInFlight = Math.max(0, (diag.htmxInFlight || 0) + 1);
      }
      diag.lastNetworkActivityAt = Date.now();
    }, true);
  });

  ['htmx:afterSettle', 'htmx:responseError', 'htmx:sendError', 'htmx:timeout', 'htmx:swapError'].forEach((evt) => {
    window.addEventListener(evt, () => {
      diag.htmxInFlight = Math.max(0, (diag.htmxInFlight || 1) - 1);
      diag.lastNetworkActivityAt = Date.now();
      diag.lastMutationAt = Date.now();
    }, true);
  });

  const isOverlayNode = (node) => {
    if (!node || node.nodeType !== 1) return false;
    const id = node.id || '';
    if (id.startsWith('__open_browser')) return true;
    const cls = typeof node.className === 'string' ? node.className : '';
    if (cls.includes('ob-cursor') || cls.includes('ob-click-ripple') || cls.includes('ob-element-highlight')) return true;
    if (node.closest && node.closest('#__open_browser_cursor')) return true;
    return false;
  };

  const attachObserver = () => {
    const root = document.documentElement || document.body;
    if (!root || diag.__observerAttached) return;
    diag.__observerAttached = true;
    try {
      const obs = new MutationObserver((mutations) => {
        let relevant = false;
        for (const m of mutations) {
          if (isOverlayNode(m.target)) continue;
          if (m.type === 'childList') {
            const addedNonOverlay = Array.from(m.addedNodes || []).some((n) => !isOverlayNode(n));
            const removedNonOverlay = Array.from(m.removedNodes || []).some((n) => !isOverlayNode(n));
            if (!addedNonOverlay && !removedNonOverlay) continue;
          }
          relevant = true;
          break;
        }
        if (relevant) {
          diag.mutationCount = (diag.mutationCount || 0) + 1;
          diag.lastMutationAt = Date.now();
        }
      });
      obs.observe(root, { childList: true, subtree: true, characterData: true, attributes: true });
    } catch (_) {}
  };

  if (document.documentElement) {
    attachObserver();
  } else {
    window.addEventListener('DOMContentLoaded', attachObserver, { once: true });
  }
})();
"#;

#[derive(Clone, Debug)]
pub struct Tab {
  pub id: String,
  pub label: String,
  pub title: String,
  pub url: String,
  pub requested_url: Option<String>,
  pub error_code: Option<String>,
  pub http_status: Option<u16>,
  pub loading: bool,
  pub internal_new_tab: bool,
  pub visible: bool,
}

impl Tab {
  pub fn to_state(&self) -> TabState {
    TabState {
      id: self.id.clone(),
      title: self.title.clone(),
      url: self.url.clone(),
      loading: self.loading,
      can_go_back: true,
      can_go_forward: true,
      requested_url: self.requested_url.clone(),
      error_code: self.error_code.clone(),
      http_status: self.http_status,
    }
  }
}

#[derive(Clone, Debug)]
pub struct Space {
  pub id: String,
  pub name: String,
  pub kind: String,
  pub tabs: Vec<Tab>,
  pub active_tab_id: Option<String>,
  pub busy_count: u32,
  pub agent_working: bool,
  pub needs_user: bool,
  pub intervention_reason: Option<String>,
  pub agent_brand: String,
  pub last_agent_activity_ms: u64,
  pub ignore_cert_errors: bool,
  pub viewport: Option<crate::state::ViewportConfig>,
  pub mobile_viewport: Option<crate::state::ViewportConfig>,
  pub data_dir: PathBuf,
}

impl Space {
  pub fn is_agent_locked(&self) -> bool {
    (self.busy_count > 0 || self.agent_working) && !self.needs_user
  }

  pub fn to_state(&self) -> SpaceState {
    let active_tab = self.tabs.iter().find(|t| Some(&t.id) == self.active_tab_id.as_ref());
    let agent_locked = self.is_agent_locked();
    let status = if agent_locked {
      "working".to_string()
    } else if self.needs_user {
      "needs_user".to_string()
    } else if active_tab.map_or(false, |t| t.loading) {
      "loading".to_string()
    } else {
      "ready".to_string()
    };

    SpaceState {
      id: self.id.clone(),
      name: self.name.clone(),
      kind: self.kind.clone(),
      status,
      active_tab_id: self.active_tab_id.clone(),
      ignore_cert_errors: self.ignore_cert_errors,
      agent_locked,
      agent_brand: Some(self.agent_brand.clone()),
      intervention_reason: self.intervention_reason.clone(),
      viewport: self.viewport.clone(),
      mobile_viewport: self.mobile_viewport.clone(),
      tabs: self.tabs.iter().map(|t| t.to_state()).collect(),
    }
  }
}

pub fn now_ms() -> u64 {
  std::time::SystemTime::now()
    .duration_since(std::time::UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

pub fn normalize_agent_brand(raw: &str) -> String {
  let lower = raw.trim().to_ascii_lowercase();
  if lower.contains("claude") || lower.contains("anthropic") {
    "claude".to_string()
  } else if lower.contains("antigravity") || lower.contains("agy") || lower.contains("gemini") {
    "antigravity".to_string()
  } else if lower.contains("opencode") {
    "opencode".to_string()
  } else if lower.contains("codex") || lower.contains("openai") {
    "codex".to_string()
  } else if lower.contains("kiro") {
    "kiro".to_string()
  } else {
    "generic".to_string()
  }
}

fn brand_logo_svg_paths(brand: &str) -> &'static str {
  match brand {
    "claude" => r#"["M32 6L35.2 25.5L50.4 13.6L38.5 28.8L58 32L38.5 35.2L50.4 50.4L35.2 38.5L32 58L28.8 38.5L13.6 50.4L25.5 35.2L6 32L25.5 28.8L13.6 13.6L28.8 25.5Z"]"#,
    "antigravity" => r#"["M32 8L52 52H42.2L37.4 41H26.6L21.8 52H12L32 8ZM32 22.5L28.6 33H35.4L32 22.5Z","M10 38C18 45 46 45 54 38C47 47 17 47 10 38Z"]"#,
    "opencode" => r#"["M12 14C12 10.7 14.7 8 18 8H46C49.3 8 52 10.7 52 14V50C52 53.3 49.3 56 46 56H18C14.7 56 12 53.3 12 50V14ZM25.5 22L17 32L25.5 42L29.2 38.6L23.4 32L29.2 25.4L25.5 22ZM38.5 22L34.8 25.4L40.6 32L34.8 38.6L38.5 42L47 32L38.5 22Z"]"#,
    "codex" => r#"["M32 7C26.5 7 21.8 10.2 19.6 14.8C14.8 15.6 11 19.8 11 25C11 27.6 12 30 13.6 31.8C11.9 33.8 11 36.3 11 39C11 44.8 15.7 49.5 21.5 49.5C22.9 49.5 24.3 49.2 25.5 48.7C27.4 51.3 30.5 53 34 53C39.5 53 44.1 48.8 44.6 43.4C49.4 42.6 53 38.4 53 33.4C53 30.8 52 28.4 50.4 26.6C52.1 24.6 53 22.1 53 19.4C53 13.6 48.3 8.9 42.5 8.9C41.1 8.9 39.7 9.2 38.5 9.7C36.6 7.9 34.4 7 32 7ZM32 23.5L39.4 27.8V36.2L32 40.5L24.6 36.2V27.8L32 23.5Z"]"#,
    "kiro" => r#"["M15 10H24V28.5L41.5 10H52.5L33.5 30L53 54H41.5L26.5 35.5L24 38.1V54H15V10Z"]"#,
    _ => r#"["M32 8L36.8 24.2L53 29L36.8 33.8L32 50L27.2 33.8L11 29L27.2 24.2L32 8Z","M48 10L50 16L56 18L50 20L48 26L46 20L40 18L46 16L48 10Z"]"#,
  }
}

pub fn build_agent_lock_script(locked: bool, brand: &str) -> String {
  let brand_json = serde_json::to_string(brand).unwrap_or_else(|_| "\"generic\"".to_string());
  let paths_json = brand_logo_svg_paths(brand);
  let locked_str = if locked { "true" } else { "false" };
  format!(
    r#"(function(){{
  const LOCKED = {locked_str};
  const BRAND = {brand_json};
  const PATHS = {paths_json};
  const OVERLAY_ID = '__open_browser_agent_lock';
  window.__openBrowserAgentLocked = LOCKED;

  if (!window.__openBrowserLockListenersInstalled) {{
    window.__openBrowserLockListenersInstalled = true;
    const blockEvent = (e) => {{
      if (window.__openBrowserAgentLocked && e.isTrusted) {{
        e.preventDefault();
        e.stopImmediatePropagation();
      }}
    }};
    const events = ['pointerdown','pointerup','mousedown','mouseup','click','dblclick','contextmenu','wheel','touchstart','touchmove','keydown','keypress','keyup'];
    for (const ev of events) {{
      window.addEventListener(ev, blockEvent, {{ capture: true, passive: false }});
    }}
  }}

  const existing = document.getElementById(OVERLAY_ID);
  if (!LOCKED) {{
    if (existing) existing.remove();
    return;
  }}

  const SVG_NS = 'http://www.w3.org/2000/svg';
  const BOX_SIZE = 196;
  const positionLogo = (logoSvg, outlineSvg) => {{
    const vw = window.innerWidth || document.documentElement?.clientWidth || 1280;
    const vh = window.innerHeight || document.documentElement?.clientHeight || 800;
    const margin = 20;
    const x = Math.max(8, vw - BOX_SIZE - margin);
    const y = Math.max(8, vh - BOX_SIZE - margin);
    logoSvg.setAttribute('x', String(x));
    logoSvg.setAttribute('y', String(y));
    outlineSvg.setAttribute('x', String(x));
    outlineSvg.setAttribute('y', String(y));
  }};

  if (existing && existing.getAttribute('data-brand') === BRAND) {{
    const logoSvg = document.getElementById('__open_browser_lock_logo');
    const outlineSvg = document.getElementById('__open_browser_lock_outline');
    if (logoSvg && outlineSvg) positionLogo(logoSvg, outlineSvg);
    return;
  }}

  if (existing) existing.remove();
  const root = document.documentElement || document.body;
  if (!root) return;

  const host = document.createElement('div');
  host.id = OVERLAY_ID;
  host.setAttribute('data-brand', BRAND);
  host.style.cssText = 'position:fixed;inset:0;z-index:2147483645;pointer-events:all;user-select:none;touch-action:none;';

  const styleEl = document.createElement('style');
  styleEl.textContent = '@keyframes __ob_dot_pulse {{ 0%, 100% {{ transform: scale(1); }} 50% {{ transform: scale(0.22); }} }}';
  host.appendChild(styleEl);

  const svg = document.createElementNS(SVG_NS, 'svg');
  svg.setAttribute('width', '100%');
  svg.setAttribute('height', '100%');
  svg.style.cssText = 'display:block;width:100%;height:100%;';

  const defs = document.createElementNS(SVG_NS, 'defs');
  const mask = document.createElementNS(SVG_NS, 'mask');
  mask.setAttribute('id', '__ob_agent_lock_mask');

  const maskBg = document.createElementNS(SVG_NS, 'rect');
  maskBg.setAttribute('width', '100%');
  maskBg.setAttribute('height', '100%');
  maskBg.setAttribute('fill', 'white');
  mask.appendChild(maskBg);

  const logoSvg = document.createElementNS(SVG_NS, 'svg');
  logoSvg.setAttribute('id', '__open_browser_lock_logo');
  logoSvg.setAttribute('width', String(BOX_SIZE));
  logoSvg.setAttribute('height', String(BOX_SIZE));
  logoSvg.setAttribute('viewBox', '0 0 140 140');

  const outlineSvg = document.createElementNS(SVG_NS, 'svg');
  outlineSvg.setAttribute('id', '__open_browser_lock_outline');
  outlineSvg.setAttribute('width', String(BOX_SIZE));
  outlineSvg.setAttribute('height', String(BOX_SIZE));
  outlineSvg.setAttribute('viewBox', '0 0 140 140');

  const logoMaskG = document.createElementNS(SVG_NS, 'g');
  logoMaskG.setAttribute('transform', 'translate(27 27) scale(1.34375)');
  const logoOutlineG = document.createElementNS(SVG_NS, 'g');
  logoOutlineG.setAttribute('transform', 'translate(27 27) scale(1.34375)');

  for (const d of PATHS) {{
    const pMask = document.createElementNS(SVG_NS, 'path');
    pMask.setAttribute('d', d);
    pMask.setAttribute('fill', 'black');
    pMask.setAttribute('fill-rule', 'evenodd');
    logoMaskG.appendChild(pMask);

    const pOutline = document.createElementNS(SVG_NS, 'path');
    pOutline.setAttribute('d', d);
    pOutline.setAttribute('fill', 'none');
    pOutline.setAttribute('stroke', 'rgba(255,255,255,0.28)');
    pOutline.setAttribute('stroke-width', '1.15');
    logoOutlineG.appendChild(pOutline);
  }}
  logoSvg.appendChild(logoMaskG);
  outlineSvg.appendChild(logoOutlineG);

  const spinMaskG = document.createElementNS(SVG_NS, 'g');
  const spinOutlineG = document.createElementNS(SVG_NS, 'g');

  const dotCount = 8;
  const ringR = 59;
  const baseDotR = '8';
  const durationSec = 1.04;
  for (let i = 0; i < dotCount; i++) {{
    const angle = (-Math.PI / 2) + i * ((Math.PI * 2) / dotCount);
    const cx = (70 + ringR * Math.cos(angle)).toFixed(2);
    const cy = (70 + ringR * Math.sin(angle)).toFixed(2);
    const delay = (-((dotCount - i) * (durationSec / dotCount))).toFixed(3);
    const animCss = `transform-origin:${{cx}}px ${{cy}}px;animation:__ob_dot_pulse ${{durationSec}}s ease-in-out ${{delay}}s infinite;`;

    const cMask = document.createElementNS(SVG_NS, 'circle');
    cMask.setAttribute('cx', cx);
    cMask.setAttribute('cy', cy);
    cMask.setAttribute('r', baseDotR);
    cMask.setAttribute('fill', 'black');
    cMask.setAttribute('style', animCss);
    spinMaskG.appendChild(cMask);

    const cOutline = document.createElementNS(SVG_NS, 'circle');
    cOutline.setAttribute('cx', cx);
    cOutline.setAttribute('cy', cy);
    cOutline.setAttribute('r', baseDotR);
    cOutline.setAttribute('fill', 'none');
    cOutline.setAttribute('stroke', 'rgba(255,255,255,0.26)');
    cOutline.setAttribute('stroke-width', '1');
    cOutline.setAttribute('style', animCss);
    spinOutlineG.appendChild(cOutline);
  }}
  logoSvg.appendChild(spinMaskG);
  outlineSvg.appendChild(spinOutlineG);

  positionLogo(logoSvg, outlineSvg);
  mask.appendChild(logoSvg);
  defs.appendChild(mask);
  svg.appendChild(defs);

  const veil = document.createElementNS(SVG_NS, 'rect');
  veil.setAttribute('width', '100%');
  veil.setAttribute('height', '100%');
  veil.setAttribute('fill', 'rgba(0, 0, 0, 0.28)');
  veil.setAttribute('mask', 'url(#__ob_agent_lock_mask)');
  svg.appendChild(veil);
  svg.appendChild(outlineSvg);

  host.appendChild(svg);
  root.appendChild(host);

  if (!window.__openBrowserLockResizeBound) {{
    window.__openBrowserLockResizeBound = true;
    window.addEventListener('resize', () => {{
      const l = document.getElementById('__open_browser_lock_logo');
      const o = document.getElementById('__open_browser_lock_outline');
      if (l && o) positionLogo(l, o);
    }});
  }}
}})();"#,
  )
}

#[cfg(target_os = "windows")]
pub fn set_webview_devtools_enabled(wv: &tauri::Webview, enabled: bool) {
  let _ = wv.with_webview(move |platform_wv| unsafe {
    if let Ok(core) = platform_wv.controller().CoreWebView2() {
      if let Ok(settings) = core.Settings() {
        let _ = settings.SetAreDevToolsEnabled(enabled);
        let _ = settings.SetAreDefaultContextMenusEnabled(enabled);
      }
    }
  });
}

#[cfg(not(target_os = "windows"))]
pub fn set_webview_devtools_enabled(_wv: &tauri::Webview, _enabled: bool) {}

pub fn sync_lock_overlay_for_webview(app_handle: &AppHandle, label: &str, locked: bool, brand: &str) {
  if let Some(wv) = app_handle.get_webview(label) {
    set_webview_devtools_enabled(&wv, !locked);
    let script = build_agent_lock_script(locked, brand);
    let _ = wv.eval(&script);
  }
}

pub fn normalize_navigation_target(input: &str, allow_file: bool) -> Result<String, String> {
  let value = input.trim();
  if value.is_empty() {
    return Err("La dirección está vacía.".into());
  }
  if value == "about:blank" {
    return Ok("about:blank".into());
  }

  let mut candidate = value.to_string();
  if !candidate.contains("://") {
    let is_localhost_or_ip = candidate.starts_with("localhost")
      || candidate.split(':').next().map_or(false, |h| {
        h.split('.').count() == 4 && h.chars().all(|c| c.is_ascii_digit() || c == '.')
      });

    if is_localhost_or_ip {
      candidate = format!("http://{}", candidate);
    } else {
      candidate = format!("https://{}", candidate);
    }
  }

  let parsed = Url::parse(&candidate).map_err(|_| "La dirección no es una URL válida.".to_string())?;
  let scheme = parsed.scheme();
  let allowed = if allow_file {
    scheme == "http" || scheme == "https" || scheme == "file"
  } else {
    scheme == "http" || scheme == "https"
  };

  if !allowed {
    return Err(format!("Protocolo no permitido: {}", scheme));
  }

  Ok(parsed.to_string())
}

pub struct SpaceManager {
  pub spaces: HashMap<String, Space>,
  pub active_space_id: Option<String>,
  pub app_handle: AppHandle,
  pub history: crate::history::ActionHistory,
  pub modal_open: bool,
  pub default_agent_brand: String,
  pub last_valid_window: std::sync::Mutex<(f64, f64, f64)>,
  #[cfg(target_os = "linux")]
  pub has_active_flag: Arc<std::sync::atomic::AtomicBool>,
  #[cfg(target_os = "linux")]
  pub gtk_hook_installed: Arc<std::sync::atomic::AtomicBool>,
}

pub type SpaceManagerHandle = Arc<Mutex<SpaceManager>>;

impl SpaceManager {
  pub fn new(app_handle: AppHandle) -> Self {
    Self {
      spaces: HashMap::new(),
      active_space_id: None,
      app_handle,
      history: crate::history::ActionHistory::load_default(),
      modal_open: false,
      default_agent_brand: "generic".to_string(),
      last_valid_window: std::sync::Mutex::new((1380.0, 900.0, 1.0)),
      #[cfg(target_os = "linux")]
      has_active_flag: Arc::new(std::sync::atomic::AtomicBool::new(false)),
      #[cfg(target_os = "linux")]
      gtk_hook_installed: Arc::new(std::sync::atomic::AtomicBool::new(false)),
    }
  }

  pub fn last_valid_window_metrics(&self) -> (f64, f64, f64) {
    self
      .last_valid_window
      .lock()
      .map(|g| *g)
      .unwrap_or((1380.0, 900.0, 1.0))
  }

  pub fn active_tab_viewport_physical(&self) -> (i32, i32) {
    let (win_w, win_h, scale) = self.last_valid_window_metrics();
    let active_viewport = self
      .active_space_id
      .as_ref()
      .and_then(|s_id| self.spaces.get(s_id))
      .and_then(|s| s.viewport.as_ref());

    let (log_w, log_h) = if let Some(vp) = active_viewport {
      let top_inset = vp.top_inset.clamp(0.0, 120.0);
      let bottom_inset = vp.bottom_inset.clamp(0.0, 120.0);
      let frame_w = vp.width.clamp(240.0, win_w.max(240.0));
      let avail_h = (win_h - TOOLBAR_HEIGHT - 16.0).max(200.0);
      let frame_h = vp.height.clamp(280.0, avail_h);
      let web_h = (frame_h - top_inset - bottom_inset).max(160.0);
      (frame_w, web_h)
    } else {
      (win_w.max(320.0), (win_h - TOOLBAR_HEIGHT).max(200.0))
    };

    (
      (log_w * scale).round().max(240.0) as i32,
      (log_h * scale).round().max(160.0) as i32,
    )
  }

  pub fn set_default_agent_brand(&mut self, raw_brand: &str) {
    let brand = normalize_agent_brand(raw_brand);
    self.default_agent_brand = brand.clone();
    for space in self.spaces.values_mut() {
      if space.agent_brand == "generic" && brand != "generic" {
        space.agent_brand = brand.clone();
      }
    }
  }

  pub fn mark_agent_activity(&mut self, space_id: &str, brand_override: Option<&str>) {
    let app_handle = self.app_handle.clone();
    let fallback_brand = self.default_agent_brand.clone();
    let now = now_ms();
    let sync_target = if let Some(space) = self.spaces.get_mut(space_id) {
      if let Some(b) = brand_override {
        space.agent_brand = normalize_agent_brand(b);
      } else if space.agent_brand == "generic" && fallback_brand != "generic" {
        space.agent_brand = fallback_brand;
      }
      space.agent_working = true;
      space.needs_user = false;
      space.intervention_reason = None;
      space.last_agent_activity_ms = now;
      space
        .active_tab_id
        .as_ref()
        .and_then(|tid| space.tabs.iter().find(|t| &t.id == tid))
        .map(|t| (t.label.clone(), space.is_agent_locked(), space.agent_brand.clone()))
    } else {
      None
    };
    if let Some((label, locked, brand)) = sync_target {
      sync_lock_overlay_for_webview(&app_handle, &label, locked, &brand);
    }
    self.emit_state();
  }

  pub async fn set_agent_state(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    state: &str,
    reason: Option<String>,
    brand_override: Option<String>,
  ) -> Result<SpaceState, String> {
    let mut mgr = manager_arc.lock().await;
    let app_handle = mgr.app_handle.clone();
    let fallback_brand = mgr.default_agent_brand.clone();
    let now = now_ms();
    let (space_state, sync_target) = {
      let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;
      if let Some(b) = brand_override.as_deref() {
        space.agent_brand = normalize_agent_brand(b);
      } else if space.agent_brand == "generic" && fallback_brand != "generic" {
        space.agent_brand = fallback_brand;
      }
      match state {
        "working" => {
          space.agent_working = true;
          space.needs_user = false;
          space.intervention_reason = None;
          space.last_agent_activity_ms = now;
        }
        "needs_user" => {
          space.agent_working = false;
          space.needs_user = true;
          space.intervention_reason = reason.filter(|r| !r.trim().is_empty());
        }
        "idle" | "ready" => {
          space.agent_working = false;
          space.needs_user = false;
          space.intervention_reason = None;
        }
        other => {
          return Err(format!("Estado de agente no válido: {other}. Usa 'working', 'needs_user' o 'idle'."));
        }
      }
      let target = space
        .active_tab_id
        .as_ref()
        .and_then(|tid| space.tabs.iter().find(|t| &t.id == tid))
        .map(|t| (t.label.clone(), space.is_agent_locked(), space.agent_brand.clone()));
      (space.to_state(), target)
    };
    if let Some((label, locked, brand)) = sync_target {
      sync_lock_overlay_for_webview(&app_handle, &label, locked, &brand);
    }
    mgr.emit_state();
    Ok(space_state)
  }

  pub async fn tick_agent_inactivity(manager_arc: &SpaceManagerHandle) {
    let mut mgr = manager_arc.lock().await;
    let app_handle = mgr.app_handle.clone();
    let now = now_ms();
    let mut changed = false;
    let mut syncs: Vec<(String, bool, String)> = Vec::new();
    for space in mgr.spaces.values_mut() {
      if space.agent_working
        && space.busy_count == 0
        && !space.needs_user
        && now.saturating_sub(space.last_agent_activity_ms) >= 12_000
      {
        space.agent_working = false;
        changed = true;
        if let Some(tid) = &space.active_tab_id {
          if let Some(tab) = space.tabs.iter().find(|t| &t.id == tid) {
            syncs.push((tab.label.clone(), false, space.agent_brand.clone()));
          }
        }
      }
    }
    if changed {
      for (label, locked, brand) in syncs {
        sync_lock_overlay_for_webview(&app_handle, &label, locked, &brand);
      }
      mgr.emit_state();
    }
  }

  pub fn get_state(&self) -> BrowserState {
    BrowserState {
      active_space_id: self.active_space_id.clone(),
      spaces: self.spaces.values().map(|s| s.to_state()).collect(),
    }
  }

  pub fn emit_state(&self) {
    let state = self.get_state();
    let _ = self.app_handle.emit("browser:state", &state);
    crate::pip::notify_state_changed();
  }

  pub fn layout(&self) {
    let window = match self.app_handle.get_window("main") {
      Some(w) => w,
      None => return,
    };

    let size = window.inner_size().unwrap_or(tauri::PhysicalSize::new(1380, 900));
    let scale = window.scale_factor().unwrap_or(1.0);
    let is_minimized = window.is_minimized().unwrap_or(false) || size.width < 100 || size.height < 100;

    let active_label = self
      .active_space_id
      .as_ref()
      .and_then(|s_id| self.spaces.get(s_id))
      .and_then(|s| {
        s.active_tab_id
          .as_ref()
          .and_then(|tid| s.tabs.iter().find(|t| &t.id == tid))
          .map(|t| t.label.clone())
      });

    if is_minimized {
      // Never squash child webviews to 0x0 when main is minimized; park the active tab off-screen
      // if PiP is open so WebView2's GPU compositor stays live at full resolution without distortion.
      let (phys_w, phys_h) = self.active_tab_viewport_physical();
      crate::pip::sync_minimize_parking(
        &self.app_handle,
        true,
        active_label.as_deref(),
        phys_w,
        phys_h,
      );
      return;
    }

    let logical = size.to_logical::<f64>(scale);
    if let Ok(mut g) = self.last_valid_window.lock() {
      *g = (logical.width, logical.height, scale);
    }

    // Restore any webview that was parked off-screen while main was minimized
    crate::pip::sync_minimize_parking(&self.app_handle, false, None, 0, 0);

    let content_height = (logical.height - TOOLBAR_HEIGHT).max(0.0) as i32;

    let active_viewport = self
      .active_space_id
      .as_ref()
      .and_then(|s_id| self.spaces.get(s_id))
      .and_then(|s| s.viewport.clone());

    let has_active_tab = !self.modal_open
      && self.active_space_id.as_ref().map_or(false, |s_id| {
        self.spaces.get(s_id).map_or(false, |s| s.active_tab_id.is_some())
      });

    if let Some(main_wv) = self.app_handle.get_webview("main") {
      if has_active_tab && active_viewport.is_none() {
        let _ = main_wv.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = main_wv.set_size(LogicalSize::new(logical.width, TOOLBAR_HEIGHT));
      } else {
        let _ = main_wv.set_position(LogicalPosition::new(0.0, 0.0));
        let _ = main_wv.set_size(LogicalSize::new(logical.width, logical.height));
      }
    }

    for space in self.spaces.values() {
      for tab in &space.tabs {
        let is_active = self.active_space_id.as_deref() == Some(&space.id)
          && space.active_tab_id.as_deref() == Some(&tab.id);

        if let Some(wv) = self.app_handle.get_webview(&tab.label) {
          if is_active && !self.modal_open {
            if let Some(ref vp) = space.viewport {
              let top_inset = vp.top_inset.clamp(0.0, 120.0);
              let bottom_inset = vp.bottom_inset.clamp(0.0, 120.0);
              let frame_w = vp.width.clamp(240.0, logical.width.max(240.0));
              let avail_h = (logical.height - TOOLBAR_HEIGHT - 16.0).max(200.0);
              let frame_h = vp.height.clamp(280.0, avail_h);
              let web_h = (frame_h - top_inset - bottom_inset).max(160.0);
              let frame_x = ((logical.width - frame_w) / 2.0).max(0.0);
              let frame_y = TOOLBAR_HEIGHT + ((logical.height - TOOLBAR_HEIGHT - frame_h) / 2.0).max(0.0);
              let _ = wv.set_position(LogicalPosition::new(frame_x, frame_y + top_inset));
              let _ = wv.set_size(LogicalSize::new(frame_w, web_h));
            } else {
              let _ = wv.set_position(LogicalPosition::new(0.0, TOOLBAR_HEIGHT));
              let _ = wv.set_size(LogicalSize::new(logical.width, content_height as f64));
            }
            let _ = wv.show();
          } else if is_active && self.modal_open {
            // Move off-screen while modal is open instead of calling hide(), which can leave WebView2 black on restore
            let _ = wv.set_position(LogicalPosition::new(-20000.0, TOOLBAR_HEIGHT));
          } else {
            let _ = wv.hide();
          }
        }
      }
    }

    #[cfg(target_os = "linux")]
    {
      use gtk::prelude::*;
      use std::sync::atomic::Ordering;

      self.has_active_flag.store(has_active_tab, Ordering::SeqCst);
      let flag = self.has_active_flag.clone();
      let installed = self.gtk_hook_installed.clone();

      if let Some(main_wv) = self.app_handle.get_webview("main") {
        let _ = main_wv.with_webview(move |platform_wv| {
          let widget = platform_wv.inner();
          if let Some(parent) = widget.parent() {
            if let Ok(vbox) = parent.dynamic_cast::<gtk::Box>() {
              if installed.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok() {
                let flag_cb = flag.clone();
                vbox.connect_size_allocate(move |vbox, total_alloc| {
                  let has_active = flag_cb.load(Ordering::SeqCst);
                  let children = vbox.children();
                  if children.len() > 1 && has_active {
                    let toolbar_h = TOOLBAR_HEIGHT as i32;
                    let alloc0 = gtk::Allocation::new(
                      total_alloc.x(),
                      total_alloc.y(),
                      total_alloc.width(),
                      toolbar_h,
                    );
                    children[0].size_allocate(&alloc0);

                    let content_y = total_alloc.y() + toolbar_h;
                    let content_h = (total_alloc.height() - toolbar_h).max(0);

                    for child in children.iter().skip(1) {
                      if child.is_visible() {
                        let alloc_c = gtk::Allocation::new(
                          total_alloc.x(),
                          content_y,
                          total_alloc.width(),
                          content_h,
                        );
                        child.size_allocate(&alloc_c);
                      }
                    }
                  }
                });
              }
              vbox.queue_resize();
            }
          }
        });
      }

      for space in self.spaces.values() {
        for tab in &space.tabs {
          let is_active = self.active_space_id.as_deref() == Some(&space.id)
            && space.active_tab_id.as_deref() == Some(&tab.id);

          if let Some(wv) = self.app_handle.get_webview(&tab.label) {
            let _ = wv.with_webview(move |platform_wv| {
              let widget = platform_wv.inner();
              if is_active {
                widget.show();
              } else {
                widget.hide();
              }
              widget.queue_resize();
            });
          }
        }
      }
    }
  }

  pub fn is_valid_portrait_mobile_viewport(vp: &crate::state::ViewportConfig) -> bool {
    vp.is_mobile
      && vp.width >= 240.0
      && vp.width <= 600.0
      && vp.height >= 400.0
      && vp.height <= 1200.0
      && vp.height > vp.width
  }

  pub async fn set_viewport(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    viewport: Option<crate::state::ViewportConfig>,
  ) -> Result<SpaceState, String> {
    let normalized = viewport.filter(Self::is_valid_portrait_mobile_viewport);
    let mut mgr = manager_arc.lock().await;
    let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;
    space.viewport = normalized.clone();
    if let Some(ref vp) = normalized {
      space.mobile_viewport = Some(vp.clone());
    }
    let space_name = space.name.clone();
    let space_state = space.to_state();

    let action_json = match &normalized {
      Some(vp) => serde_json::json!({
        "type": "set_viewport",
        "width": vp.width,
        "height": vp.height,
        "topInset": vp.top_inset,
        "bottomInset": vp.bottom_inset,
        "deviceName": vp.device_name,
      }),
      None => serde_json::json!({ "type": "set_viewport", "reset": true }),
    };
    let act = crate::history::action_from_json(&action_json, None, true, None);
    mgr.history.record_action(space_id, &space_name, act);

    mgr.layout();
    mgr.emit_state();
    Ok(space_state)
  }

  pub async fn set_viewport_mode(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    mobile: bool,
  ) -> Result<SpaceState, String> {
    let mut mgr = manager_arc.lock().await;
    let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;
    if mobile {
      if let Some(ref saved) = space.mobile_viewport {
        space.viewport = Some(saved.clone());
      }
    } else {
      space.viewport = None;
    }
    let space_state = space.to_state();
    mgr.layout();
    mgr.emit_state();
    Ok(space_state)
  }

  pub async fn create_space(
    manager_arc: &SpaceManagerHandle,
    name: Option<String>,
  ) -> Result<SpaceState, String> {
    let (space, _tab, _nav) = Self::create_space_with_options(manager_arc, name, None, false).await?;
    Ok(space)
  }

  pub async fn create_space_with_options(
    manager_arc: &SpaceManagerHandle,
    name: Option<String>,
    target_url: Option<String>,
    ignore_cert_errors: bool,
  ) -> Result<(SpaceState, TabState, Option<NavigationStatus>), String> {
    let space_id = Uuid::new_v4().to_string();
    let space_name = name
      .map(|n| n.trim().to_string())
      .filter(|n| !n.is_empty())
      .unwrap_or_else(|| "Agent space".to_string());

    let data_dir = std::env::temp_dir()
      .join("feather-open-browser-spaces")
      .join(&space_id);
    let _ = std::fs::create_dir_all(&data_dir);

    {
      let mut mgr = manager_arc.lock().await;
      let default_brand = mgr.default_agent_brand.clone();
      let space = Space {
        id: space_id.clone(),
        name: space_name.clone(),
        kind: "agent".to_string(),
        tabs: Vec::new(),
        active_tab_id: None,
        busy_count: 0,
        agent_working: true,
        needs_user: false,
        intervention_reason: None,
        agent_brand: default_brand,
        last_agent_activity_ms: now_ms(),
        ignore_cert_errors,
        viewport: None,
        mobile_viewport: None,
        data_dir,
      };
      mgr.spaces.insert(space_id.clone(), space);
      if mgr.active_space_id.is_none() {
        mgr.active_space_id = Some(space_id.clone());
      }
      mgr.history.start_session(&space_id, &space_name, target_url.as_deref());
    }

    let (tab_state, nav_status) = Self::create_tab_with_status(
      manager_arc,
      &space_id,
      target_url.or_else(|| Some("about:blank".to_string())),
      true,
    )
    .await?;

    let mgr = manager_arc.lock().await;
    let space = mgr.spaces.get(&space_id).ok_or("No existe el Space recién creado")?;
    Ok((space.to_state(), tab_state, nav_status))
  }

  pub async fn activate_space(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
  ) -> Result<(), String> {
    {
      let mut mgr = manager_arc.lock().await;
      if !mgr.spaces.contains_key(space_id) {
        return Err("No existe ese Space.".into());
      }
      mgr.active_space_id = Some(space_id.to_string());
      mgr.layout();
      mgr.emit_state();
    }
    Ok(())
  }

  pub async fn close_space(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
  ) -> Result<(), String> {
    let mut mgr = manager_arc.lock().await;
    if let Some(space) = mgr.spaces.remove(space_id) {
      for tab in space.tabs {
        crate::pip::on_webview_closing(&mgr.app_handle, &tab.label);
        if let Some(wv) = mgr.app_handle.get_webview(&tab.label) {
          let _ = wv.close();
        }
      }
      let _ = std::fs::remove_dir_all(&space.data_dir);
      if mgr.active_space_id.as_deref() == Some(space_id) {
        mgr.active_space_id = mgr.spaces.keys().next().cloned();
      }
      mgr.layout();
      mgr.emit_state();
    }
    Ok(())
  }

  pub async fn create_tab(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    target_url: Option<String>,
    activate: bool,
  ) -> Result<TabState, String> {
    let (tab_state, _nav) =
      Self::create_tab_with_status(manager_arc, space_id, target_url, activate).await?;
    Ok(tab_state)
  }

  pub async fn create_tab_with_status(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    target_url: Option<String>,
    activate: bool,
  ) -> Result<(TabState, Option<NavigationStatus>), String> {
    let (app_handle, tab_id, tab_label, url_str, is_about_blank, ignore_cert_errors, space_data_dir, fallback_win) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let raw_url = target_url.unwrap_or_else(|| "about:blank".to_string());
      let normalized = normalize_navigation_target(&raw_url, true)?;
      let is_blank = normalized == "about:blank";
      let t_id = Uuid::new_v4().to_string();
      let t_label = format!("wv_{}", t_id.replace('-', ""));
      (
        mgr.app_handle.clone(),
        t_id,
        t_label,
        normalized,
        is_blank,
        space.ignore_cert_errors,
        space.data_dir.clone(),
        mgr.last_valid_window_metrics(),
      )
    };

    let window = app_handle
      .get_window("main")
      .ok_or("Ventana principal no encontrada")?;

    let size = window.inner_size().unwrap_or(tauri::PhysicalSize::new(1380, 900));
    let scale = window.scale_factor().unwrap_or(1.0);
    let minimized = window.is_minimized().unwrap_or(false) || size.width < 100 || size.height < 100;
    let logical = if minimized {
      LogicalSize::new(fallback_win.0, fallback_win.1)
    } else {
      size.to_logical::<f64>(scale)
    };
    let content_height = (logical.height - TOOLBAR_HEIGHT).max(200.0);

    let webview_url = if is_about_blank {
      WebviewUrl::App("newtab.html".into())
    } else {
      let parsed = Url::parse(&url_str).map_err(|e| e.to_string())?;
      WebviewUrl::External(parsed)
    };

    let mgr_weak = Arc::downgrade(manager_arc);
    let t_id_for_title = tab_id.clone();
    let mgr_weak_title = mgr_weak.clone();

    let t_id_for_load = tab_id.clone();
    let mgr_weak_load = mgr_weak.clone();

    // Note: intentionally NOT using .auto_resize(), because SpaceManager::layout() manages bounds
    // directly and tauri-runtime-wry's auto_resize would crush child webviews to 0x0 on minimize.
    let mut builder = WebviewBuilder::new(&tab_label, webview_url)
      .data_directory(space_data_dir)
      .initialization_script(INIT_DIAGNOSTICS_SCRIPT)
      .on_document_title_changed(move |_wv, title| {
        if let Some(mgr_arc) = mgr_weak_title.upgrade() {
          let t_id = t_id_for_title.clone();
          tauri::async_runtime::spawn(async move {
            let mut mgr = mgr_arc.lock().await;
            mgr.on_tab_title_changed(&t_id, title);
          });
        }
      })
      .on_page_load(move |_wv, payload| {
        if let Some(mgr_arc) = mgr_weak_load.upgrade() {
          let t_id = t_id_for_load.clone();
          let page_url = payload.url().to_string();
          let is_loading = matches!(payload.event(), tauri::webview::PageLoadEvent::Started);
          tauri::async_runtime::spawn(async move {
            let mut mgr = mgr_arc.lock().await;
            mgr.on_tab_page_load(&t_id, page_url, is_loading);
          });
        }
      });

    let browser_args = if ignore_cert_errors {
      "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows --ignore-certificate-errors --allow-running-insecure-content"
    } else {
      "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection,CalculateNativeWinOcclusion --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows"
    };
    builder = builder.additional_browser_args(browser_args);

    let wv = window
      .add_child(
        builder,
        LogicalPosition::new(0.0, TOOLBAR_HEIGHT),
        LogicalSize::new(logical.width, content_height),
      )
      .map_err(|e| format!("Error creando webview de pestaña: {}", e))?;

    #[cfg(target_os = "linux")]
    if ignore_cert_errors {
      let _ = wv.with_webview(move |platform_wv| {
        #[allow(deprecated)]
        use webkit2gtk::{TLSErrorsPolicy, WebContextExt, WebViewExt, WebsiteDataManagerExt};
        if let Some(ctx) = platform_wv.inner().context() {
          #[allow(deprecated)]
          ctx.set_tls_errors_policy(TLSErrorsPolicy::Ignore);
          if let Some(wdm) = ctx.website_data_manager() {
            wdm.set_tls_errors_policy(TLSErrorsPolicy::Ignore);
          }
        }
      });
    }

    let tab = Tab {
      id: tab_id.clone(),
      label: tab_label,
      title: if is_about_blank { "Nueva pestaña".to_string() } else { "Cargando...".to_string() },
      url: if is_about_blank { "about:blank".to_string() } else { url_str.clone() },
      requested_url: if is_about_blank { None } else { Some(url_str.clone()) },
      error_code: None,
      http_status: None,
      loading: !is_about_blank,
      internal_new_tab: is_about_blank,
      visible: false,
    };

    {
      let mut mgr = manager_arc.lock().await;
      if let Some(space) = mgr.spaces.get_mut(space_id) {
        space.tabs.push(tab);
        if activate || space.active_tab_id.is_none() {
          space.active_tab_id = Some(tab_id.clone());
        }
      }
      mgr.layout();
      mgr.emit_state();
    }

    let nav_status = if !is_about_blank {
      Some(
        Self::wait_for_navigation_settlement(manager_arc, space_id, &tab_id, &wv, &url_str).await,
      )
    } else {
      None
    };

    let state = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      tab.to_state()
    };

    Ok((state, nav_status))
  }

  pub async fn activate_tab(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<(), String> {
    {
      let mut mgr = manager_arc.lock().await;
      let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;
      if !space.tabs.iter().any(|t| t.id == tab_id) {
        return Err("No existe esa pestaña.".into());
      }
      space.active_tab_id = Some(tab_id.to_string());
      mgr.active_space_id = Some(space_id.to_string());
      mgr.layout();
      mgr.emit_state();
    }
    Ok(())
  }

  pub async fn close_tab(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<(), String> {
    let mut mgr = manager_arc.lock().await;
    let app_handle = mgr.app_handle.clone();
    let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;

    if space.tabs.len() <= 1 {
      if let Some(tab) = space.tabs.first_mut() {
        tab.url = "about:blank".to_string();
        tab.requested_url = None;
        tab.error_code = None;
        tab.http_status = None;
        tab.title = "Nueva pestaña".to_string();
        tab.internal_new_tab = true;
        let label = tab.label.clone();
        if let Some(wv) = app_handle.get_webview(&label) {
          let _ = wv.navigate(
            Url::parse("tauri://localhost/newtab.html")
              .unwrap_or_else(|_| Url::parse("about:blank").unwrap()),
          );
        }
        mgr.emit_state();
      }
      return Ok(());
    }

    let tab_index = space.tabs.iter().position(|t| t.id == tab_id);
    if let Some(idx) = tab_index {
      let tab = space.tabs.remove(idx);
      crate::pip::on_webview_closing(&app_handle, &tab.label);
      if let Some(wv) = app_handle.get_webview(&tab.label) {
        let _ = wv.close();
      }
      if space.active_tab_id.as_deref() == Some(tab_id) {
        space.active_tab_id = space.tabs.first().map(|t| t.id.clone());
      }
      mgr.layout();
      mgr.emit_state();
    }

    Ok(())
  }

  pub async fn navigate(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    target: &str,
  ) -> Result<TabState, String> {
    let (tab_state, _nav) =
      Self::navigate_internal(manager_arc, space_id, tab_id, target, false).await?;
    Ok(tab_state)
  }

  pub async fn navigate_with_status(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    target: &str,
  ) -> Result<(TabState, NavigationStatus), String> {
    Self::navigate_internal(manager_arc, space_id, tab_id, target, true).await
  }

  async fn navigate_internal(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    target: &str,
    mark_agent: bool,
  ) -> Result<(TabState, NavigationStatus), String> {
    let normalized = normalize_navigation_target(target, true)?;
    let is_about_blank = normalized == "about:blank";

    let (app_handle, label) = {
      let mut mgr = manager_arc.lock().await;
      let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter_mut().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;

      tab.url = if is_about_blank { "about:blank".to_string() } else { normalized.clone() };
      tab.requested_url = if is_about_blank { None } else { Some(normalized.clone()) };
      tab.error_code = None;
      tab.http_status = None;
      tab.internal_new_tab = is_about_blank;
      tab.loading = !is_about_blank;
      if is_about_blank {
        tab.title = "Nueva pestaña".to_string();
      } else {
        tab.title = "Cargando...".to_string();
      }
      let tab_label = tab.label.clone();
      let app_handle = mgr.app_handle.clone();
      if mark_agent {
        mgr.mark_agent_activity(space_id, None);
      } else {
        mgr.emit_state();
      }
      (app_handle, tab_label)
    };

    let wv = app_handle
      .get_webview(&label)
      .ok_or("Webview de la pestaña no disponible")?;

    if is_about_blank {
      let _ = wv.navigate(
        Url::parse("tauri://localhost/newtab.html")
          .unwrap_or_else(|_| Url::parse("about:blank").unwrap()),
      );
      let state = {
        let mgr = manager_arc.lock().await;
        let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
        let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
        tab.to_state()
      };
      let nav = NavigationStatus {
        ok: true,
        requested_url: "about:blank".to_string(),
        url: "about:blank".to_string(),
        title: "Nueva pestaña".to_string(),
        error_code: None,
        http_status: None,
      };
      return Ok((state, nav));
    }

    if let Ok(parsed) = Url::parse(&normalized) {
      let _ = eval_js_with_timeout(
        &wv,
        "try { window.__openBrowserLeavingPage = true; } catch (_) {}",
        300,
      )
      .await;
      let _ = wv.navigate(parsed);
    }

    let nav_status =
      Self::wait_for_navigation_settlement(manager_arc, space_id, tab_id, &wv, &normalized).await;

    let state = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      tab.to_state()
    };

    Ok((state, nav_status))
  }

  async fn wait_for_navigation_settlement(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    wv: &tauri::Webview,
    requested_url: &str,
  ) -> NavigationStatus {
    let start = tokio::time::Instant::now();
    let max_wait = tokio::time::Duration::from_millis(8000);

    // Give the webview a brief moment to start loading
    tokio::time::sleep(tokio::time::Duration::from_millis(120)).await;

    let probe_script = r#"
      JSON.stringify((function() {
        try {
          const href = String(location.href || '');
          const title = String(document.title || '');
          const readyState = String(document.readyState || '');
          let httpStatus = null;
          try {
            const navEntries = performance.getEntriesByType('navigation');
            if (navEntries && navEntries.length > 0 && typeof navEntries[0].responseStatus === 'number' && navEntries[0].responseStatus > 0) {
              httpStatus = navEntries[0].responseStatus;
            }
          } catch (_) {}

          const bodyText = (document.body ? (document.body.innerText || '') : (document.documentElement ? (document.documentElement.innerText || '') : '')).slice(0, 4000);
          let errorCode = null;

          const errNode = document.querySelector('.error-code, #error-code, [id*="error-code"]');
          if (errNode) {
            const t = (errNode.innerText || errNode.textContent || '').trim();
            if (t) errorCode = t;
          }
          if (!errorCode) {
            const match = bodyText.match(/\b((?:NET::|net::)?ERR_[A-Z0-9_]+)\b/);
            if (match) errorCode = match[1];
          }
          if (!errorCode && window.loadTimeData && window.loadTimeData.data_ && window.loadTimeData.data_.errorCode) {
            errorCode = String(window.loadTimeData.data_.errorCode);
          }

          const isErrorUrl = href.startsWith('chrome-error://') ||
            href.startsWith('edge-error://') ||
            href.startsWith('about:neterror') ||
            href.startsWith('webkit-error:');

          const isCertPage = Boolean(
            window.certificateErrorPageController ||
            document.querySelector('#proceed-link, #details-button, .ssl-error, .interstitial-wrapper')
          );

          if ((isErrorUrl || isCertPage) && !errorCode) {
            errorCode = isCertPage ? 'NET::ERR_CERT_INVALID' : 'net::ERR_FAILED';
          }

          return {
            href,
            title,
            readyState,
            httpStatus,
            errorCode,
            isErrorUrl,
            isCertPage,
            leavingOldPage: Boolean(window.__openBrowserLeavingPage),
            bodyLen: bodyText.trim().length
          };
        } catch (e) {
          return { error: String(e) };
        }
      })())
    "#;

    let mut last_probe: Option<serde_json::Value> = None;

    while start.elapsed() < max_wait {
      let is_loading = {
        let mgr = manager_arc.lock().await;
        mgr
          .spaces
          .get(space_id)
          .and_then(|s| s.tabs.iter().find(|t| t.id == tab_id))
          .map(|t| t.loading)
          .unwrap_or(false)
      };

      if let Ok(val) = eval_json_with_timeout(wv, probe_script, 1200).await {
        let href = val.get("href").and_then(|v| v.as_str()).unwrap_or("");
        let ready = val.get("readyState").and_then(|v| v.as_str()).unwrap_or("");
        let is_err_url = val.get("isErrorUrl").and_then(|v| v.as_bool()).unwrap_or(false);
        let has_err_code = val.get("errorCode").and_then(|v| v.as_str()).is_some();
        let leaving_old_page = val.get("leavingOldPage").and_then(|v| v.as_bool()).unwrap_or(false);

        last_probe = Some(val.clone());

        if is_err_url || has_err_code {
          break;
        }

        let is_still_initial_blank = href.is_empty()
          || href == "about:blank"
          || href.contains("newtab.html");
        let is_waiting_for_transition = is_still_initial_blank || leaving_old_page;

        if !is_waiting_for_transition && (!is_loading || ready == "complete" || ready == "interactive") {
          break;
        }

        // If page load finished (or never started after 2.6s) and we never left the initial/previous page
        if is_waiting_for_transition && !is_loading && start.elapsed() >= tokio::time::Duration::from_millis(1200) {
          break;
        }
        if is_waiting_for_transition && start.elapsed() >= tokio::time::Duration::from_millis(2600) {
          break;
        }
      }

      tokio::time::sleep(tokio::time::Duration::from_millis(80)).await;
    }

    let _ = eval_js_with_timeout(wv, INIT_DIAGNOSTICS_SCRIPT, 800).await;

    let probe = last_probe.unwrap_or_else(|| serde_json::json!({}));
    let raw_href = probe.get("href").and_then(|v| v.as_str()).unwrap_or("");
    let raw_title = probe.get("title").and_then(|v| v.as_str()).unwrap_or("");
    let is_error_url = probe.get("isErrorUrl").and_then(|v| v.as_bool()).unwrap_or(false);
    let leaving_old_page = probe.get("leavingOldPage").and_then(|v| v.as_bool()).unwrap_or(false);
    let mut error_code = probe
      .get("errorCode")
      .and_then(|v| v.as_str())
      .map(|s| s.to_string());
    let http_status = probe
      .get("httpStatus")
      .and_then(|v| v.as_u64())
      .map(|n| n as u16);

    let stuck_on_blank = raw_href.is_empty()
      || raw_href == "about:blank"
      || raw_href.contains("newtab.html")
      || leaving_old_page;

    if stuck_on_blank && requested_url != "about:blank" && error_code.is_none() {
      error_code = Some("net::ERR_CONNECTION_FAILED".to_string());
      // Render an informative error view in the tab so snapshot and screenshot reflect the failed navigation
      let render_err_script = format!(
        r#"
        (function() {{
          try {{
            document.title = 'Error de conexión';
            const body = document.body || document.documentElement;
            if (body) {{
              while (body.firstChild) body.removeChild(body.firstChild);
              const wrap = document.createElement('main');
              wrap.style.cssText = 'font-family: system-ui, sans-serif; padding: 32px; color: #e6edf3; background: #101318; min-height: 100vh;';
              const h1 = document.createElement('h1');
              h1.textContent = 'No se pudo acceder a este sitio web';
              const pUrl = document.createElement('p');
              pUrl.textContent = 'URL solicitada: ' + {:?};
              const pCode = document.createElement('p');
              pCode.className = 'error-code';
              pCode.textContent = 'net::ERR_CONNECTION_FAILED';
              const btn = document.createElement('button');
              btn.textContent = 'Reintentar';
              btn.onclick = function() {{ location.href = {:?}; }};
              wrap.appendChild(h1);
              wrap.appendChild(pUrl);
              wrap.appendChild(pCode);
              wrap.appendChild(btn);
              body.appendChild(wrap);
            }}
          }} catch (_) {{}}
        }})()
        "#,
        requested_url, requested_url
      );
      let _ = eval_js_with_timeout(wv, &render_err_script, 800).await;
    }

    let ok = error_code.is_none()
      && !is_error_url
      && !stuck_on_blank
      && http_status.map_or(true, |s| s < 400);

    let effective_url = if is_error_url || stuck_on_blank {
      requested_url.to_string()
    } else if !raw_href.is_empty() {
      raw_href.to_string()
    } else {
      requested_url.to_string()
    };

    let effective_title = if !stuck_on_blank && !raw_title.trim().is_empty() && raw_title != "Nueva pestaña" {
      raw_title.trim().to_string()
    } else if let Some(ref code) = error_code {
      format!("Error de navegación ({})", code)
    } else {
      effective_url.clone()
    };

    {
      let mut mgr = manager_arc.lock().await;
      let mut space_name = "Agent space".to_string();
      if let Some(space) = mgr.spaces.get_mut(space_id) {
        space_name = space.name.clone();
        if let Some(tab) = space.tabs.iter_mut().find(|t| t.id == tab_id) {
          tab.loading = false;
          tab.url = effective_url.clone();
          tab.title = effective_title.clone();
          tab.error_code = error_code.clone();
          tab.http_status = http_status;
        }
      }
      let nav_action = crate::history::action_from_json(
        &serde_json::json!({ "type": "navigate", "url": effective_url }),
        Some(&effective_url),
        ok,
        error_code.as_deref(),
      );
      mgr.history.record_action(space_id, &space_name, nav_action);
      mgr.emit_state();
    }

    NavigationStatus {
      ok,
      requested_url: requested_url.to_string(),
      url: effective_url,
      title: effective_title,
      error_code,
      http_status,
    }
  }

  pub async fn go_back(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<(), String> {
    let (app_handle, label) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone())
    };
    if let Some(wv) = app_handle.get_webview(&label) {
      let _ = wv.eval("window.history.back()");
    }
    Ok(())
  }

  pub async fn go_forward(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<(), String> {
    let (app_handle, label) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone())
    };
    if let Some(wv) = app_handle.get_webview(&label) {
      let _ = wv.eval("window.history.forward()");
    }
    Ok(())
  }

  pub async fn reload(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<(), String> {
    let (app_handle, label, target_url, had_error, is_internal_new_tab) = {
      let mut mgr = manager_arc.lock().await;
      let space = mgr.spaces.get_mut(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter_mut().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      let target_url = tab
        .requested_url
        .clone()
        .filter(|u| !u.trim().is_empty() && u != "about:blank")
        .or_else(|| {
          if !tab.url.trim().is_empty() && tab.url != "about:blank" {
            Some(tab.url.clone())
          } else {
            None
          }
        });
      let had_error = tab.error_code.is_some();
      let is_internal = tab.internal_new_tab;
      if !is_internal {
        tab.loading = true;
        tab.error_code = None;
        tab.http_status = None;
      }
      let label = tab.label.clone();
      let app_handle = mgr.app_handle.clone();
      mgr.emit_state();
      (app_handle, label, target_url, had_error, is_internal)
    };

    if is_internal_new_tab {
      if let Some(wv) = app_handle.get_webview(&label) {
        let _ = wv.reload();
      }
      return Ok(());
    }

    let Some(wv) = app_handle.get_webview(&label) else {
      return Err("Webview de la pestaña no disponible".into());
    };

    // If the tab previously rendered a local error view or sits on an internal error/blank URL,
    // re-navigate cleanly to the target URL instead of reloading the error document.
    let current_wv_url = wv.url().map(|u| u.to_string()).unwrap_or_default();
    let needs_full_renavigate = had_error
      || current_wv_url.is_empty()
      || current_wv_url == "about:blank"
      || current_wv_url.starts_with("chrome-error://")
      || current_wv_url.starts_with("edge-error://")
      || current_wv_url.starts_with("data:");

    if needs_full_renavigate {
      if let Some(ref target) = target_url {
        let _ = Self::navigate_internal(manager_arc, space_id, tab_id, target, false).await?;
        return Ok(());
      }
    }

    // Perform a real cache-bypassing reload on WebView2 via CDP Page.reload (falling back to native Reload)
    #[cfg(target_os = "windows")]
    {
      let (tx, rx) = std::sync::mpsc::sync_channel::<bool>(1);
      let dispatched = wv.with_webview(move |platform_wv| unsafe {
        if let Ok(core) = platform_wv.controller().CoreWebView2() {
          let method: Vec<u16> = "Page.reload\0".encode_utf16().collect();
          let params: Vec<u16> = "{\"ignoreCache\":true}\0".encode_utf16().collect();
          let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(
            Box::new(|_, _| Ok(())),
          );
          let cdp_ok = core
            .CallDevToolsProtocolMethod(
              windows::core::PCWSTR(method.as_ptr()),
              windows::core::PCWSTR(params.as_ptr()),
              &handler,
            )
            .is_ok();
          if !cdp_ok {
            let _ = core.Reload();
          }
          let _ = tx.send(true);
        } else {
          let _ = tx.send(false);
        }
      });
      if dispatched.is_err() || rx.recv_timeout(std::time::Duration::from_millis(500)).unwrap_or(false) == false {
        if wv.reload().is_err() {
          let _ = wv.eval("window.location.reload()");
        }
      }
    }

    #[cfg(not(target_os = "windows"))]
    {
      if wv.reload().is_err() {
        let _ = wv.eval("window.location.reload()");
      }
    }

    // Safety fallback so the spinner never gets stuck if a page aborts reload (e.g. beforeunload)
    let mgr_fallback = manager_arc.clone();
    let sid_owned = space_id.to_string();
    let tid_owned = tab_id.to_string();
    let label_owned = label.clone();
    tauri::async_runtime::spawn(async move {
      tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
      let mut mgr = mgr_fallback.lock().await;
      let mut changed = false;
      if let Some(space) = mgr.spaces.get_mut(&sid_owned) {
        if let Some(tab) = space.tabs.iter_mut().find(|t| t.id == tid_owned) {
          if tab.loading {
            tab.loading = false;
            changed = true;
          }
        }
      }
      if changed {
        crate::pip::notify_tab_navigated(&label_owned);
        mgr.emit_state();
      }
    });

    Ok(())
  }

  pub fn on_tab_title_changed(&mut self, tab_id: &str, title: String) {
    let trimmed = title.trim();
    if trimmed.is_empty() {
      return;
    }
    for space in self.spaces.values_mut() {
      for tab in &mut space.tabs {
        if tab.id == tab_id {
          if !tab.internal_new_tab {
            tab.title = trimmed.to_string();
          }
          self.emit_state();
          return;
        }
      }
    }
  }

  pub fn on_tab_page_load(&mut self, tab_id: &str, url: String, loading: bool) {
    for space in self.spaces.values_mut() {
      let locked = space.is_agent_locked();
      let brand = space.agent_brand.clone();
      for tab in &mut space.tabs {
        if tab.id == tab_id {
          tab.loading = loading;
          if !loading && !tab.internal_new_tab {
            let is_err_or_blank = url.starts_with("chrome-error://")
              || url.starts_with("edge-error://")
              || url == "about:blank"
              || url.contains("newtab.html");
            if !is_err_or_blank {
              tab.url = url;
            }
          }
          if !loading && locked {
            sync_lock_overlay_for_webview(&self.app_handle, &tab.label, true, &brand);
          }
          if !loading {
            crate::pip::notify_tab_navigated(&tab.label);
          }
          self.emit_state();
          return;
        }
      }
    }
  }

  pub async fn snapshot(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<serde_json::Value, String> {
    Self::snapshot_with_options(manager_arc, space_id, tab_id, SnapshotOptions::default()).await
  }

  pub async fn snapshot_with_options(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    options: SnapshotOptions,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label, fallback_url, fallback_title, stored_error_code, stored_http_status) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (
        mgr.app_handle.clone(),
        tab.label.clone(),
        tab.url.clone(),
        tab.title.clone(),
        tab.error_code.clone(),
        tab.http_status,
      )
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview de la pestaña no disponible")?;

    let _ = eval_js_with_timeout(&wv, INIT_DIAGNOSTICS_SCRIPT, 800).await;

    let opts_json = serde_json::to_string(&serde_json::json!({
      "selector": options.selector,
      "role": options.role,
      "offset": options.offset.unwrap_or(0),
      "limit": options.limit.unwrap_or(180).clamp(1, 500),
      "includeTables": options.include_tables.unwrap_or(true),
      "maxTableRows": options.max_table_rows.unwrap_or(50).clamp(1, 500),
      "tableRowOffset": options.table_row_offset.unwrap_or(0),
    }))
    .unwrap_or_else(|_| "{}".to_string());

    let script = format!(
      r#"
      JSON.stringify((function() {{
        const opts = {};
        const refs = new Map();
        const elToRef = new WeakMap();
        window.__openBrowserAgentRefs = refs;
        let nextRef = 1;

        let root = document;
        if (opts.selector) {{
          root = document.querySelector(opts.selector);
          if (!root) {{
            return {{
              ok: false,
              error: 'No se encontró ningún elemento para el selector: ' + opts.selector
            }};
          }}
        }}

        const visible = (el) => {{
          if (!el || typeof el.getBoundingClientRect !== 'function') return false;
          const rect = el.getBoundingClientRect();
          const style = getComputedStyle(el);
          return rect.width > 0 && rect.height > 0 && style.display !== 'none' &&
            style.visibility !== 'hidden' && style.opacity !== '0';
        }};

        const cleanText = (str, maxLen = 240) =>
          String(str || '').replace(/\s+/g, ' ').trim().slice(0, maxLen);

        const text = (el) => cleanText(
          el.getAttribute('aria-label') || el.innerText || el.textContent ||
          el.value || el.getAttribute('placeholder') || el.getAttribute('alt') ||
          el.getAttribute('title') || ''
        );

        const role = (el) => {{
          if (el.getAttribute('role')) return el.getAttribute('role');
          const tag = el.tagName.toLowerCase();
          if (tag === 'a') return 'link';
          if (tag === 'button' || tag === 'summary') return 'button';
          if (tag === 'textarea') return 'textbox';
          if (tag === 'select') return 'combobox';
          if (tag === 'th') return 'columnheader';
          if (tag === 'input') {{
            const type = (el.getAttribute('type') || 'text').toLowerCase();
            if (type === 'checkbox') return 'checkbox';
            if (type === 'radio') return 'radio';
            if (type === 'submit' || type === 'button' || type === 'reset') return 'button';
            return 'textbox';
          }}
          if (el.hasAttribute('hx-get') || el.hasAttribute('hx-post') || el.hasAttribute('hx-put') || el.hasAttribute('hx-delete') || el.hasAttribute('onclick')) {{
            return 'button';
          }}
          return 'generic';
        }};

        const candidateSelector = [
          'a[href]',
          'button',
          'input:not([type="hidden"])',
          'textarea',
          'select',
          'summary',
          '[role="button"]',
          '[role="link"]',
          '[role="checkbox"]',
          '[role="radio"]',
          '[role="tab"]',
          '[role="menuitem"]',
          '[role="option"]',
          '[role="switch"]',
          '[role="columnheader"]',
          '[contenteditable="true"]',
          '[hx-get]',
          '[hx-post]',
          '[hx-put]',
          '[hx-delete]',
          'th[onclick]',
          'tr[onclick]'
        ].join(',');

        const allCandidates = Array.from(root.querySelectorAll(candidateSelector)).filter(visible);
        const allItems = [];

        for (const el of allCandidates) {{
          const ref = 'e' + nextRef++;
          refs.set(ref, el);
          elToRef.set(el, ref);
          const itemRole = role(el);
          const name = text(el) || '(sin nombre)';
          const href = el instanceof HTMLAnchorElement && el.href ? ' -> ' + el.href : '';
          let value = '';
          if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {{
            if (el.type === 'checkbox' || el.type === 'radio') {{
              value = ' checked=' + Boolean(el.checked);
            }} else {{
              value = ' value=' + JSON.stringify((el.value || '').slice(0, 100));
            }}
          }} else if (el instanceof HTMLSelectElement) {{
            const selectedText = el.options && el.selectedIndex >= 0 ? (el.options[el.selectedIndex]?.text || el.value) : el.value;
            value = ' value=' + JSON.stringify((selectedText || '').slice(0, 100));
          }}
          allItems.push({{
            role: itemRole,
            line: itemRole + ' ' + JSON.stringify(name) + ' [ref=' + ref + ']' + href + value
          }});
        }}

        const filteredItems = opts.role
          ? allItems.filter((item) => item.role.toLowerCase() === String(opts.role).toLowerCase())
          : allItems;

        const offset = Math.max(0, Number(opts.offset) || 0);
        const limit = Math.max(1, Number(opts.limit) || 180);
        const pagedRows = filteredItems.slice(offset, offset + limit).map((item) => item.line);

        // Extract structured tables (#6)
        const tables = [];
        if (opts.includeTables !== false) {{
          const tableSelector = 'table, [role="table"], [role="grid"]';
          const tableNodes = [];
          if (root.matches && root.matches(tableSelector) && visible(root)) {{
            tableNodes.push(root);
          }}
          tableNodes.push(...Array.from(root.querySelectorAll(tableSelector)).filter(visible));

          const formatCell = (cell) => {{
            const baseText = cleanText(cell.innerText || cell.textContent || '', 200);
            const cellRefs = [];
            if (elToRef.has(cell)) {{
              cellRefs.push(elToRef.get(cell));
            }}
            const interactiveChildren = cell.querySelectorAll(candidateSelector);
            for (const child of interactiveChildren) {{
              if (elToRef.has(child)) {{
                const r = elToRef.get(child);
                if (!cellRefs.includes(r)) cellRefs.push(r);
              }}
            }}
            if (cellRefs.length > 0) {{
              return (baseText ? baseText + ' ' : '') + '[' + cellRefs.map((r) => 'ref=' + r).join(', ') + ']';
            }}
            return baseText;
          }};

          const rowOffset = Math.max(0, Number(opts.tableRowOffset) || 0);
          const maxRows = Math.max(1, Number(opts.maxTableRows) || 50);

          for (const tbl of tableNodes.slice(0, 20)) {{
            let headers = [];
            const theadCells = Array.from(tbl.querySelectorAll('thead tr th, thead tr td, [role="columnheader"]')).filter(visible);
            let headerRowEl = null;

            if (theadCells.length > 0) {{
              headers = theadCells.map(formatCell);
            }} else {{
              const firstRow = tbl.querySelector('tr, [role="row"]');
              if (firstRow) {{
                const ths = Array.from(firstRow.querySelectorAll('th, [role="columnheader"]')).filter(visible);
                if (ths.length > 0) {{
                  headers = ths.map(formatCell);
                  headerRowEl = firstRow;
                }}
              }}
            }}

            const allTrs = Array.from(tbl.querySelectorAll('tbody tr, tr, [role="row"]'))
              .filter((tr) => visible(tr) && tr !== headerRowEl && !tr.closest('thead'));

            // Deduplicate nested or repeated tr references
            const uniqueTrs = [];
            const seenTr = new Set();
            for (const tr of allTrs) {{
              if (!seenTr.has(tr)) {{
                seenTr.add(tr);
                const cells = Array.from(tr.querySelectorAll(':scope > td, :scope > th, [role="cell"], [role="gridcell"]'));
                if (cells.length > 0) {{
                  uniqueTrs.push(cells.map(formatCell));
                }}
              }}
            }}

            const slicedRows = uniqueTrs.slice(rowOffset, rowOffset + maxRows);
            const caption = cleanText(
              (tbl.caption && tbl.caption.innerText) || tbl.getAttribute('aria-label') || tbl.id || '',
              120
            );

            if (headers.length > 0 || uniqueTrs.length > 0) {{
              tables.push({{
                ...(caption ? {{ caption }} : {{}}),
                headers,
                rows: slicedRows,
                totalRows: uniqueTrs.length,
                rowOffset,
                truncated: (rowOffset + slicedRows.length) < uniqueTrs.length
              }});
            }}
          }}
        }}

        const textBlocks = Array.from(root.querySelectorAll(
          'h1,h2,h3,h4,h5,h6,p,li,dt,dd,blockquote,summary,[role="alert"],[role="status"],.error-code'
        ))
          .filter((el) => visible(el) && !el.closest('table'))
          .slice(0, 120)
          .map((el) => el.tagName.toLowerCase() + ': ' + cleanText(el.innerText || el.textContent || '', 280))
          .filter((line) => line.length > 4);

        const diag = window.__openBrowserDiag || {{}};
        const consoleLogs = Array.isArray(diag.consoleLogs) ? diag.consoleLogs : [];
        const consoleErrors = consoleLogs.filter((l) => l.level === 'error').slice(-10);
        const netReqs = Array.isArray(diag.networkRequests) ? diag.networkRequests : [];
        let resourceCount = netReqs.length;
        try {{
          const perfRes = performance.getEntriesByType('resource');
          if (perfRes && perfRes.length > resourceCount) resourceCount = perfRes.length;
        }} catch (_) {{}}

        let httpStatus = null;
        try {{
          const navEntries = performance.getEntriesByType('navigation');
          if (navEntries && navEntries.length > 0 && typeof navEntries[0].responseStatus === 'number' && navEntries[0].responseStatus > 0) {{
            httpStatus = navEntries[0].responseStatus;
          }}
        }} catch (_) {{}}

        let errorCode = null;
        const errEl = document.querySelector('.error-code, #error-code');
        if (errEl) {{
          const t = cleanText(errEl.innerText || errEl.textContent || '', 120);
          if (t) errorCode = t;
        }}
        if (!errorCode && (location.href.startsWith('chrome-error://') || window.certificateErrorPageController)) {{
          const bodyStr = (document.body ? document.body.innerText : '') || '';
          const m = bodyStr.match(/\b((?:NET::|net::)?ERR_[A-Z0-9_]+)\b/);
          errorCode = m ? m[1] : 'NET::ERR_CERT_OR_NAVIGATION';
        }}

        return {{
          ok: true,
          title: document.title || '',
          url: location.href || '',
          httpStatus,
          errorCode,
          elements: pagedRows,
          totalElements: filteredItems.length,
          offset,
          limit,
          truncated: (offset + pagedRows.length) < filteredItems.length,
          tables,
          text: textBlocks,
          consoleErrors,
          networkRequestsCount: resourceCount,
          inFlightRequests: (diag.inFlightRequests || 0) + (diag.htmxInFlight || 0),
          domMutations: diag.mutationCount || 0
        }};
      }})())
      "#,
      opts_json
    );

    let parsed = match eval_json_with_timeout(&wv, &script, 5000).await {
      Ok(val) => val,
      Err(err) => {
        return Ok(serde_json::json!({
          "title": fallback_title,
          "url": fallback_url,
          "errorCode": stored_error_code.unwrap_or_else(|| "ERR_PAGE_UNRESPONSIVE".to_string()),
          "httpStatus": stored_http_status,
          "elements": [],
          "tables": [],
          "text": [format!("error: {}", err)],
          "truncated": false,
          "consoleErrors": [],
          "networkRequestsCount": 0
        }));
      }
    };

    if parsed.get("ok").and_then(|v| v.as_bool()) == Some(false) {
      let err_msg = parsed
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("Error generando snapshot");
      return Err(err_msg.to_string());
    }

    // Live sync title and url back to TabState (#11)
    let live_title = parsed.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let live_url = parsed.get("url").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let live_err = parsed.get("errorCode").and_then(|v| v.as_str()).map(|s| s.to_string());
    let live_status = parsed.get("httpStatus").and_then(|v| v.as_u64()).map(|n| n as u16);

    let (effective_url, effective_title) = {
      let mut mgr = manager_arc.lock().await;
      let mut eff_url = fallback_url;
      let mut eff_title = fallback_title;
      if let Some(space) = mgr.spaces.get_mut(space_id) {
        if let Some(tab) = space.tabs.iter_mut().find(|t| t.id == tab_id) {
          if tab.internal_new_tab {
            eff_url = "about:blank".to_string();
            eff_title = "Nueva pestaña".to_string();
          } else {
            let is_internal_err = live_url.starts_with("chrome-error://")
              || live_url.starts_with("edge-error://")
              || live_url == "about:blank"
              || live_url.contains("newtab.html");
            if !live_url.is_empty() && !is_internal_err {
              tab.url = live_url.clone();
              eff_url = live_url;
            }
            if !live_title.is_empty() {
              tab.title = live_title.clone();
              eff_title = live_title;
            }
            if live_err.is_some() {
              tab.error_code = live_err.clone();
            }
            if live_status.is_some() {
              tab.http_status = live_status;
            }
          }
        }
      }
      mgr.emit_state();
      (eff_url, eff_title)
    };

    let mut result_obj = parsed;
    if let Some(map) = result_obj.as_object_mut() {
      map.remove("ok");
      map.insert("url".to_string(), serde_json::json!(effective_url));
      map.insert("title".to_string(), serde_json::json!(effective_title));
      if map.get("errorCode").and_then(|v| v.as_str()).is_none() {
        if let Some(code) = stored_error_code {
          map.insert("errorCode".to_string(), serde_json::json!(code));
        }
      }
    }

    Ok(result_obj)
  }

  pub async fn extract(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    options: ExtractOptions,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone())
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview no disponible")?;

    let opts_json = serde_json::to_string(&serde_json::json!({
      "selector": options.selector,
      "limit": options.limit.unwrap_or(50).clamp(1, 500),
      "offset": options.offset.unwrap_or(0),
      "includeAttributes": options.include_attributes.unwrap_or(false),
    }))
    .unwrap_or_else(|_| "{}".to_string());

    let script = format!(
      r#"
      JSON.stringify((function() {{
        const opts = {};
        const cleanText = (str, maxLen = 500) =>
          String(str || '').replace(/\s+/g, ' ').trim().slice(0, maxLen);

        let nodes;
        try {{
          nodes = Array.from(document.querySelectorAll(opts.selector));
        }} catch (e) {{
          return {{ ok: false, error: 'Selector CSS inválido: ' + opts.selector }};
        }}

        const totalMatches = nodes.length;
        const offset = Math.max(0, Number(opts.offset) || 0);
        const limit = Math.max(1, Number(opts.limit) || 50);
        const sliced = nodes.slice(offset, offset + limit);

        const items = sliced.map((el, i) => {{
          const tag = el.tagName.toLowerCase();
          if (tag === 'table') {{
            const headers = Array.from(el.querySelectorAll('thead th, thead td'))
              .map((c) => cleanText(c.innerText || c.textContent, 200));
            const rows = Array.from(el.querySelectorAll('tbody tr, tr'))
              .filter((tr) => !tr.closest('thead'))
              .map((tr) => Array.from(tr.querySelectorAll(':scope > td, :scope > th')).map((c) => cleanText(c.innerText || c.textContent, 200)))
              .filter((r) => r.length > 0);
            return {{
              index: offset + i,
              tag,
              headers,
              rows: rows.slice(0, limit),
              totalRows: rows.length
            }};
          }}
          if (tag === 'tr') {{
            const cells = Array.from(el.querySelectorAll(':scope > td, :scope > th'))
              .map((c) => cleanText(c.innerText || c.textContent, 240));
            return {{
              index: offset + i,
              tag,
              cells
            }};
          }}

          const entry = {{
            index: offset + i,
            tag,
            text: cleanText(el.innerText || el.textContent || '', 600)
          }};
          if (el instanceof HTMLAnchorElement && el.href) entry.href = el.href;
          if ('value' in el && el.value !== undefined && el.value !== '') entry.value = String(el.value).slice(0, 200);
          if (opts.includeAttributes && el.attributes) {{
            const attrs = {{}};
            for (const attr of Array.from(el.attributes)) {{
              attrs[attr.name] = attr.value.slice(0, 200);
            }}
            entry.attributes = attrs;
          }}
          return entry;
        }});

        return {{
          ok: true,
          url: location.href,
          title: document.title,
          selector: opts.selector,
          totalMatches,
          offset,
          limit,
          truncated: (offset + items.length) < totalMatches,
          items
        }};
      }})())
      "#,
      opts_json
    );

    let mut val = eval_json_async(&wv, &script).await?;
    if val.get("ok").and_then(|v| v.as_bool()) == Some(false) {
      let err_msg = val
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("Error extrayendo nodos");
      return Err(err_msg.to_string());
    }
    if let Some(map) = val.as_object_mut() {
      map.remove("ok");
    }
    Ok(val)
  }

  pub async fn run_actions(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    actions: serde_json::Value,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label, space_name, tab_url) = {
      let mut mgr = manager_arc.lock().await;
      if let Some(space) = mgr.spaces.get_mut(space_id) {
        space.busy_count += 1;
      }
      mgr.mark_agent_activity(space_id, None);
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone(), space.name.clone(), tab.url.clone())
    };

    let actions_list = actions.as_array().cloned().unwrap_or_default();
    let wv = app_handle.get_webview(&label).ok_or("Webview de la pestaña no disponible")?;
    let fast = std::env::var("OPEN_BROWSER_FAST_ACTIONS").as_deref() == Ok("1");

    let mut results = Vec::new();
    let mut needs_settle = false;
    let mut action_error: Option<String> = None;
    let mut recorded_actions: Vec<crate::history::HistoryAction> = Vec::new();

    for action in actions_list {
      let action_type = action.get("type").and_then(|v| v.as_str()).unwrap_or("");
      match action_type {
        "click" | "fill" | "press" | "hover" | "scroll" | "proceed_unsafe" => {
          match execute_visual_action(&wv, &action, fast).await {
            Ok(res) => {
              results.push(res);
              recorded_actions.push(crate::history::action_from_json(&action, Some(&tab_url), true, None));
              if action_type == "click" || action_type == "fill" || action_type == "press" || action_type == "proceed_unsafe" {
                needs_settle = true;
              }
            }
            Err(err) => {
              recorded_actions.push(crate::history::action_from_json(&action, Some(&tab_url), false, Some(&err)));
              action_error = Some(err);
              break;
            }
          }
        }

        "navigate" => {
          if let Some(target) = action.get("url").and_then(|v| v.as_str()) {
            match Self::navigate_with_status(manager_arc, space_id, tab_id, target).await {
              Ok((_tab, nav)) => {
                results.push(serde_json::json!({
                  "navigated": target,
                  "ok": nav.ok,
                  "url": nav.url,
                  "errorCode": nav.error_code,
                  "httpStatus": nav.http_status
                }));
                needs_settle = false;
              }
              Err(err) => {
                recorded_actions.push(crate::history::action_from_json(&action, Some(target), false, Some(&err)));
                action_error = Some(err);
                break;
              }
            }
          }
        }

        "back" => {
          let _ = Self::go_back(manager_arc, space_id, tab_id).await;
          needs_settle = true;
          results.push(serde_json::json!({ "ok": true }));
          recorded_actions.push(crate::history::action_from_json(&action, Some(&tab_url), true, None));
        }

        "forward" => {
          let _ = Self::go_forward(manager_arc, space_id, tab_id).await;
          needs_settle = true;
          results.push(serde_json::json!({ "ok": true }));
          recorded_actions.push(crate::history::action_from_json(&action, Some(&tab_url), true, None));
        }

        "reload" => {
          let _ = Self::reload(manager_arc, space_id, tab_id).await;
          needs_settle = true;
          results.push(serde_json::json!({ "ok": true }));
          recorded_actions.push(crate::history::action_from_json(&action, Some(&tab_url), true, None));
        }

        "wait" => {
          let until = action.get("until").and_then(|v| v.as_str());
          let selector = action.get("selector").and_then(|v| v.as_str());
          let default_ms = if until.is_some() || selector.is_some() { 5000 } else { 500 };
          let ms = action
            .get("ms")
            .or_else(|| action.get("durationMs"))
            .or_else(|| action.get("timeoutMs"))
            .and_then(|v| v.as_u64())
            .unwrap_or(default_ms)
            .min(15000);

          let wait_res = wait_for_condition(&wv, ms, until, selector).await;
          needs_settle = false;
          results.push(wait_res);
          recorded_actions.push(crate::history::action_from_json(&action, Some(&tab_url), true, None));
        }

        _ => {}
      }
    }

    if needs_settle && action_error.is_none() {
      settle_after_interaction(&wv).await;
    }

    {
      let mut mgr = manager_arc.lock().await;
      for act in recorded_actions {
        mgr.history.record_action(space_id, &space_name, act);
      }
      if let Some(space) = mgr.spaces.get_mut(space_id) {
        if space.busy_count > 0 {
          space.busy_count -= 1;
        }
        space.last_agent_activity_ms = now_ms();
      }
      mgr.emit_state();
    }

    if let Some(err) = action_error {
      return Err(err);
    }

    let snapshot = Self::snapshot(manager_arc, space_id, tab_id)
      .await
      .unwrap_or_else(|_| serde_json::json!({}));

    Ok(serde_json::json!({
      "results": results,
      "snapshot": snapshot,
    }))
  }

  pub async fn get_html(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    options: GetHtmlOptions,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone())
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview no disponible")?;

    let opts_json = serde_json::to_string(&serde_json::json!({
      "ref": options.ref_id,
      "selector": options.selector,
      "maxChars": options.max_chars.unwrap_or(20000).clamp(100, 200000),
      "offset": options.offset.unwrap_or(0),
      "textOnly": options.text_only.unwrap_or(false),
    }))
    .unwrap_or_else(|_| "{}".to_string());

    let script = format!(
      r#"
      JSON.stringify((function() {{
        const opts = {};
        let target = null;

        if (opts.ref) {{
          target = window.__openBrowserAgentRefs?.get(opts.ref) || null;
          if (!target || !target.isConnected) {{
            return {{
              ok: false,
              error: "El ref '" + opts.ref + "' expiró o el elemento ya no está en el DOM. Vuelve a tomar un browser_snapshot."
            }};
          }}
        }} else if (opts.selector) {{
          try {{
            target = document.querySelector(opts.selector);
          }} catch (e) {{
            return {{
              ok: false,
              error: "Selector CSS inválido: " + opts.selector
            }};
          }}
          if (!target) {{
            return {{
              ok: false,
              error: "No se encontró ningún elemento para el selector: " + opts.selector
            }};
          }}
        }} else {{
          target = document.documentElement || document.body;
        }}

        if (!target) {{
          return {{
            ok: false,
            error: "El documento aún no tiene contenido DOM disponible."
          }};
        }}

        let rawContent = '';
        if (opts.textOnly) {{
          rawContent = String(target.innerText || target.textContent || '');
        }} else {{
          rawContent = String(target.outerHTML || '');
        }}

        rawContent = rawContent.replace(/\r\n/g, '\n');
        const totalChars = rawContent.length;
        const offset = Math.max(0, Number(opts.offset) || 0);
        const maxChars = Math.max(100, Number(opts.maxChars) || 20000);
        const slice = rawContent.slice(offset, offset + maxChars);

        return {{
          ok: true,
          url: location.href,
          title: document.title,
          ref: opts.ref || null,
          selector: opts.selector || null,
          textOnly: Boolean(opts.textOnly),
          totalChars,
          offset,
          maxChars,
          truncated: (offset + slice.length) < totalChars,
          html: slice
        }};
      }})())
      "#,
      opts_json
    );

    let mut val = eval_json_async(&wv, &script).await?;
    if val.get("ok").and_then(|v| v.as_bool()) == Some(false) {
      let err_msg = val
        .get("error")
        .and_then(|v| v.as_str())
        .unwrap_or("No se pudo obtener el HTML solicitado.");
      return Err(err_msg.to_string());
    }

    if let Some(map) = val.as_object_mut() {
      map.remove("ok");
    }

    Ok(val)
  }

  pub async fn get_console_logs(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    limit: Option<usize>,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone())
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview no disponible")?;
    let max = limit.unwrap_or(100).clamp(1, 200);
    let script = format!(
      r#"
      JSON.stringify((function() {{
        const logs = window.__openBrowserDiag?.consoleLogs || [];
        return {{ logs: logs.slice(-{}) }};
      }})())
      "#,
      max
    );
    match eval_json_with_timeout(&wv, &script, 3000).await {
      Ok(val) => Ok(val),
      Err(_) => Ok(serde_json::json!({ "logs": [] })),
    }
  }

  pub async fn get_network_requests(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    limit: Option<usize>,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (mgr.app_handle.clone(), tab.label.clone())
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview no disponible")?;
    let max = limit.unwrap_or(100).clamp(1, 200);
    let script = format!(
      r#"
      JSON.stringify((function() {{
        const diag = window.__openBrowserDiag || {{}};
        const tracked = Array.isArray(diag.networkRequests) ? diag.networkRequests.slice() : [];
        const seenUrls = new Set(tracked.map((r) => r.url));
        try {{
          const navEntries = performance.getEntriesByType('navigation') || [];
          for (const n of navEntries) {{
            if (n.name && !seenUrls.has(n.name)) {{
              tracked.unshift({{
                id: 0,
                method: 'GET',
                url: n.name,
                resourceType: 'document',
                status: n.responseStatus || 200,
                ok: !n.responseStatus || (n.responseStatus >= 200 && n.responseStatus < 400),
                durationMs: Math.round(n.duration || 0),
                timestamp: Math.round(performance.timeOrigin + (n.startTime || 0))
              }});
              seenUrls.add(n.name);
            }}
          }}
          const resEntries = performance.getEntriesByType('resource') || [];
          for (const r of resEntries.slice(-100)) {{
            if (r.name && !seenUrls.has(r.name)) {{
              tracked.push({{
                url: r.name,
                method: 'GET',
                resourceType: r.initiatorType || 'resource',
                status: r.responseStatus || 200,
                durationMs: Math.round(r.duration || 0),
                timestamp: Math.round(performance.timeOrigin + (r.startTime || 0))
              }});
              seenUrls.add(r.name);
            }}
          }}
        }} catch (_) {{}}
        return {{
          inFlightRequests: (diag.inFlightRequests || 0) + (diag.htmxInFlight || 0),
          requests: tracked.slice(-{})
        }};
      }})())
      "#,
      max
    );
    match eval_json_with_timeout(&wv, &script, 3000).await {
      Ok(val) => Ok(val),
      Err(_) => Ok(serde_json::json!({ "requests": [], "inFlightRequests": 0 })),
    }
  }

  pub async fn screenshot(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
  ) -> Result<serde_json::Value, String> {
    let (app_handle, label, tab_url, tab_title, tab_err, fallback_log_w, fallback_log_h) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      let (win_w, win_h, _) = mgr.last_valid_window_metrics();
      let (fw, fh) = if let Some(ref vp) = space.viewport {
        (vp.width, (vp.height - vp.top_inset - vp.bottom_inset).max(160.0))
      } else {
        (win_w.max(320.0), (win_h - TOOLBAR_HEIGHT).max(200.0))
      };
      (
        mgr.app_handle.clone(),
        tab.label.clone(),
        tab.url.clone(),
        tab.title.clone(),
        tab.error_code.clone(),
        fw,
        fh,
      )
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview no disponible")?;

    // Try native GPU-composited compact JPEG capture on Windows (WebView2 CDP) first:
    // downscaled to <= 800px long edge @ JPEG quality 55 to minimize vision token cost
    // while preserving WebGL/WASM/Shadow DOM/CSS fidelity.
    #[cfg(target_os = "windows")]
    {
      if let Some(native_shot) =
        capture_windows_cdp_screenshot(&wv, fallback_log_w, fallback_log_h).await
      {
        if let Some(data_url) = native_shot.get("dataUrl").and_then(|v| v.as_str()) {
          Self::record_screenshot_history(manager_arc, space_id, &tab_url, data_url).await;
        }
        return Ok(native_shot);
      }
    }

    // Try native WebKitGTK compact JPEG snapshot on Linux when the webview is visible
    #[cfg(target_os = "linux")]
    {
      let _ = (fallback_log_w, fallback_log_h);
      if let Some(native_shot) = capture_linux_webkit_screenshot(&wv).await {
        if let Some(data_url) = native_shot.get("dataUrl").and_then(|v| v.as_str()) {
          Self::record_screenshot_history(manager_arc, space_id, &tab_url, data_url).await;
        }
        return Ok(native_shot);
      }
    }

    #[cfg(not(any(target_os = "windows", target_os = "linux")))]
    let _ = (fallback_log_w, fallback_log_h);

    // Cross-platform DOM-to-Canvas visual rasterizer fallback (scaled to <= 800px compact JPEG)
    let script = r#"
      JSON.stringify((function() {
        try {
          const vw = Math.max(320, Math.min(2560, window.innerWidth || document.documentElement?.clientWidth || 1280));
          const vh = Math.max(240, Math.min(2000, window.innerHeight || document.documentElement?.clientHeight || 800));
          const maxDim = 800;
          const scale = Math.min(1, maxDim / Math.max(vw, vh));
          const canvas = document.createElement('canvas');
          canvas.width = Math.max(1, Math.round(vw * scale));
          canvas.height = Math.max(1, Math.round(vh * scale));
          const ctx = canvas.getContext('2d');
          ctx.scale(scale, scale);

          const isTransparent = (c) => !c || c === 'transparent' || c === 'rgba(0, 0, 0, 0)';

          const htmlBg = document.documentElement ? getComputedStyle(document.documentElement).backgroundColor : '';
          const bodyBg = document.body ? getComputedStyle(document.body).backgroundColor : '';
          ctx.fillStyle = !isTransparent(bodyBg) ? bodyBg : (!isTransparent(htmlBg) ? htmlBg : '#ffffff');
          ctx.fillRect(0, 0, vw, vh);

          const visible = (el) => {
            if (!el || el.nodeType !== 1) return false;
            if (el.id && el.id.startsWith('__open_browser')) return false;
            const style = getComputedStyle(el);
            if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) return false;
            const r = el.getBoundingClientRect();
            return r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < vh && r.left < vw;
          };

          const roundRectPath = (x, y, w, h, radius) => {
            const r = Math.max(0, Math.min(radius || 0, Math.min(w, h) / 2));
            ctx.beginPath();
            if (r > 0 && typeof ctx.roundRect === 'function') {
              ctx.roundRect(x, y, w, h, r);
            } else {
              ctx.rect(x, y, w, h);
            }
          };

          const allElements = Array.from(document.querySelectorAll('*')).filter(visible);

          for (const el of allElements) {
            const rect = el.getBoundingClientRect();
            const style = getComputedStyle(el);
            const radius = parseFloat(style.borderTopLeftRadius) || 0;

            // Paint background color
            if (!isTransparent(style.backgroundColor)) {
              ctx.save();
              roundRectPath(rect.left, rect.top, rect.width, rect.height, radius);
              ctx.fillStyle = style.backgroundColor;
              ctx.fill();
              ctx.restore();
            }

            // Paint borders
            const bwTop = parseFloat(style.borderTopWidth) || 0;
            const bwRight = parseFloat(style.borderRightWidth) || 0;
            const bwBottom = parseFloat(style.borderBottomWidth) || 0;
            const bwLeft = parseFloat(style.borderLeftWidth) || 0;
            if ((bwTop > 0 || bwRight > 0 || bwBottom > 0 || bwLeft > 0) && style.borderTopStyle !== 'none') {
              const bc = style.borderTopColor || style.borderColor;
              if (!isTransparent(bc)) {
                ctx.save();
                roundRectPath(rect.left, rect.top, rect.width, rect.height, radius);
                ctx.strokeStyle = bc;
                ctx.lineWidth = Math.max(1, Math.min(6, Math.max(bwTop, bwRight, bwBottom, bwLeft)));
                ctx.stroke();
                ctx.restore();
              }
            }

            // Paint images and canvases safely via untainted check
            const tag = el.tagName.toLowerCase();
            if (tag === 'img' && el.complete && el.naturalWidth > 0) {
              try {
                const testCanvas = document.createElement('canvas');
                testCanvas.width = 1;
                testCanvas.height = 1;
                const tctx = testCanvas.getContext('2d');
                tctx.drawImage(el, 0, 0, 1, 1);
                testCanvas.toDataURL();
                ctx.drawImage(el, rect.left, rect.top, rect.width, rect.height);
              } catch (_) {
                ctx.save();
                ctx.strokeStyle = '#8892b0';
                ctx.strokeRect(rect.left, rect.top, rect.width, rect.height);
                ctx.restore();
              }
            } else if (tag === 'canvas' && el.width > 0 && el.height > 0) {
              try {
                const testCanvas = document.createElement('canvas');
                testCanvas.width = 1;
                testCanvas.height = 1;
                const tctx = testCanvas.getContext('2d');
                tctx.drawImage(el, 0, 0, 1, 1);
                testCanvas.toDataURL();
                ctx.save();
                if (radius > 0) {
                  roundRectPath(rect.left, rect.top, rect.width, rect.height, radius);
                  ctx.clip();
                }
                ctx.drawImage(el, rect.left, rect.top, rect.width, rect.height);
                ctx.restore();
              } catch (_) {
                ctx.save();
                ctx.strokeStyle = '#8892b0';
                ctx.strokeRect(rect.left, rect.top, rect.width, rect.height);
                ctx.restore();
              }
            }

            // Paint input / textarea / select values
            if (tag === 'input' || tag === 'textarea' || tag === 'select') {
              const type = (el.getAttribute('type') || 'text').toLowerCase();
              if (type === 'checkbox' || type === 'radio') {
                ctx.save();
                ctx.strokeStyle = '#64748b';
                ctx.lineWidth = 1.5;
                ctx.strokeRect(rect.left + 2, rect.top + 2, rect.width - 4, rect.height - 4);
                if (el.checked) {
                  ctx.fillStyle = '#0284c7';
                  ctx.fillRect(rect.left + 5, rect.top + 5, Math.max(2, rect.width - 10), Math.max(2, rect.height - 10));
                }
                ctx.restore();
              } else if (type !== 'hidden') {
                let displayVal = '';
                if (tag === 'select') {
                  displayVal = el.options && el.selectedIndex >= 0 ? (el.options[el.selectedIndex]?.text || el.value) : el.value;
                } else if (type === 'password') {
                  displayVal = '•'.repeat((el.value || '').length);
                } else {
                  displayVal = el.value || el.getAttribute('placeholder') || '';
                }
                if (displayVal) {
                  ctx.save();
                  ctx.beginPath();
                  ctx.rect(rect.left + 4, rect.top, Math.max(0, rect.width - 8), rect.height);
                  ctx.clip();
                  ctx.font = `${style.fontWeight || '400'} ${style.fontSize || '14px'} ${style.fontFamily || 'sans-serif'}`;
                  ctx.fillStyle = el.value ? (style.color || '#111827') : '#9ca3af';
                  ctx.textBaseline = 'middle';
                  ctx.fillText(String(displayVal).slice(0, 120), rect.left + 8, rect.top + rect.height / 2);
                  ctx.restore();
                }
              }
            }
          }

          // Paint visible text nodes at their exact layout Range rects
          const rootNode = document.body || document.documentElement;
          if (rootNode) {
            const walker = document.createTreeWalker(rootNode, NodeFilter.SHOW_TEXT, null, false);
            let textNode;
            const range = document.createRange();
            while ((textNode = walker.nextNode())) {
              const raw = textNode.nodeValue;
              if (!raw || !raw.trim()) continue;
              const parent = textNode.parentElement;
              if (!parent || !visible(parent)) continue;
              const pTag = parent.tagName.toLowerCase();
              if (pTag === 'script' || pTag === 'style' || pTag === 'noscript' || pTag === 'select' || pTag === 'textarea') continue;

              const pStyle = getComputedStyle(parent);
              ctx.save();
              ctx.font = `${pStyle.fontStyle || 'normal'} ${pStyle.fontWeight || '400'} ${pStyle.fontSize || '14px'} ${pStyle.fontFamily || 'sans-serif'}`;
              ctx.fillStyle = pStyle.color || '#111827';
              ctx.textBaseline = 'top';

              try {
                range.selectNodeContents(textNode);
                const rects = range.getClientRects();
                const clean = raw.replace(/\s+/g, ' ').trim();
                if (rects.length === 1) {
                  const r = rects[0];
                  if (r.width > 0 && r.height > 0 && r.bottom > 0 && r.top < vh) {
                    ctx.fillText(clean, r.left, r.top + 1, r.width + 4);
                  }
                } else if (rects.length > 1) {
                  const pRect = parent.getBoundingClientRect();
                  const words = clean.split(' ');
                  let line = '';
                  let lineIdx = 0;
                  for (let i = 0; i < words.length && lineIdx < rects.length; i++) {
                    const test = line ? (line + ' ' + words[i]) : words[i];
                    const r = rects[lineIdx];
                    if (ctx.measureText(test).width > (r.width + 12) && line) {
                      if (r.bottom > 0 && r.top < vh) ctx.fillText(line, r.left, r.top + 1);
                      line = words[i];
                      lineIdx++;
                    } else {
                      line = test;
                    }
                  }
                  if (line && lineIdx < rects.length) {
                    const r = rects[lineIdx] || pRect;
                    if (r.bottom > 0 && r.top < vh) ctx.fillText(line, r.left, r.top + 1);
                  }
                }
              } catch (_) {}
              ctx.restore();
            }
          }

          const dataUrl = canvas.toDataURL('__MIME__', __QUALITY__);
          return {
            width: canvas.width,
            height: canvas.height,
            mimeType: '__MIME__',
            dataUrl: dataUrl,
            base64: dataUrl.split(',')[1] || ''
          };
        } catch(e) {
          return { error: String(e) };
        }
      })())
    "#.replace("__MIME__", "image/jpeg").replace("__QUALITY__", "0.55");

    match eval_json_with_timeout(&wv, &script, 6000).await {
      Ok(val) if val.get("base64").and_then(|v| v.as_str()).map_or(false, |s| !s.is_empty()) => {
        if let Some(data_url) = val.get("dataUrl").and_then(|v| v.as_str()) {
          Self::record_screenshot_history(manager_arc, space_id, &tab_url, data_url).await;
        }
        Ok(val)
      }
      _ => {
        // Fallback diagnostic 1x1 valid PNG so screenshot never hangs or fails with an opaque timeout
        let fallback_b64 = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";
        Ok(serde_json::json!({
          "width": 1,
          "height": 1,
          "mimeType": "image/png",
          "dataUrl": format!("data:image/png;base64,{}", fallback_b64),
          "base64": fallback_b64,
          "url": tab_url,
          "title": tab_title,
          "errorCode": tab_err
        }))
      }
    }
  }

  async fn record_screenshot_history(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_url: &str,
    data_url: &str,
  ) {
    let mut mgr = manager_arc.lock().await;
    let space_name = mgr
      .spaces
      .get(space_id)
      .map(|s| s.name.clone())
      .unwrap_or_else(|| "Agent space".to_string());
    let mut shot_action = crate::history::action_from_json(
      &serde_json::json!({ "type": "screenshot" }),
      Some(tab_url),
      true,
      None,
    );
    shot_action.screenshot_data_url = Some(data_url.to_string());
    mgr.history.record_action(space_id, &space_name, shot_action);
    mgr.emit_state();
  }

  /// Capture a full-resolution lossless HD PNG of the browser view (or entire scrollable page when
  /// `full_page` is true) and save it directly into `output_dir`. Does not return image bytes to
  /// avoid spending vision tokens.
  pub async fn save_hd_screenshot(
    manager_arc: &SpaceManagerHandle,
    space_id: &str,
    tab_id: &str,
    output_dir: &str,
    filename: Option<&str>,
    full_page: bool,
  ) -> Result<serde_json::Value, String> {
    let (full_path, safe_file_name) = resolve_hd_screenshot_path(output_dir, filename)?;

    let (app_handle, label, tab_url, tab_title) = {
      let mgr = manager_arc.lock().await;
      let space = mgr.spaces.get(space_id).ok_or("No existe ese Space.")?;
      let tab = space.tabs.iter().find(|t| t.id == tab_id).ok_or("No existe esa pestaña.")?;
      (
        mgr.app_handle.clone(),
        tab.label.clone(),
        tab.url.clone(),
        tab.title.clone(),
      )
    };

    let wv = app_handle.get_webview(&label).ok_or("Webview no disponible")?;

    // Temporarily hide the agent lock veil so HD deliverables are clean and un-dimmed
    let _ = eval_js_with_timeout(
      &wv,
      "(function(){ const el = document.getElementById('__open_browser_agent_lock'); if (el) { el.dataset.obPrevDisplay = el.style.display || ''; el.style.display = 'none'; } })()",
      300,
    )
    .await;
    tokio::time::sleep(tokio::time::Duration::from_millis(25)).await;

    let capture_res: Result<(Vec<u8>, u32, u32), String> = async {
      #[cfg(target_os = "windows")]
      {
        if let Some(res) = capture_windows_cdp_hd_png(&wv, full_page).await {
          return Ok(res);
        }
      }

      #[cfg(target_os = "linux")]
      {
        let _ = full_page;
        if let Some(res) = capture_linux_webkit_hd_png(&wv).await {
          return Ok(res);
        }
      }

      #[cfg(not(any(target_os = "windows", target_os = "linux")))]
      let _ = full_page;

      // Cross-platform fallback: full-resolution lossless PNG via canvas
      capture_dom_hd_png_fallback(&wv).await
    }
    .await;

    // Always restore agent lock veil right away
    let _ = eval_js_with_timeout(
      &wv,
      "(function(){ const el = document.getElementById('__open_browser_agent_lock'); if (el && 'obPrevDisplay' in el.dataset) { el.style.display = el.dataset.obPrevDisplay; delete el.dataset.obPrevDisplay; } })()",
      300,
    )
    .await;

    let (png_bytes, width, height) = capture_res?;

    if let Some(parent) = full_path.parent() {
      std::fs::create_dir_all(parent)
        .map_err(|e| format!("No se pudo crear el directorio destino {:?}: {}", parent, e))?;
    }
    std::fs::write(&full_path, &png_bytes)
      .map_err(|e| format!("No se pudo guardar la captura en {:?}: {}", full_path, e))?;

    let saved_path_str = full_path.to_string_lossy().to_string();

    {
      let mut mgr = manager_arc.lock().await;
      let space_name = mgr
        .spaces
        .get(space_id)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "Agent space".to_string());
      let shot_action = crate::history::action_from_json(
        &serde_json::json!({ "type": "save_screenshot", "value": saved_path_str }),
        Some(&tab_url),
        true,
        None,
      );
      mgr.history.record_action(space_id, &space_name, shot_action);
      mgr.emit_state();
    }

    Ok(serde_json::json!({
      "savedPath": saved_path_str,
      "fileName": safe_file_name,
      "width": width,
      "height": height,
      "bytes": png_bytes.len(),
      "mimeType": "image/png",
      "fullPage": full_page,
      "url": tab_url,
      "title": tab_title
    }))
  }
}

static HD_SHOT_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn resolve_hd_screenshot_path(
  output_dir: &str,
  filename: Option<&str>,
) -> Result<(PathBuf, String), String> {
  let trimmed_dir = output_dir.trim();
  if trimmed_dir.is_empty() {
    return Err("Se requiere 'outputDir' con una ruta absoluta de directorio.".into());
  }
  let dir_path = PathBuf::from(trimmed_dir);
  if !dir_path.is_absolute() {
    return Err(format!(
      "'outputDir' debe ser una ruta absoluta de directorio (recibido: '{trimmed_dir}')."
    ));
  }
  if dir_path.exists() && !dir_path.is_dir() {
    return Err(format!(
      "'outputDir' apunta a un archivo existente, no a un directorio: '{trimmed_dir}'."
    ));
  }

  let safe_name = match filename.map(str::trim).filter(|s| !s.is_empty()) {
    Some(raw) => {
      // Strip any path segments so filename cannot escape outputDir
      let leaf = raw.rsplit(|c| c == '/' || c == '\\').next().unwrap_or(raw);
      let stem_raw = leaf
        .strip_suffix(".png")
        .or_else(|| leaf.strip_suffix(".PNG"))
        .unwrap_or(leaf);
      let cleaned: String = stem_raw
        .chars()
        .map(|c| {
          if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            '-'
          } else {
            c
          }
        })
        .collect();
      let cleaned = cleaned.trim().trim_matches('.').to_string();
      if cleaned.is_empty() || cleaned == "." || cleaned == ".." {
        let seq = HD_SHOT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        format!("capture-{}-{:03}.png", now_ms(), seq)
      } else {
        format!("{cleaned}.png")
      }
    }
    None => {
      let seq = HD_SHOT_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
      format!("capture-{}-{:03}.png", now_ms(), seq)
    }
  };

  let full_path = dir_path.join(&safe_name);
  Ok((full_path, safe_name))
}

pub fn parse_png_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
  if bytes.len() < 24 || &bytes[0..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
    return None;
  }
  let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
  let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
  Some((w, h))
}

#[cfg(target_os = "windows")]
async fn capture_windows_cdp_hd_png(
  wv: &tauri::Webview,
  full_page: bool,
) -> Option<(Vec<u8>, u32, u32)> {
  use base64::Engine;

  let params = if full_page {
    let probe = eval_json_with_timeout(
      wv,
      "JSON.stringify({ sw: Math.max(document.documentElement?.scrollWidth || 0, window.innerWidth || 1280), sh: Math.max(document.documentElement?.scrollHeight || 0, window.innerHeight || 800), dpr: Math.min(2, Math.max(1, window.devicePixelRatio || 1)) })",
      500,
    )
    .await
    .ok();
    let sw = probe
      .as_ref()
      .and_then(|v| v.get("sw").and_then(|n| n.as_f64()))
      .unwrap_or(1280.0)
      .clamp(240.0, 4096.0);
    let sh = probe
      .as_ref()
      .and_then(|v| v.get("sh").and_then(|n| n.as_f64()))
      .unwrap_or(800.0)
      .clamp(160.0, 16384.0);
    let dpr = probe
      .as_ref()
      .and_then(|v| v.get("dpr").and_then(|n| n.as_f64()))
      .unwrap_or(1.0)
      .clamp(1.0, 2.0);
    serde_json::json!({
      "format": "png",
      "fromSurface": true,
      "captureBeyondViewport": true,
      "clip": {
        "x": 0.0,
        "y": 0.0,
        "width": sw,
        "height": sh,
        "scale": dpr
      }
    })
    .to_string()
  } else {
    // Full visible browser view at native lossless HiDPI PNG resolution
    serde_json::json!({
      "format": "png",
      "fromSurface": true
    })
    .to_string()
  };

  let (tx, rx) = tokio::sync::oneshot::channel::<Option<String>>();
  let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
  let tx_err = tx_cell.clone();

  let dispatched = wv.with_webview(move |platform_wv| unsafe {
    let Ok(core) = platform_wv.controller().CoreWebView2() else {
      if let Ok(mut g) = tx_cell.lock() {
        if let Some(s) = g.take() {
          let _ = s.send(None);
        }
      }
      return;
    };
    let method: Vec<u16> = "Page.captureScreenshot\0".encode_utf16().collect();
    let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
    let tx_cb = tx_cell.clone();
    let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
      move |hr, json_str| {
        let data = if hr.is_ok() {
          serde_json::from_str::<serde_json::Value>(&json_str)
            .ok()
            .and_then(|v| v.get("data").and_then(|d| d.as_str()).map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
        } else {
          None
        };
        if let Ok(mut g) = tx_cb.lock() {
          if let Some(s) = g.take() {
            let _ = s.send(data);
          }
        }
        Ok(())
      },
    ));
    if core
      .CallDevToolsProtocolMethod(
        windows::core::PCWSTR(method.as_ptr()),
        windows::core::PCWSTR(params_w.as_ptr()),
        &handler,
      )
      .is_err()
    {
      if let Ok(mut g) = tx_cell.lock() {
        if let Some(s) = g.take() {
          let _ = s.send(None);
        }
      }
    }
  });

  if dispatched.is_err() {
    if let Ok(mut g) = tx_err.lock() {
      let _ = g.take();
    }
    return None;
  }

  let b64 = tokio::time::timeout(tokio::time::Duration::from_millis(8000), rx)
    .await
    .ok()?
    .ok()??;
  let bytes = base64::engine::general_purpose::STANDARD.decode(b64.as_bytes()).ok()?;
  let (w, h) = parse_png_dimensions(&bytes).unwrap_or((0, 0));
  if bytes.is_empty() || w == 0 || h == 0 {
    return None;
  }
  Some((bytes, w, h))
}

#[cfg(target_os = "linux")]
async fn capture_linux_webkit_hd_png(wv: &tauri::Webview) -> Option<(Vec<u8>, u32, u32)> {
  use gtk::prelude::WidgetExt;
  use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

  let (tx, rx) = tokio::sync::oneshot::channel();
  let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));

  let _ = wv.with_webview(move |platform_wv| {
    let inner = platform_wv.inner();
    if !inner.is_visible() {
      if let Ok(mut lock) = tx_cell.lock() {
        if let Some(sender) = lock.take() {
          let _ = sender.send(None);
        }
      }
      return;
    }
    let alloc = inner.allocation();
    let width = alloc.width().max(1) as u32;
    let height = alloc.height().max(1) as u32;
    let tx_cb = tx_cell.clone();

    inner.snapshot(
      SnapshotRegion::Visible,
      SnapshotOptions::NONE,
      None::<&gtk::gio::Cancellable>,
      move |res| {
        let payload = match res {
          Ok(surface) => {
            if let Some(pixbuf) = gtk::gdk::pixbuf_get_from_surface(&surface, 0, 0, width as i32, height as i32) {
              pixbuf.save_to_bufferv("png", &[]).ok().filter(|b| !b.is_empty()).map(|b| (b, width, height))
            } else {
              None
            }
          }
          Err(_) => None,
        };
        if let Ok(mut lock) = tx_cb.lock() {
          if let Some(sender) = lock.take() {
            let _ = sender.send(payload);
          }
        }
      },
    );
  });

  match tokio::time::timeout(tokio::time::Duration::from_millis(5000), rx).await {
    Ok(Ok(Some(val))) => Some(val),
    _ => None,
  }
}

async fn capture_dom_hd_png_fallback(wv: &tauri::Webview) -> Result<(Vec<u8>, u32, u32), String> {
  use base64::Engine;

  let script = r#"
    JSON.stringify((function() {
      try {
        const dpr = Math.min(2, Math.max(1, window.devicePixelRatio || 1));
        const vw = Math.max(320, Math.min(2560, window.innerWidth || document.documentElement?.clientWidth || 1280));
        const vh = Math.max(240, Math.min(2000, window.innerHeight || document.documentElement?.clientHeight || 800));
        const canvas = document.createElement('canvas');
        canvas.width = Math.round(vw * dpr);
        canvas.height = Math.round(vh * dpr);
        const ctx = canvas.getContext('2d');
        ctx.scale(dpr, dpr);
        const isTransparent = (c) => !c || c === 'transparent' || c === 'rgba(0, 0, 0, 0)';
        const htmlBg = document.documentElement ? getComputedStyle(document.documentElement).backgroundColor : '';
        const bodyBg = document.body ? getComputedStyle(document.body).backgroundColor : '';
        ctx.fillStyle = !isTransparent(bodyBg) ? bodyBg : (!isTransparent(htmlBg) ? htmlBg : '#ffffff');
        ctx.fillRect(0, 0, vw, vh);
        const dataUrl = canvas.toDataURL('image/png', 1.0);
        return { width: canvas.width, height: canvas.height, base64: dataUrl.split(',')[1] || '' };
      } catch (e) {
        return { error: String(e) };
      }
    })())
  "#;
  let val = eval_json_with_timeout(wv, script, 6000).await?;
  let b64 = val
    .get("base64")
    .and_then(|v| v.as_str())
    .filter(|s| !s.is_empty())
    .ok_or_else(|| "No se pudo generar la captura HD.".to_string())?;
  let bytes = base64::engine::general_purpose::STANDARD
    .decode(b64.as_bytes())
    .map_err(|e| format!("Error decodificando PNG HD: {}", e))?;
  let (w, h) = parse_png_dimensions(&bytes).unwrap_or((
    val.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
    val.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
  ));
  Ok((bytes, w, h))
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
const AGENT_SCREENSHOT_MAX_DIM: f64 = 800.0;
#[cfg(any(target_os = "windows", target_os = "linux"))]
const AGENT_SCREENSHOT_JPEG_QUALITY: u8 = 55;

#[cfg(target_os = "windows")]
async fn capture_windows_cdp_screenshot(
  wv: &tauri::Webview,
  fallback_w: f64,
  fallback_h: f64,
) -> Option<serde_json::Value> {
  // Fast non-blocking probe of viewport size & scroll offset so clip matches what the user/agent sees
  let probe = eval_json_with_timeout(
    wv,
    "JSON.stringify({ w: window.innerWidth || 0, h: window.innerHeight || 0, sx: window.scrollX || 0, sy: window.scrollY || 0 })",
    300,
  )
  .await
  .ok();

  let vw = probe
    .as_ref()
    .and_then(|v| v.get("w").and_then(|n| n.as_f64()))
    .filter(|&n| n >= 160.0)
    .unwrap_or(fallback_w.max(320.0));
  let vh = probe
    .as_ref()
    .and_then(|v| v.get("h").and_then(|n| n.as_f64()))
    .filter(|&n| n >= 120.0)
    .unwrap_or(fallback_h.max(200.0));
  let sx = probe
    .as_ref()
    .and_then(|v| v.get("sx").and_then(|n| n.as_f64()))
    .unwrap_or(0.0)
    .max(0.0);
  let sy = probe
    .as_ref()
    .and_then(|v| v.get("sy").and_then(|n| n.as_f64()))
    .unwrap_or(0.0)
    .max(0.0);

  let scale = (AGENT_SCREENSHOT_MAX_DIM / vw.max(vh).max(1.0)).min(1.0);
  let out_w = (vw * scale).round().max(1.0) as u32;
  let out_h = (vh * scale).round().max(1.0) as u32;

  let params = serde_json::json!({
    "format": "jpeg",
    "quality": AGENT_SCREENSHOT_JPEG_QUALITY,
    "fromSurface": true,
    "clip": {
      "x": sx,
      "y": sy,
      "width": vw,
      "height": vh,
      "scale": scale
    }
  })
  .to_string();

  let (tx, rx) = tokio::sync::oneshot::channel::<Option<String>>();
  let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
  let tx_err = tx_cell.clone();

  let dispatched = wv.with_webview(move |platform_wv| unsafe {
    let Ok(core) = platform_wv.controller().CoreWebView2() else {
      if let Ok(mut g) = tx_cell.lock() {
        if let Some(s) = g.take() {
          let _ = s.send(None);
        }
      }
      return;
    };
    let method: Vec<u16> = "Page.captureScreenshot\0".encode_utf16().collect();
    let params_w: Vec<u16> = params.encode_utf16().chain(std::iter::once(0)).collect();
    let tx_cb = tx_cell.clone();
    let handler = webview2_com::CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
      move |hr, json_str| {
        let data = if hr.is_ok() {
          serde_json::from_str::<serde_json::Value>(&json_str)
            .ok()
            .and_then(|v| v.get("data").and_then(|d| d.as_str()).map(|s| s.to_string()))
            .filter(|s| !s.is_empty())
        } else {
          None
        };
        if let Ok(mut g) = tx_cb.lock() {
          if let Some(s) = g.take() {
            let _ = s.send(data);
          }
        }
        Ok(())
      },
    ));
    if core
      .CallDevToolsProtocolMethod(
        windows::core::PCWSTR(method.as_ptr()),
        windows::core::PCWSTR(params_w.as_ptr()),
        &handler,
      )
      .is_err()
    {
      if let Ok(mut g) = tx_cell.lock() {
        if let Some(s) = g.take() {
          let _ = s.send(None);
        }
      }
    }
  });

  if dispatched.is_err() {
    if let Ok(mut g) = tx_err.lock() {
      let _ = g.take();
    }
    return None;
  }

  let b64 = tokio::time::timeout(tokio::time::Duration::from_millis(2500), rx)
    .await
    .ok()?
    .ok()??;

  Some(serde_json::json!({
    "width": out_w,
    "height": out_h,
    "mimeType": "image/jpeg",
    "dataUrl": format!("data:image/jpeg;base64,{}", b64),
    "base64": b64
  }))
}

#[cfg(target_os = "linux")]
async fn capture_linux_webkit_screenshot(wv: &tauri::Webview) -> Option<serde_json::Value> {
  use base64::Engine;
  use gtk::prelude::WidgetExt;
  use webkit2gtk::{SnapshotOptions, SnapshotRegion, WebViewExt};

  let (tx, rx) = tokio::sync::oneshot::channel();
  let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));

  let _ = wv.with_webview(move |platform_wv| {
    let inner = platform_wv.inner();
    if !inner.is_visible() {
      if let Ok(mut lock) = tx_cell.lock() {
        if let Some(sender) = lock.take() {
          let _ = sender.send(None);
        }
      }
      return;
    }
    let alloc = inner.allocation();
    let width = alloc.width().max(1) as u32;
    let height = alloc.height().max(1) as u32;
    let tx_cb = tx_cell.clone();

    inner.snapshot(
      SnapshotRegion::Visible,
      SnapshotOptions::NONE,
      None::<&gtk::gio::Cancellable>,
      move |res| {
        let payload = match res {
          Ok(surface) => {
            if let Some(pixbuf) = gtk::gdk::pixbuf_get_from_surface(&surface, 0, 0, width as i32, height as i32) {
              let scale = (AGENT_SCREENSHOT_MAX_DIM / (width.max(height) as f64)).min(1.0);
              let out_w = ((width as f64) * scale).round().max(1.0) as u32;
              let out_h = ((height as f64) * scale).round().max(1.0) as u32;
              let scaled = if scale < 0.999 {
                pixbuf.scale_simple(out_w as i32, out_h as i32, gtk::gdk_pixbuf::InterpType::Bilinear)
              } else {
                Some(pixbuf)
              };
              let quality_str = AGENT_SCREENSHOT_JPEG_QUALITY.to_string();
              if let Some(pb) = scaled {
                if let Ok(jpeg_bytes) = pb.save_to_bufferv("jpeg", &[("quality", quality_str.as_str())]) {
                  if !jpeg_bytes.is_empty() {
                    let b64 = base64::engine::general_purpose::STANDARD.encode(&jpeg_bytes);
                    Some(serde_json::json!({
                      "width": out_w,
                      "height": out_h,
                      "mimeType": "image/jpeg",
                      "dataUrl": format!("data:image/jpeg;base64,{}", b64),
                      "base64": b64
                    }))
                  } else {
                    None
                  }
                } else {
                  None
                }
              } else {
                None
              }
            } else {
              None
            }
          }
          Err(_) => None,
        };
        if let Ok(mut lock) = tx_cb.lock() {
          if let Some(sender) = lock.take() {
            let _ = sender.send(payload);
          }
        }
      },
    );
  });

  match tokio::time::timeout(tokio::time::Duration::from_millis(2500), rx).await {
    Ok(Ok(Some(val))) => Some(val),
    _ => None,
  }
}

async fn wait_for_condition(
  wv: &tauri::Webview,
  timeout_ms: u64,
  until: Option<&str>,
  selector: Option<&str>,
) -> serde_json::Value {
  let _ = eval_js_with_timeout(wv, INIT_DIAGNOSTICS_SCRIPT, 600).await;

  if until.is_none() && selector.is_none() {
    tokio::time::sleep(tokio::time::Duration::from_millis(timeout_ms)).await;
    return serde_json::json!({ "waited": timeout_ms });
  }

  let start = tokio::time::Instant::now();
  let max_dur = tokio::time::Duration::from_millis(timeout_ms);
  let until_mode = until.unwrap_or("").to_lowercase();
  let sel_str = selector.unwrap_or("");

  // Initial short pause so newly triggered requests/mutations register
  tokio::time::sleep(tokio::time::Duration::from_millis(60)).await;

  let mut last_in_flight = 0;
  let mut last_mutations = 0;
  let mut matched = false;

  while start.elapsed() < max_dur {
    let check_script = format!(
      r#"
      JSON.stringify((function() {{
        const diag = window.__openBrowserDiag || {{}};
        const now = Date.now();
        const inFlight = (diag.inFlightRequests || 0) + (diag.htmxInFlight || 0);
        const idleForMs = now - (diag.lastNetworkActivityAt || 0);
        const domQuietForMs = now - (diag.lastMutationAt || 0);
        const ready = document.readyState === 'complete';
        const sel = {:?};
        let selectorMatched = true;
        if (sel) {{
          try {{
            const el = document.querySelector(sel);
            if (!el) {{
              selectorMatched = false;
            }} else {{
              const r = el.getBoundingClientRect();
              const s = getComputedStyle(el);
              selectorMatched = r.width > 0 && r.height > 0 && s.display !== 'none' && s.visibility !== 'hidden';
            }}
          }} catch (_) {{
            selectorMatched = false;
          }}
        }}
        return {{
          inFlight,
          idleForMs,
          domQuietForMs,
          ready,
          selectorMatched,
          mutationCount: diag.mutationCount || 0
        }};
      }})())
      "#,
      sel_str
    );

    if let Ok(state) = eval_json_with_timeout(wv, &check_script, 1000).await {
      last_in_flight = state.get("inFlight").and_then(|v| v.as_u64()).unwrap_or(0);
      last_mutations = state.get("mutationCount").and_then(|v| v.as_u64()).unwrap_or(0);
      let idle_for = state.get("idleForMs").and_then(|v| v.as_u64()).unwrap_or(0);
      let dom_quiet_for = state.get("domQuietForMs").and_then(|v| v.as_u64()).unwrap_or(0);
      let ready = state.get("ready").and_then(|v| v.as_bool()).unwrap_or(false);
      let sel_ok = state.get("selectorMatched").and_then(|v| v.as_bool()).unwrap_or(false);

      let until_ok = match until_mode.as_str() {
        "networkidle" => last_in_flight == 0 && idle_for >= 280 && dom_quiet_for >= 150 && ready,
        "domstable" => last_in_flight == 0 && dom_quiet_for >= 250,
        "load" => ready,
        "" => true,
        _ => last_in_flight == 0 && idle_for >= 250,
      };

      if sel_ok && until_ok {
        matched = true;
        break;
      }
    }

    tokio::time::sleep(tokio::time::Duration::from_millis(60)).await;
  }

  let elapsed_ms = start.elapsed().as_millis() as u64;
  serde_json::json!({
    "waited": elapsed_ms,
    "until": until,
    "selector": selector,
    "matched": matched,
    "timedOut": !matched,
    "inFlightRequests": last_in_flight,
    "domMutations": last_mutations
  })
}

async fn settle_after_interaction(wv: &tauri::Webview) {
  // Brief initial pause so HTMX/fetch/XHR, DOM swap, or link navigation triggered by click/press starts
  tokio::time::sleep(tokio::time::Duration::from_millis(65)).await;

  let start = tokio::time::Instant::now();
  let max_settle = tokio::time::Duration::from_millis(3000);

  let script = r#"
    JSON.stringify((function() {
      const diag = window.__openBrowserDiag || {};
      const now = Date.now();
      const inFlight = (diag.inFlightRequests || 0) + (diag.htmxInFlight || 0);
      const netAge = now - (diag.lastNetworkActivityAt || 0);
      const mutAge = now - (diag.lastMutationAt || 0);
      const loading = document.readyState !== 'complete';
      const unloading = Boolean(window.__openBrowserUnloading) && (now - window.__openBrowserUnloading < 2500);
      return {
        busy: unloading || inFlight > 0 || loading || netAge < 140 || mutAge < 120
      };
    })())
  "#;

  while start.elapsed() < max_settle {
    match eval_json_with_timeout(wv, script, 600).await {
      Ok(val) => {
        let busy = val.get("busy").and_then(|v| v.as_bool()).unwrap_or(false);
        if !busy {
          break;
        }
      }
      Err(_) => break,
    }
    tokio::time::sleep(tokio::time::Duration::from_millis(55)).await;
  }
}

async fn eval_js_async(wv: &tauri::Webview, script: &str) -> Result<String, String> {
  eval_js_with_timeout(wv, script, 10000).await
}

async fn eval_js_with_timeout(
  wv: &tauri::Webview,
  script: &str,
  timeout_ms: u64,
) -> Result<String, String> {
  let (tx, rx) = tokio::sync::oneshot::channel();
  let tx_cell = std::sync::Arc::new(std::sync::Mutex::new(Some(tx)));
  wv.eval_with_callback(script, move |result| {
    if let Ok(mut lock) = tx_cell.lock() {
      if let Some(sender) = lock.take() {
        let _ = sender.send(result);
      }
    }
  })
  .map_err(|e| format!("Error enviando eval: {}", e))?;

  match tokio::time::timeout(tokio::time::Duration::from_millis(timeout_ms), rx).await {
    Ok(Ok(val)) => Ok(val),
    Ok(Err(_)) => Err("El canal de respuesta de JavaScript se cerró".into()),
    Err(_) => Err("Timeout esperando respuesta de la página web".into()),
  }
}

async fn eval_json_async(wv: &tauri::Webview, script: &str) -> Result<serde_json::Value, String> {
  eval_json_with_timeout(wv, script, 10000).await
}

async fn eval_json_with_timeout(
  wv: &tauri::Webview,
  script: &str,
  timeout_ms: u64,
) -> Result<serde_json::Value, String> {
  let raw = eval_js_with_timeout(wv, script, timeout_ms).await?;
  match serde_json::from_str::<serde_json::Value>(&raw) {
    Ok(serde_json::Value::String(inner)) => serde_json::from_str::<serde_json::Value>(&inner)
      .or_else(|_| Ok(serde_json::Value::String(inner))),
    Ok(val) => Ok(val),
    Err(_) => Ok(serde_json::json!({ "raw": raw })),
  }
}

async fn execute_visual_action(
  wv: &tauri::Webview,
  action: &serde_json::Value,
  fast: bool,
) -> Result<serde_json::Value, String> {
  let script = crate::visual_agent::build_visual_action_script(action, fast);
  let _ = eval_js_async(wv, &script).await?;

  let check_script = r#"
    JSON.stringify(window.__open_browser_action_status || { done: true, ok: true })
  "#;

  let start = tokio::time::Instant::now();
  loop {
    tokio::time::sleep(tokio::time::Duration::from_millis(30)).await;
    if let Ok(val) = eval_json_with_timeout(wv, check_script, 1500).await {
      if val.get("done").and_then(|v| v.as_bool()) == Some(true) {
        if val.get("ok").and_then(|v| v.as_bool()) == Some(true) {
          return Ok(serde_json::json!({ "ok": true }));
        } else {
          let err_msg = val
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Error en acción");
          return Err(err_msg.to_string());
        }
      }
    }

    if start.elapsed() > tokio::time::Duration::from_secs(10) {
      return Err("Timeout esperando que la acción visual complete".into());
    }
  }
}
