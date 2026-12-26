//! Native Windows floating mini-player (PiP) backed by WebView2 CDP Screencast
//! (`Page.startScreencast` + `Page.captureScreenshot`) and an off-screen parking host
//! so minimized windows never distort or freeze and WASM/WebGL renders reliably.

#[cfg(not(target_os = "windows"))]
use tauri::AppHandle;
#[cfg(not(target_os = "windows"))]
use crate::space_manager::SpaceManagerHandle;

#[cfg(not(target_os = "windows"))]
pub async fn toggle(_app: &AppHandle, _mgr: SpaceManagerHandle) -> Result<bool, String> {
  Err("La mini ventana flotante solo está disponible en Windows.".into())
}

#[cfg(not(target_os = "windows"))]
pub fn is_open() -> bool {
  false
}

#[cfg(not(target_os = "windows"))]
pub fn close() {}

#[cfg(not(target_os = "windows"))]
pub fn notify_state_changed() {}

#[cfg(not(target_os = "windows"))]
pub fn notify_tab_navigated(_label: &str) {}

#[cfg(not(target_os = "windows"))]
pub fn on_webview_closing(_app: &AppHandle, _label: &str) {}

#[cfg(not(target_os = "windows"))]
pub fn sync_minimize_parking(
  _app: &AppHandle,
  _minimized: bool,
  _active_label: Option<&str>,
  _phys_w: i32,
  _phys_h: i32,
) {
}

#[cfg(target_os = "windows")]
mod imp {
  use std::collections::HashMap;
  use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, AtomicU64, Ordering};
  use std::sync::{Arc, Mutex, OnceLock};

  use base64::Engine;
  use tauri::{AppHandle, Manager};
  use tokio::sync::Notify;
  use webview2_com::{
    take_pwstr, CallDevToolsProtocolMethodCompletedHandler,
    DevToolsProtocolEventReceivedEventHandler,
  };
  use windows::core::{w, PCWSTR, PWSTR};
  use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
  use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
  };
  use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, Ellipse, EndPaint, FillRect,
    GetStockObject, InvalidateRect, LineTo, MoveToEx, RoundRect, SelectObject, SetBkMode,
    SetBrushOrgEx, SetStretchBltMode, SetTextColor, StretchDIBits, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS,
    DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FF_SWISS,
    FW_NORMAL, FW_SEMIBOLD, HALFTONE, HBRUSH, HFONT, HPEN, NULL_BRUSH, NULL_PEN, OUT_DEFAULT_PRECIS,
    PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
  };
  use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapDecoder,
    IWICBitmapFrameDecode, IWICImagingFactory, IWICStream, WICConvertBitmapSource,
    WICDecodeMetadataCacheOnDemand,
  };
  use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
  };
  use windows::Win32::System::LibraryLoader::GetModuleHandleW;
  use windows::Win32::UI::Controls::WM_MOUSELEAVE;
  use windows::Win32::UI::HiDpi::GetDpiForWindow;
  use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
  use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect,
    GetMessageW, GetSystemMetrics, GetWindowRect, IsIconic, IsWindow, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SetCursor, SetWindowPos, ShowWindow, SystemParametersInfoW,
    TranslateMessage, CS_DBLCLKS, CS_HREDRAW, CS_VREDRAW, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT,
    HTCAPTION, HTCLIENT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IDC_ARROW, IDC_HAND,
    MINMAXINFO, MSG, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETWORKAREA, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOVE, WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_PAINT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSEXW, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP, WS_THICKFRAME,
  };

  use crate::space_manager::SpaceManagerHandle;

  const WM_PIP_REDRAW: u32 = WM_APP + 1;
  const HEADER_LOGICAL_H: i32 = 32;
  const MIN_LOGICAL_W: i32 = 260;
  const MIN_LOGICAL_H: i32 = 180;
  const DEFAULT_LOGICAL_W: i32 = 420;
  const DEFAULT_LOGICAL_H: i32 = 272;

  #[derive(Clone)]
  struct DecodedFrame {
    width: u32,
    height: u32,
    bgra: Vec<u8>,
  }

  #[derive(Clone, Default)]
  struct HeaderMeta {
    status: String,
    title: String,
    has_tab: bool,
  }

  struct DecodeJob {
    generation: u64,
    label: String,
    b64: String,
    session_id: Option<i64>,
  }

  struct AttachedStream {
    label: String,
    token: i64,
    url: String,
    loading: bool,
    cap_w: u32,
    cap_h: u32,
  }

  struct ParkedWebview {
    orig_parent: isize,
    phys_w: i32,
    phys_h: i32,
  }

  struct SavedGeometry {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
  }

  #[derive(Clone, Copy, PartialEq, Eq)]
  enum HoverButton {
    None,
    Restore,
    Close,
  }

  struct PipShared {
    open: AtomicBool,
    hwnd_raw: AtomicIsize,
    generation: AtomicU64,
    last_frame_ms: AtomicU64,
    last_attached_frame_gen: AtomicU64,
    capture_w: AtomicU32,
    capture_h: AtomicU32,
    nav_bump: AtomicU64,
    parking_hwnd_raw: AtomicIsize,
    frame: Mutex<Option<DecodedFrame>>,
    header: Mutex<HeaderMeta>,
    saved_geom: Mutex<Option<SavedGeometry>>,
    attached: Mutex<Option<AttachedStream>>,
    parked: Mutex<HashMap<String, ParkedWebview>>,
    app_handle: Mutex<Option<AppHandle>>,
    mgr_handle: Mutex<Option<SpaceManagerHandle>>,
    decode_tx: Mutex<Option<std::sync::mpsc::SyncSender<DecodeJob>>>,
    state_notify: Notify,
    hover: Mutex<HoverButton>,
    pressed: Mutex<HoverButton>,
    tracking_mouse: AtomicBool,
    dpi: AtomicI32,
  }

  impl PipShared {
    fn new() -> Self {
      Self {
        open: AtomicBool::new(false),
        hwnd_raw: AtomicIsize::new(0),
        generation: AtomicU64::new(1),
        last_frame_ms: AtomicU64::new(0),
        last_attached_frame_gen: AtomicU64::new(0),
        capture_w: AtomicU32::new(720),
        capture_h: AtomicU32::new(480),
        nav_bump: AtomicU64::new(0),
        parking_hwnd_raw: AtomicIsize::new(0),
        frame: Mutex::new(None),
        header: Mutex::new(HeaderMeta {
          status: "standby".into(),
          title: "En espera".into(),
          has_tab: false,
        }),
        saved_geom: Mutex::new(None),
        attached: Mutex::new(None),
        parked: Mutex::new(HashMap::new()),
        app_handle: Mutex::new(None),
        mgr_handle: Mutex::new(None),
        decode_tx: Mutex::new(None),
        state_notify: Notify::new(),
        hover: Mutex::new(HoverButton::None),
        pressed: Mutex::new(HoverButton::None),
        tracking_mouse: AtomicBool::new(false),
        dpi: AtomicI32::new(96),
      }
    }
  }

  static PIP: OnceLock<Arc<PipShared>> = OnceLock::new();

  fn shared() -> &'static Arc<PipShared> {
    PIP.get_or_init(|| Arc::new(PipShared::new()))
  }

  fn now_ms() -> u64 {
    std::time::SystemTime::now()
      .duration_since(std::time::UNIX_EPOCH)
      .map(|d| d.as_millis() as u64)
      .unwrap_or(0)
  }

  fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF((r as u32) | ((g as u32) << 8) | ((b as u32) << 16))
  }

  fn scale_px(logical: i32, dpi: i32) -> i32 {
    ((logical as f64) * (dpi.max(96) as f64) / 96.0).round() as i32
  }

  fn utf16_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
  }

  pub fn is_open() -> bool {
    shared().open.load(Ordering::SeqCst)
  }

  pub fn notify_state_changed() {
    if is_open() {
      shared().state_notify.notify_one();
    }
  }

  pub fn notify_tab_navigated(_label: &str) {
    if is_open() {
      shared().nav_bump.fetch_add(1, Ordering::SeqCst);
      shared().state_notify.notify_one();
    }
  }

  pub fn close() {
    let s = shared();
    let raw = s.hwnd_raw.load(Ordering::SeqCst);
    if raw != 0 {
      unsafe {
        let hwnd = HWND(raw as *mut _);
        if IsWindow(Some(hwnd)).as_bool() {
          let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
      }
    } else {
      s.open.store(false, Ordering::SeqCst);
      s.state_notify.notify_one();
    }
  }

  pub async fn toggle(app: &AppHandle, mgr: SpaceManagerHandle) -> Result<bool, String> {
    let s = shared();
    if s.open.load(Ordering::SeqCst) {
      close();
      return Ok(false);
    }

    {
      if let Ok(mut guard) = s.app_handle.lock() {
        *guard = Some(app.clone());
      }
      if let Ok(mut guard) = s.mgr_handle.lock() {
        *guard = Some(mgr.clone());
      }
    }

    // Ensure background WIC decoder thread is running
    ensure_decoder_thread(s);

    // Pre-populate header metadata immediately before creating window
    if let Some(meta) = read_header_meta(&mgr).await {
      if let Ok(mut h) = s.header.lock() {
        *h = meta;
      }
    }

    s.open.store(true, Ordering::SeqCst);
    s.last_frame_ms.store(0, Ordering::SeqCst);

    // Spawn dedicated lightweight native Win32 UI thread for the PiP window
    let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<(), String>>(1);
    let s_win = s.clone();
    std::thread::Builder::new()
      .name("fob-pip-ui".into())
      .spawn(move || {
        run_pip_window_thread(s_win, ready_tx);
      })
      .map_err(|e| format!("No se pudo crear el hilo de mini ventana: {}", e))?;

    match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
      Ok(Ok(())) => {}
      Ok(Err(e)) => {
        s.open.store(false, Ordering::SeqCst);
        return Err(e);
      }
      Err(_) => {
        s.open.store(false, Ordering::SeqCst);
        return Err("Timeout inicializando mini ventana nativa.".into());
      }
    }

    // Spawn lightweight async supervisor for CDP screencast lifecycle & minimize parking
    let app_clone = app.clone();
    let mgr_clone = mgr.clone();
    tauri::async_runtime::spawn(async move {
      run_pip_supervisor(app_clone, mgr_clone).await;
    });

    Ok(true)
  }

  fn ensure_decoder_thread(s: &Arc<PipShared>) {
    let mut tx_guard = match s.decode_tx.lock() {
      Ok(g) => g,
      Err(_) => return,
    };
    if tx_guard.is_some() {
      return;
    }
    // Bounded channel (capacity 2) ensures automatic backpressure & bounded RAM on low-end PCs
    let (tx, rx) = std::sync::mpsc::sync_channel::<DecodeJob>(2);
    *tx_guard = Some(tx);
    drop(tx_guard);

    let s_dec = s.clone();
    let _ = std::thread::Builder::new()
      .name("fob-pip-wic".into())
      .spawn(move || {
        run_wic_decoder_loop(s_dec, rx);
      });
  }

  fn run_wic_decoder_loop(s: Arc<PipShared>, rx: std::sync::mpsc::Receiver<DecodeJob>) {
    unsafe {
      let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let factory: Option<IWICImagingFactory> = unsafe {
      CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()
    };

    while let Ok(job) = rx.recv() {
      // Drain any stale queued job so we always decode the newest frame on weak CPUs,
      // while still acking skipped screencast frames so Chromium never stalls!
      let mut latest = job;
      while let Ok(newer) = rx.try_recv() {
        if let Some(sid) = latest.session_id {
          send_screencast_ack(&s, &latest.label, latest.generation, sid);
        }
        latest = newer;
      }

      if !s.open.load(Ordering::SeqCst) {
        continue;
      }

      let current_gen = s.generation.load(Ordering::SeqCst);
      if latest.generation != current_gen {
        continue;
      }

      if let Ok(raw_bytes) = base64::engine::general_purpose::STANDARD.decode(latest.b64.as_bytes()) {
        if let Some(ref fac) = factory {
          if let Some(decoded) = decode_image_wic(fac, &raw_bytes) {
            if s.generation.load(Ordering::SeqCst) == latest.generation {
              if let Ok(mut f) = s.frame.lock() {
                *f = Some(decoded);
              }
              s.last_frame_ms.store(now_ms(), Ordering::SeqCst);
              s.last_attached_frame_gen.store(latest.generation, Ordering::SeqCst);
              request_pip_redraw(&s);
            }
          }
        }
      }

      // Send CDP Page.screencastFrameAck AFTER decoding/displaying for smooth backpressure
      if let Some(sid) = latest.session_id {
        send_screencast_ack(&s, &latest.label, latest.generation, sid);
      }
    }

    unsafe {
      CoUninitialize();
    }
  }

  fn decode_image_wic(factory: &IWICImagingFactory, bytes: &[u8]) -> Option<DecodedFrame> {
    if bytes.is_empty() {
      return None;
    }
    unsafe {
      let stream: IWICStream = factory.CreateStream().ok()?;
      stream.InitializeFromMemory(bytes).ok()?;
      let decoder: IWICBitmapDecoder = factory
        .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
        .ok()?;
      let frame: IWICBitmapFrameDecode = decoder.GetFrame(0).ok()?;
      let converter = WICConvertBitmapSource(&GUID_WICPixelFormat32bppBGRA, &frame).ok()?;
      let mut w = 0u32;
      let mut h = 0u32;
      converter.GetSize(&mut w, &mut h).ok()?;
      if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return None;
      }
      let stride = w.checked_mul(4)?;
      let total = (stride as usize).checked_mul(h as usize)?;
      let mut bgra = vec![0u8; total];
      converter.CopyPixels(std::ptr::null(), stride, &mut bgra).ok()?;
      Some(DecodedFrame { width: w, height: h, bgra })
    }
  }

  fn request_pip_redraw(s: &PipShared) {
    let raw = s.hwnd_raw.load(Ordering::SeqCst);
    if raw != 0 {
      unsafe {
        let hwnd = HWND(raw as *mut _);
        if IsWindow(Some(hwnd)).as_bool() {
          let _ = PostMessageW(Some(hwnd), WM_PIP_REDRAW, WPARAM(0), LPARAM(0));
        }
      }
    }
  }

  // ── WebView2 CDP Screencast & Capture ────────────────────────────────────────

  fn send_screencast_ack(s: &PipShared, label: &str, generation: u64, session_id: i64) {
    if !s.open.load(Ordering::SeqCst) || s.generation.load(Ordering::SeqCst) != generation {
      return;
    }
    let app = match s.app_handle.lock() {
      Ok(g) => g.clone(),
      Err(_) => None,
    };
    let Some(app) = app else { return };
    let Some(wv) = app.get_webview(label) else { return };

    let params = format!(r#"{{"sessionId":{}}}"#, session_id);
    let _ = wv.with_webview(move |platform_wv| unsafe {
      if let Ok(core) = platform_wv.controller().CoreWebView2() {
        let method = utf16_null("Page.screencastFrameAck");
        let params_w = utf16_null(&params);
        let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
        let _ = core.CallDevToolsProtocolMethod(
          PCWSTR(method.as_ptr()),
          PCWSTR(params_w.as_ptr()),
          &handler,
        );
      }
    });
  }

  fn trigger_immediate_screenshot(app: &AppHandle, label: &str, generation: u64) {
    let Some(wv) = app.get_webview(label) else { return };
    let label_owned = label.to_string();
    let _ = wv.with_webview(move |platform_wv| unsafe {
      let Ok(core) = platform_wv.controller().CoreWebView2() else { return };
      let method = utf16_null("Page.captureScreenshot");
      let params = utf16_null(r#"{"format":"jpeg","quality":76,"fromSurface":true}"#);
      let label_cb = label_owned.clone();
      let handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |hr, json_str| {
          if hr.is_ok() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) {
              if let Some(data) = val.get("data").and_then(|v| v.as_str()) {
                if !data.is_empty() {
                  enqueue_decode(generation, &label_cb, data.to_string(), None);
                }
              }
            }
          }
          Ok(())
        },
      ));
      let _ = core.CallDevToolsProtocolMethod(
        PCWSTR(method.as_ptr()),
        PCWSTR(params.as_ptr()),
        &handler,
      );
    });
  }

  fn enqueue_decode(generation: u64, label: &str, b64: String, session_id: Option<i64>) {
    let s = shared();
    if !s.open.load(Ordering::SeqCst) || s.generation.load(Ordering::SeqCst) != generation {
      return;
    }
    let tx_opt = s.decode_tx.lock().ok().and_then(|g| g.clone());
    if let Some(tx) = tx_opt {
      let job = DecodeJob {
        generation,
        label: label.to_string(),
        b64,
        session_id,
      };
      if let Err(std::sync::mpsc::TrySendError::Full(dropped)) = tx.try_send(job) {
        // Channel full (weak CPU busy decoding): ack dropped frame immediately so stream stays alive
        if let Some(sid) = dropped.session_id {
          send_screencast_ack(s, &dropped.label, dropped.generation, sid);
        }
      }
    }
  }

  fn start_screencast_on_webview(
    app: &AppHandle,
    label: &str,
    generation: u64,
    max_w: u32,
    max_h: u32,
  ) -> Option<i64> {
    let wv = app.get_webview(label)?;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Option<i64>>(1);
    let label_owned = label.to_string();
    let params_json = format!(
      r#"{{"format":"jpeg","quality":76,"maxWidth":{},"maxHeight":{},"everyNthFrame":1}}"#,
      max_w.clamp(480, 1280),
      max_h.clamp(320, 800),
    );

    let res = wv.with_webview(move |platform_wv| unsafe {
      let Ok(core) = platform_wv.controller().CoreWebView2() else {
        let _ = tx.send(None);
        return;
      };

      // Subscribe to Page.screencastFrame events from Chromium's Viz GPU compositor
      let event_name = utf16_null("Page.screencastFrame");
      let Ok(receiver) = core.GetDevToolsProtocolEventReceiver(PCWSTR(event_name.as_ptr())) else {
        let _ = tx.send(None);
        return;
      };

      let label_ev = label_owned.clone();
      let event_handler = DevToolsProtocolEventReceivedEventHandler::create(Box::new(
        move |_sender, args| {
          if let Some(args) = args {
            let mut raw_pwstr = PWSTR::null();
            if args.ParameterObjectAsJson(&mut raw_pwstr).is_ok() {
              let json_str = take_pwstr(raw_pwstr);
              if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) {
                let sid = val.get("sessionId").and_then(|v| v.as_i64());
                if let Some(data) = val.get("data").and_then(|v| v.as_str()) {
                  if !data.is_empty() {
                    enqueue_decode(generation, &label_ev, data.to_string(), sid);
                  } else if let Some(sid) = sid {
                    send_screencast_ack(shared(), &label_ev, generation, sid);
                  }
                } else if let Some(sid) = sid {
                  send_screencast_ack(shared(), &label_ev, generation, sid);
                }
              }
            }
          }
          Ok(())
        },
      ));

      let mut token: i64 = 0;
      if receiver
        .add_DevToolsProtocolEventReceived(&event_handler, &mut token)
        .is_err()
      {
        let _ = tx.send(None);
        return;
      }

      // Start live push screencast
      let start_method = utf16_null("Page.startScreencast");
      let start_params = utf16_null(&params_json);
      let start_handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
      let _ = core.CallDevToolsProtocolMethod(
        PCWSTR(start_method.as_ptr()),
        PCWSTR(start_params.as_ptr()),
        &start_handler,
      );

      // Immediately also grab the current composited GPU surface so static pages / WASM show at once
      let shot_method = utf16_null("Page.captureScreenshot");
      let shot_params = utf16_null(r#"{"format":"jpeg","quality":76,"fromSurface":true}"#);
      let label_shot = label_owned.clone();
      let shot_handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(
        move |hr, json_str| {
          if hr.is_ok() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&json_str) {
              if let Some(data) = val.get("data").and_then(|v| v.as_str()) {
                if !data.is_empty() {
                  enqueue_decode(generation, &label_shot, data.to_string(), None);
                }
              }
            }
          }
          Ok(())
        },
      ));
      let _ = core.CallDevToolsProtocolMethod(
        PCWSTR(shot_method.as_ptr()),
        PCWSTR(shot_params.as_ptr()),
        &shot_handler,
      );

      let _ = tx.send(Some(token));
    });

    if res.is_err() {
      return None;
    }
    rx.recv_timeout(std::time::Duration::from_millis(800)).ok().flatten()
  }

  fn stop_screencast_on_webview(app: &AppHandle, label: &str, token: i64) {
    let Some(wv) = app.get_webview(label) else { return };
    let _ = wv.with_webview(move |platform_wv| unsafe {
      let Ok(core) = platform_wv.controller().CoreWebView2() else { return };
      let stop_method = utf16_null("Page.stopScreencast");
      let empty_params = utf16_null("{}");
      let stop_handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
      let _ = core.CallDevToolsProtocolMethod(
        PCWSTR(stop_method.as_ptr()),
        PCWSTR(empty_params.as_ptr()),
        &stop_handler,
      );
      let event_name = utf16_null("Page.screencastFrame");
      if let Ok(receiver) = core.GetDevToolsProtocolEventReceiver(PCWSTR(event_name.as_ptr())) {
        let _ = receiver.remove_DevToolsProtocolEventReceived(token);
      }
    });
  }

  fn restart_screencast_params_only(app: &AppHandle, label: &str, max_w: u32, max_h: u32) {
    let Some(wv) = app.get_webview(label) else { return };
    let params_json = format!(
      r#"{{"format":"jpeg","quality":76,"maxWidth":{},"maxHeight":{},"everyNthFrame":1}}"#,
      max_w.clamp(480, 1280),
      max_h.clamp(320, 800),
    );
    let _ = wv.with_webview(move |platform_wv| unsafe {
      let Ok(core) = platform_wv.controller().CoreWebView2() else { return };
      let start_method = utf16_null("Page.startScreencast");
      let start_params = utf16_null(&params_json);
      let start_handler = CallDevToolsProtocolMethodCompletedHandler::create(Box::new(|_, _| Ok(())));
      let _ = core.CallDevToolsProtocolMethod(
        PCWSTR(start_method.as_ptr()),
        PCWSTR(start_params.as_ptr()),
        &start_handler,
      );
    });
  }

  // ── Off-Screen Minimize Parking Host (keeps WebView2 GPU compositor 100% live) ──

  unsafe extern "system" fn parking_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
  }

  /// Must be called on the WebView2 UI thread (inside `wv.with_webview`).
  unsafe fn ensure_parking_hwnd_on_ui_thread(s: &PipShared, phys_w: i32, phys_h: i32) -> Option<HWND> {
    let existing = s.parking_hwnd_raw.load(Ordering::SeqCst);
    let off_x = GetSystemMetrics(SM_XVIRTUALSCREEN) - phys_w - 4000;
    let off_y = GetSystemMetrics(SM_YVIRTUALSCREEN) - phys_h - 4000;

    if existing != 0 {
      let hwnd = HWND(existing as *mut _);
      if IsWindow(Some(hwnd)).as_bool() {
        let _ = SetWindowPos(
          hwnd,
          None,
          off_x,
          off_y,
          phys_w.max(240),
          phys_h.max(160),
          SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        return Some(hwnd);
      }
    }

    let hinstance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
    let class_name = w!("FobOffscreenParkingHost");
    let wc = WNDCLASSEXW {
      cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
      lpfnWndProc: Some(parking_wndproc),
      hInstance: hinstance,
      lpszClassName: class_name,
      ..Default::default()
    };
    let _ = RegisterClassExW(&wc);

    let hwnd = CreateWindowExW(
      WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
      class_name,
      w!(""),
      WS_POPUP | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
      off_x,
      off_y,
      phys_w.max(240),
      phys_h.max(160),
      None,
      None,
      Some(hinstance),
      None,
    )
    .ok()?;

    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    s.parking_hwnd_raw.store(hwnd.0 as isize, Ordering::SeqCst);
    Some(hwnd)
  }

  fn park_webview(app: &AppHandle, label: &str, phys_w: i32, phys_h: i32) {
    let s = shared();
    let w = phys_w.max(240);
    let h = phys_h.max(160);

    // Check if already parked with identical dimensions
    if let Ok(guard) = s.parked.lock() {
      if let Some(info) = guard.get(label) {
        if info.phys_w == w && info.phys_h == h {
          return;
        }
      }
    }

    let Some(wv) = app.get_webview(label) else { return };
    let label_owned = label.to_string();
    let s_cb = s.clone();
    let _ = wv.with_webview(move |platform_wv| unsafe {
      let controller = platform_wv.controller();
      let Some(parking_hwnd) = ensure_parking_hwnd_on_ui_thread(&s_cb, w, h) else {
        return;
      };

      let already_parked = s_cb
        .parked
        .lock()
        .ok()
        .map_or(false, |g| g.contains_key(&label_owned));

      if !already_parked {
        let mut orig_parent = HWND::default();
        if controller.ParentWindow(&mut orig_parent).is_ok()
          && !orig_parent.0.is_null()
          && orig_parent != parking_hwnd
        {
          if let Ok(mut g) = s_cb.parked.lock() {
            g.insert(
              label_owned.clone(),
              ParkedWebview {
                orig_parent: orig_parent.0 as isize,
                phys_w: w,
                phys_h: h,
              },
            );
          }
        }
      } else if let Ok(mut g) = s_cb.parked.lock() {
        if let Some(info) = g.get_mut(&label_owned) {
          info.phys_w = w;
          info.phys_h = h;
        }
      }

      let _ = controller.SetParentWindow(parking_hwnd);
      let _ = controller.SetBounds(RECT {
        left: 0,
        top: 0,
        right: w,
        bottom: h,
      });
      let _ = controller.SetIsVisible(true);
      let _ = controller.NotifyParentWindowPositionChanged();
    });
  }

  fn unpark_webview(app: &AppHandle, label: &str) {
    let s = shared();
    let entry = s.parked.lock().ok().and_then(|mut g| g.remove(label));
    let Some(info) = entry else { return };
    let Some(wv) = app.get_webview(label) else { return };

    let orig_parent_raw = info.orig_parent;
    let _ = wv.with_webview(move |platform_wv| unsafe {
      let orig_parent = HWND(orig_parent_raw as *mut _);
      if !orig_parent.0.is_null() && IsWindow(Some(orig_parent)).as_bool() {
        let controller = platform_wv.controller();
        let _ = controller.SetParentWindow(orig_parent);
        let _ = controller.NotifyParentWindowPositionChanged();
      }
    });
  }

  fn unpark_all_webviews(app: &AppHandle) {
    let s = shared();
    let labels: Vec<String> = s
      .parked
      .lock()
      .ok()
      .map(|g| g.keys().cloned().collect())
      .unwrap_or_default();
    for label in labels {
      unpark_webview(app, &label);
    }
    let parking_raw = s.parking_hwnd_raw.load(Ordering::SeqCst);
    if parking_raw != 0 {
      if let Some(main_wv) = app.get_webview("main") {
        let _ = main_wv.with_webview(move |_| unsafe {
          let hwnd = HWND(parking_raw as *mut _);
          if IsWindow(Some(hwnd)).as_bool() {
            let _ = ShowWindow(hwnd, SW_HIDE);
          }
        });
      }
    }
  }

  pub fn on_webview_closing(app: &AppHandle, label: &str) {
    let s = shared();
    // Detach screencast if this webview was the active PiP source
    let detached = {
      let mut guard = match s.attached.lock() {
        Ok(g) => g,
        Err(_) => return,
      };
      if guard.as_ref().map_or(false, |a| a.label == label) {
        guard.take()
      } else {
        None
      }
    };
    if let Some(att) = detached {
      s.generation.fetch_add(1, Ordering::SeqCst);
      stop_screencast_on_webview(app, &att.label, att.token);
    }
    unpark_webview(app, label);
    notify_state_changed();
  }

  pub fn sync_minimize_parking(
    app: &AppHandle,
    minimized: bool,
    active_label: Option<&str>,
    phys_w: i32,
    phys_h: i32,
  ) {
    let s = shared();
    if !minimized || !s.open.load(Ordering::SeqCst) {
      unpark_all_webviews(app);
      return;
    }

    let Some(target) = active_label else {
      unpark_all_webviews(app);
      return;
    };

    // Unpark any previously parked non-active tab first
    let others: Vec<String> = s
      .parked
      .lock()
      .ok()
      .map(|g| g.keys().filter(|k| k.as_str() != target).cloned().collect())
      .unwrap_or_default();
    for other in others {
      unpark_webview(app, &other);
    }

    park_webview(app, target, phys_w, phys_h);
  }

  // ── Supervisor Loop (Event-driven + lightweight watchdog) ────────────────────

  struct ActiveTabSnapshot {
    label: String,
    url: String,
    status: String,
    device_name: Option<String>,
    loading: bool,
    phys_w: i32,
    phys_h: i32,
    main_minimized: bool,
  }

  async fn read_header_meta(mgr_arc: &SpaceManagerHandle) -> Option<HeaderMeta> {
    let mgr = mgr_arc.lock().await;
    let space_id = mgr.active_space_id.as_ref()?;
    let space = mgr.spaces.get(space_id)?;
    let tab_id = space.active_tab_id.as_ref()?;
    let tab = space.tabs.iter().find(|t| &t.id == tab_id)?;
    let s_state = space.to_state();
    let device_name = s_state.viewport.and_then(|v| v.device_name);
    let title = match device_name {
      Some(dev) if !dev.is_empty() => format!("{} · {}", dev, tab.url),
      _ if !tab.url.is_empty() => tab.url.clone(),
      _ => "En espera".into(),
    };
    Some(HeaderMeta {
      status: s_state.status,
      title,
      has_tab: true,
    })
  }

  async fn snapshot_active_tab(
    app: &AppHandle,
    mgr_arc: &SpaceManagerHandle,
  ) -> Option<ActiveTabSnapshot> {
    let main_minimized = app
      .get_window("main")
      .map(|w| {
        let iconic = w.is_minimized().unwrap_or(false);
        let zero = w
          .inner_size()
          .map(|sz| sz.width < 100 || sz.height < 100)
          .unwrap_or(false);
        iconic || zero
      })
      .unwrap_or(false);

    let mgr = mgr_arc.lock().await;
    let (phys_w, phys_h) = mgr.active_tab_viewport_physical();
    let space_id = mgr.active_space_id.as_ref()?;
    let space = mgr.spaces.get(space_id)?;
    let tab_id = space.active_tab_id.as_ref()?;
    let tab = space.tabs.iter().find(|t| &t.id == tab_id)?;
    let s_state = space.to_state();
    Some(ActiveTabSnapshot {
      label: tab.label.clone(),
      url: tab.url.clone(),
      status: s_state.status,
      device_name: s_state.viewport.and_then(|v| v.device_name),
      loading: tab.loading,
      phys_w,
      phys_h,
      main_minimized,
    })
  }

  async fn run_pip_supervisor(app: AppHandle, mgr_arc: SpaceManagerHandle) {
    let s = shared();
    let mut last_nav_bump = s.nav_bump.load(Ordering::SeqCst);
    let mut last_kick_ms: u64 = 0;

    while s.open.load(Ordering::SeqCst) {
      let snap = snapshot_active_tab(&app, &mgr_arc).await;
      let cur_nav_bump = s.nav_bump.load(Ordering::SeqCst);
      let nav_triggered = cur_nav_bump != last_nav_bump;
      last_nav_bump = cur_nav_bump;

      match snap {
        None => {
          // No active tab -> detach any stream, unpark, show standby
          let old = s.attached.lock().ok().and_then(|mut g| g.take());
          if let Some(att) = old {
            s.generation.fetch_add(1, Ordering::SeqCst);
            stop_screencast_on_webview(&app, &att.label, att.token);
          }
          unpark_all_webviews(&app);

          let mut changed = false;
          if let Ok(mut f) = s.frame.lock() {
            if f.is_some() {
              *f = None;
              changed = true;
            }
          }
          if let Ok(mut h) = s.header.lock() {
            if h.has_tab || h.status != "standby" {
              h.status = "standby".into();
              h.title = "En espera".into();
              h.has_tab = false;
              changed = true;
            }
          }
          if changed {
            request_pip_redraw(s);
          }
        }
        Some(tab) => {
          // 1. Update header metadata immediately if changed
          let new_title = match &tab.device_name {
            Some(dev) if !dev.is_empty() => format!("{} · {}", dev, tab.url),
            _ if !tab.url.is_empty() => tab.url.clone(),
            _ => "En espera".into(),
          };
          let mut header_changed = false;
          if let Ok(mut h) = s.header.lock() {
            if h.status != tab.status || h.title != new_title || !h.has_tab {
              h.status = tab.status.clone();
              h.title = new_title;
              h.has_tab = true;
              header_changed = true;
            }
          }
          if header_changed {
            request_pip_redraw(s);
          }

          // 2. Keep active tab parked off-screen whenever main window is minimized
          sync_minimize_parking(
            &app,
            tab.main_minimized,
            Some(&tab.label),
            tab.phys_w,
            tab.phys_h,
          );

          // 3. Attach / re-attach CDP screencast when tab switches, URL changes, or PiP resized
          let cap_w = s.capture_w.load(Ordering::SeqCst);
          let cap_h = s.capture_h.load(Ordering::SeqCst);

          let action = {
            let guard = s.attached.lock().ok();
            match guard.as_deref().and_then(|g| g.as_ref()) {
              None => 1, // attach fresh
              Some(att) if att.label != tab.label => 1, // tab switched
              Some(att)
                if nav_triggered
                  || att.url != tab.url
                  || (att.loading && !tab.loading) =>
              {
                2 // navigation occurred -> re-kick screencast + immediate screenshot
              }
              Some(att)
                if (att.cap_w as i32 - cap_w as i32).abs() > 96
                  || (att.cap_h as i32 - cap_h as i32).abs() > 64 =>
              {
                3 // PiP resized significantly -> update screencast resolution
              }
              Some(_) => 0,
            }
          };

          if action == 1 {
            let old = s.attached.lock().ok().and_then(|mut g| g.take());
            if let Some(att) = old {
              stop_screencast_on_webview(&app, &att.label, att.token);
            }
            let new_gen = s.generation.fetch_add(1, Ordering::SeqCst) + 1;
            if let Some(token) = start_screencast_on_webview(&app, &tab.label, new_gen, cap_w, cap_h) {
              if let Ok(mut g) = s.attached.lock() {
                *g = Some(AttachedStream {
                  label: tab.label.clone(),
                  token,
                  url: tab.url.clone(),
                  loading: tab.loading,
                  cap_w,
                  cap_h,
                });
              }
              last_kick_ms = now_ms();
            }
          } else if action == 2 {
            let cur_gen = s.generation.load(Ordering::SeqCst);
            if let Ok(mut g) = s.attached.lock() {
              if let Some(att) = g.as_mut() {
                att.url = tab.url.clone();
                att.loading = tab.loading;
              }
            }
            // Cross-origin / WASM navigation safety: re-ensure screencast on the new RenderFrameHost
            restart_screencast_params_only(&app, &tab.label, cap_w, cap_h);
            trigger_immediate_screenshot(&app, &tab.label, cur_gen);
            last_kick_ms = now_ms();
          } else if action == 3 {
            if let Ok(mut g) = s.attached.lock() {
              if let Some(att) = g.as_mut() {
                att.cap_w = cap_w;
                att.cap_h = cap_h;
              }
            }
            restart_screencast_params_only(&app, &tab.label, cap_w, cap_h);
          } else {
            // 4. Watchdog for WASM / initial startup / working-agent liveness:
            //    - If we haven't received ANY frame yet for this attached tab, retry screenshot every 450ms
            //    - If agent is actively working or tab is loading and >1200ms since last frame, force refresh
            let now = now_ms();
            let cur_gen = s.generation.load(Ordering::SeqCst);
            let has_frame_for_gen = s.last_attached_frame_gen.load(Ordering::SeqCst) == cur_gen;
            let frame_age = now.saturating_sub(s.last_frame_ms.load(Ordering::SeqCst));

            if !has_frame_for_gen && now.saturating_sub(last_kick_ms) >= 450 {
              restart_screencast_params_only(&app, &tab.label, cap_w, cap_h);
              trigger_immediate_screenshot(&app, &tab.label, cur_gen);
              last_kick_ms = now;
            } else if (tab.status == "working" || tab.loading)
              && frame_age >= 1200
              && now.saturating_sub(last_kick_ms) >= 1200
            {
              restart_screencast_params_only(&app, &tab.label, cap_w, cap_h);
              trigger_immediate_screenshot(&app, &tab.label, cur_gen);
              last_kick_ms = now;
            }
          }
        }
      }

      // Wait until either state changes (0ms latency) or lightweight 450ms watchdog tick
      tokio::select! {
        _ = s.state_notify.notified() => {}
        _ = tokio::time::sleep(tokio::time::Duration::from_millis(450)) => {}
      }
    }

    // Cleanup on PiP close: stop active screencast and restore any parked webviews back to main
    let old = s.attached.lock().ok().and_then(|mut g| g.take());
    if let Some(att) = old {
      s.generation.fetch_add(1, Ordering::SeqCst);
      stop_screencast_on_webview(&app, &att.label, att.token);
    }
    unpark_all_webviews(&app);

    // Re-run main layout if main is currently visible (not minimized)
    let mgr = mgr_arc.lock().await;
    mgr.layout();
  }

  // ── Native Win32 Always-on-Top PiP Window ────────────────────────────────────

  fn header_button_rects(client: RECT, dpi: i32) -> (RECT, RECT, i32) {
    let hdr_h = scale_px(HEADER_LOGICAL_H, dpi);
    let btn_w = scale_px(26, dpi);
    let btn_h = scale_px(22, dpi);
    let pad_r = scale_px(6, dpi);
    let gap = scale_px(4, dpi);
    let top = (hdr_h - btn_h) / 2;

    let close_rect = RECT {
      left: client.right - pad_r - btn_w,
      top,
      right: client.right - pad_r,
      bottom: top + btn_h,
    };
    let restore_rect = RECT {
      left: close_rect.left - gap - btn_w,
      top,
      right: close_rect.left - gap,
      bottom: top + btn_h,
    };
    (restore_rect, close_rect, hdr_h)
  }

  fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
  }

  fn hit_button(client: RECT, dpi: i32, x: i32, y: i32) -> HoverButton {
    let (restore_r, close_r, _) = header_button_rects(client, dpi);
    if pt_in_rect(close_r, x, y) {
      HoverButton::Close
    } else if pt_in_rect(restore_r, x, y) {
      HoverButton::Restore
    } else {
      HoverButton::None
    }
  }

  fn restore_main_window_now() {
    let s = shared();
    let app = s.app_handle.lock().ok().and_then(|g| g.clone());
    let mgr = s.mgr_handle.lock().ok().and_then(|g| g.clone());
    if let Some(app) = app {
      unpark_all_webviews(&app);
      if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
      }
      if let Some(mgr_arc) = mgr {
        tauri::async_runtime::spawn(async move {
          tokio::time::sleep(tokio::time::Duration::from_millis(60)).await;
          let mgr = mgr_arc.lock().await;
          mgr.layout();
        });
      }
    }
  }

  unsafe fn paint_pip_window(hwnd: HWND) {
    let s = shared();
    let mut ps = PAINTSTRUCT::default();
    let hdc = BeginPaint(hwnd, &mut ps);
    if hdc.0.is_null() {
      return;
    }

    let mut client = RECT::default();
    let _ = GetClientRect(hwnd, &mut client);
    let cw = (client.right - client.left).max(1);
    let ch = (client.bottom - client.top).max(1);
    let dpi = s.dpi.load(Ordering::Relaxed).max(96);

    // Double-buffered memory DC -> zero flicker during live resize & streaming
    let mem_dc = CreateCompatibleDC(Some(hdc));
    let mem_bmp = CreateCompatibleBitmap(hdc, cw, ch);
    let old_bmp = SelectObject(mem_dc, mem_bmp.into());

    let (restore_rect, close_rect, hdr_h) = header_button_rects(client, dpi);

    // 1. Fill stage background (#050608)
    let stage_brush = CreateSolidBrush(rgb(5, 6, 8));
    let stage_rect = RECT {
      left: 0,
      top: hdr_h,
      right: cw,
      bottom: ch,
    };
    FillRect(mem_dc, &stage_rect, stage_brush);
    let _ = DeleteObject(stage_brush.into());

    // 2. Paint header bar (#0e1015) + bottom hairline (#232732)
    let hdr_brush = CreateSolidBrush(rgb(14, 16, 21));
    let hdr_rect = RECT {
      left: 0,
      top: 0,
      right: cw,
      bottom: hdr_h,
    };
    FillRect(mem_dc, &hdr_rect, hdr_brush);
    let _ = DeleteObject(hdr_brush.into());

    let line_brush = CreateSolidBrush(rgb(35, 39, 50));
    let line_rect = RECT {
      left: 0,
      top: (hdr_h - 1).max(0),
      right: cw,
      bottom: hdr_h,
    };
    FillRect(mem_dc, &line_rect, line_brush);
    let _ = DeleteObject(line_brush.into());

    let header_meta = s
      .header
      .lock()
      .map(|g| g.clone())
      .unwrap_or_default();

    // 3. Status dot
    let dot_color = match header_meta.status.as_str() {
      "working" => rgb(167, 139, 250),    // #a78bfa
      "ready" => rgb(52, 211, 153),       // #34d399
      "needs_user" => rgb(251, 191, 36),  // #fbbf24
      "loading" => rgb(56, 189, 248),     // #38bdf8
      _ => rgb(100, 108, 124),            // standby muted
    };
    let dot_d = scale_px(7, dpi).max(6);
    let dot_x = scale_px(11, dpi);
    let dot_y = (hdr_h - dot_d) / 2;
    let dot_brush = CreateSolidBrush(dot_color);
    let old_brush = SelectObject(mem_dc, dot_brush.into());
    let old_pen = SelectObject(mem_dc, GetStockObject(NULL_PEN));
    let _ = Ellipse(mem_dc, dot_x, dot_y, dot_x + dot_d, dot_y + dot_d);
    SelectObject(mem_dc, old_brush);
    SelectObject(mem_dc, old_pen);
    let _ = DeleteObject(dot_brush.into());

    // 4. Header title text
    let title_font_h = -scale_px(12, dpi);
    let title_font: HFONT = CreateFontW(
      title_font_h,
      0,
      0,
      0,
      FW_SEMIBOLD.0 as i32,
      0,
      0,
      0,
      DEFAULT_CHARSET,
      OUT_DEFAULT_PRECIS,
      CLIP_DEFAULT_PRECIS,
      CLEARTYPE_QUALITY,
      (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
      w!("Segoe UI"),
    );
    let old_font = SelectObject(mem_dc, title_font.into());
    SetBkMode(mem_dc, TRANSPARENT);
    SetTextColor(mem_dc, rgb(214, 219, 229));

    let mut title_rect = RECT {
      left: dot_x + dot_d + scale_px(8, dpi),
      top: 0,
      right: (restore_rect.left - scale_px(6, dpi)).max(dot_x + dot_d + 12),
      bottom: hdr_h - 1,
    };
    let mut title_w = utf16_null(&header_meta.title);
    let title_len = title_w.len().saturating_sub(1);
    let _ = DrawTextW(
      mem_dc,
      &mut title_w[..title_len],
      &mut title_rect,
      DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );
    SelectObject(mem_dc, old_font);
    let _ = DeleteObject(title_font.into());

    // 5. Header action buttons (Restore + Close)
    let hover = s.hover.lock().map(|g| *g).unwrap_or(HoverButton::None);
    draw_restore_button(mem_dc, restore_rect, dpi, hover == HoverButton::Restore);
    draw_close_button(mem_dc, close_rect, dpi, hover == HoverButton::Close);

    // 6. Stage content: decoded GPU frame (object-fit: contain) or standby message
    let frame_opt = s.frame.lock().ok().and_then(|g| g.clone());
    let stage_w = cw;
    let stage_h = (ch - hdr_h).max(1);

    if let Some(frame) = frame_opt {
      let fw = frame.width as f64;
      let fh = frame.height as f64;
      let sw = stage_w as f64;
      let sh = stage_h as f64;
      let scale = (sw / fw).min(sh / fh);
      let dst_w = (fw * scale).round().max(1.0) as i32;
      let dst_h = (fh * scale).round().max(1.0) as i32;
      let dst_x = (stage_w - dst_w) / 2;
      let dst_y = hdr_h + (stage_h - dst_h) / 2;

      let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
          biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
          biWidth: frame.width as i32,
          biHeight: -(frame.height as i32), // top-down DIB
          biPlanes: 1,
          biBitCount: 32,
          biCompression: BI_RGB.0,
          biSizeImage: 0,
          biXPelsPerMeter: 0,
          biYPelsPerMeter: 0,
          biClrUsed: 0,
          biClrImportant: 0,
        },
        bmiColors: [Default::default()],
      };

      let _ = SetStretchBltMode(mem_dc, HALFTONE);
      let _ = SetBrushOrgEx(mem_dc, 0, 0, None);
      let _ = StretchDIBits(
        mem_dc,
        dst_x,
        dst_y,
        dst_w,
        dst_h,
        0,
        0,
        frame.width as i32,
        frame.height as i32,
        Some(frame.bgra.as_ptr() as *const _),
        &bmi,
        DIB_RGB_COLORS,
        SRCCOPY,
      );
    } else {
      let msg = if header_meta.has_tab {
        "Conectando vista en vivo…"
      } else {
        "Esperando actividad del agente…"
      };
      let body_font: HFONT = CreateFontW(
        -scale_px(13, dpi),
        0,
        0,
        0,
        FW_NORMAL.0 as i32,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        CLEARTYPE_QUALITY,
        (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
        w!("Segoe UI"),
      );
      let old_f = SelectObject(mem_dc, body_font.into());
      SetBkMode(mem_dc, TRANSPARENT);
      SetTextColor(mem_dc, rgb(132, 139, 154));
      let mut msg_rect = RECT {
        left: scale_px(16, dpi),
        top: hdr_h + (stage_h / 2) - scale_px(12, dpi),
        right: (cw - scale_px(16, dpi)).max(scale_px(32, dpi)),
        bottom: ch - scale_px(12, dpi),
      };
      let mut msg_w = utf16_null(msg);
      let msg_len = msg_w.len().saturating_sub(1);
      let _ = DrawTextW(
        mem_dc,
        &mut msg_w[..msg_len],
        &mut msg_rect,
        DT_CENTER | DT_WORDBREAK,
      );
      SelectObject(mem_dc, old_f);
      let _ = DeleteObject(body_font.into());
    }

    // Subtle 1px outer frame border so PiP pops cleanly over dark windows
    let border_pen: HPEN = CreatePen(PS_SOLID, 1, rgb(42, 46, 58));
    let prev_p = SelectObject(mem_dc, border_pen.into());
    let prev_b = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
    let _ = RoundRect(mem_dc, 0, 0, cw, ch, 0, 0);
    SelectObject(mem_dc, prev_p);
    SelectObject(mem_dc, prev_b);
    let _ = DeleteObject(border_pen.into());

    let _ = BitBlt(hdc, 0, 0, cw, ch, Some(mem_dc), 0, 0, SRCCOPY);
    SelectObject(mem_dc, old_bmp);
    let _ = DeleteObject(mem_bmp.into());
    let _ = DeleteDC(mem_dc);
    let _ = EndPaint(hwnd, &ps);
  }

  unsafe fn draw_button_bg(hdc: windows::Win32::Graphics::Gdi::HDC, r: RECT, dpi: i32, color: COLORREF) {
    let rad = scale_px(5, dpi);
    let brush: HBRUSH = CreateSolidBrush(color);
    let old_b = SelectObject(hdc, brush.into());
    let old_p = SelectObject(hdc, GetStockObject(NULL_PEN));
    let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, rad, rad);
    SelectObject(hdc, old_b);
    SelectObject(hdc, old_p);
    let _ = DeleteObject(brush.into());
  }

  unsafe fn draw_restore_button(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    r: RECT,
    dpi: i32,
    hovered: bool,
  ) {
    if hovered {
      draw_button_bg(hdc, r, dpi, rgb(40, 44, 56));
    }
    let stroke = if hovered { rgb(255, 255, 255) } else { rgb(172, 178, 192) };
    let pen_w = scale_px(1, dpi).max(1);
    let pen = CreatePen(PS_SOLID, pen_w, stroke);
    let old_p = SelectObject(hdc, pen.into());
    let old_b = SelectObject(hdc, GetStockObject(NULL_BRUSH));

    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let hw = scale_px(5, dpi);
    let hh = scale_px(4, dpi);
    let _ = RoundRect(hdc, cx - hw, cy - hh, cx + hw + 1, cy + hh + 1, scale_px(2, dpi), scale_px(2, dpi));
    // Diagonal arrow inside
    let a = scale_px(2, dpi);
    let _ = MoveToEx(hdc, cx - a, cy + a, None);
    let _ = LineTo(hdc, cx + a + 1, cy - a - 1);
    let _ = MoveToEx(hdc, cx, cy - a, None);
    let _ = LineTo(hdc, cx + a + 1, cy - a);
    let _ = LineTo(hdc, cx + a, cy + 1);

    SelectObject(hdc, old_p);
    SelectObject(hdc, old_b);
    let _ = DeleteObject(pen.into());
  }

  unsafe fn draw_close_button(
    hdc: windows::Win32::Graphics::Gdi::HDC,
    r: RECT,
    dpi: i32,
    hovered: bool,
  ) {
    if hovered {
      draw_button_bg(hdc, r, dpi, rgb(96, 30, 36));
    }
    let stroke = if hovered { rgb(252, 165, 165) } else { rgb(172, 178, 192) };
    let pen_w = scale_px(1, dpi).max(1);
    let pen = CreatePen(PS_SOLID, pen_w, stroke);
    let old_p = SelectObject(hdc, pen.into());

    let cx = (r.left + r.right) / 2;
    let cy = (r.top + r.bottom) / 2;
    let d = scale_px(4, dpi);
    let _ = MoveToEx(hdc, cx - d, cy - d, None);
    let _ = LineTo(hdc, cx + d + 1, cy + d + 1);
    let _ = MoveToEx(hdc, cx + d, cy - d, None);
    let _ = LineTo(hdc, cx - d - 1, cy + d + 1);

    SelectObject(hdc, old_p);
    let _ = DeleteObject(pen.into());
  }

  unsafe extern "system" fn pip_wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
  ) -> LRESULT {
    let s = shared();
    match msg {
      WM_NCCALCSIZE => {
        // Returning 0 removes the standard Windows caption while preserving DWM shadow & Win11 rounded corners
        if wparam.0 != 0 {
          return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
      }
      WM_ERASEBKGND => LRESULT(1),
      WM_PIP_REDRAW => {
        let _ = InvalidateRect(Some(hwnd), None, false);
        LRESULT(0)
      }
      WM_PAINT => {
        paint_pip_window(hwnd);
        LRESULT(0)
      }
      WM_DPICHANGED => {
        let new_dpi = (wparam.0 & 0xFFFF) as i32;
        if new_dpi >= 96 {
          s.dpi.store(new_dpi, Ordering::Relaxed);
        }
        let suggested = *(lparam.0 as *const RECT);
        let _ = SetWindowPos(
          hwnd,
          None,
          suggested.left,
          suggested.top,
          suggested.right - suggested.left,
          suggested.bottom - suggested.top,
          SWP_NOZORDER | SWP_NOACTIVATE,
        );
        let _ = InvalidateRect(Some(hwnd), None, false);
        LRESULT(0)
      }
      WM_GETMINMAXINFO => {
        let dpi = s.dpi.load(Ordering::Relaxed).max(96);
        let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
        mmi.ptMinTrackSize = POINT {
          x: scale_px(MIN_LOGICAL_W, dpi),
          y: scale_px(MIN_LOGICAL_H, dpi),
        };
        LRESULT(0)
      }
      WM_SIZE | WM_MOVE => {
        if !IsIconic(hwnd).as_bool() {
          let mut wr = RECT::default();
          if GetWindowRect(hwnd, &mut wr).is_ok() {
            let w = wr.right - wr.left;
            let h = wr.bottom - wr.top;
            if w >= 200 && h >= 140 {
              if let Ok(mut g) = s.saved_geom.lock() {
                *g = Some(SavedGeometry {
                  x: wr.left,
                  y: wr.top,
                  w,
                  h,
                });
              }
            }
          }
          if msg == WM_SIZE {
            let mut cr = RECT::default();
            if GetClientRect(hwnd, &mut cr).is_ok() {
              let dpi = s.dpi.load(Ordering::Relaxed).max(96);
              let hdr_h = scale_px(HEADER_LOGICAL_H, dpi);
              // Target sharp capture resolution matched to PiP size (with sensible cap for low-end CPUs)
              let cw = ((cr.right - cr.left).max(320) as u32).saturating_mul(5) / 4;
              let ch = ((cr.bottom - cr.top - hdr_h).max(200) as u32).saturating_mul(5) / 4;
              s.capture_w.store(cw.clamp(540, 1120), Ordering::SeqCst);
              s.capture_h.store(ch.clamp(340, 720), Ordering::SeqCst);
              s.state_notify.notify_one();
            }
            let _ = InvalidateRect(Some(hwnd), None, false);
          }
        }
        LRESULT(0)
      }
      WM_NCHITTEST => {
        let sx = (lparam.0 & 0xFFFF) as i16 as i32;
        let sy = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let mut wr = RECT::default();
        let _ = GetWindowRect(hwnd, &mut wr);
        let dpi = s.dpi.load(Ordering::Relaxed).max(96);
        let border = scale_px(6, dpi);
        let corner = scale_px(12, dpi);

        let lx = sx - wr.left;
        let ly = sy - wr.top;
        let w = wr.right - wr.left;
        let h = wr.bottom - wr.top;

        let on_left = lx < border;
        let on_right = lx >= w - border;
        let on_top = ly < border;
        let on_bottom = ly >= h - border;

        if lx < corner && ly < corner {
          return LRESULT(HTTOPLEFT as isize);
        }
        if lx >= w - corner && ly < corner {
          return LRESULT(HTTOPRIGHT as isize);
        }
        if lx < corner && ly >= h - corner {
          return LRESULT(HTBOTTOMLEFT as isize);
        }
        if lx >= w - corner && ly >= h - corner {
          return LRESULT(HTBOTTOMRIGHT as isize);
        }
        if on_left {
          return LRESULT(HTLEFT as isize);
        }
        if on_right {
          return LRESULT(HTRIGHT as isize);
        }
        if on_top {
          return LRESULT(HTTOP as isize);
        }
        if on_bottom {
          return LRESULT(HTBOTTOM as isize);
        }

        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let hdr_h = scale_px(HEADER_LOGICAL_H, dpi);
        if ly < hdr_h {
          // Keep buttons clickable as client area; rest of header drags window natively
          if hit_button(cr, dpi, lx, ly) != HoverButton::None {
            return LRESULT(HTCLIENT as isize);
          }
          return LRESULT(HTCAPTION as isize);
        }
        LRESULT(HTCLIENT as isize)
      }
      WM_SETCURSOR => {
        let hit = (lparam.0 & 0xFFFF) as u32;
        if hit == HTCLIENT {
          let hover = s.hover.lock().map(|g| *g).unwrap_or(HoverButton::None);
          let cursor_id = if hover != HoverButton::None { IDC_HAND } else { IDC_ARROW };
          if let Ok(cur) = LoadCursorW(None, cursor_id) {
            SetCursor(Some(cur));
            return LRESULT(1);
          }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
      }
      WM_MOUSEMOVE => {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let dpi = s.dpi.load(Ordering::Relaxed).max(96);
        let next = hit_button(cr, dpi, x, y);

        if !s.tracking_mouse.swap(true, Ordering::Relaxed) {
          let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
          };
          let _ = TrackMouseEvent(&mut tme);
        }

        let mut changed = false;
        if let Ok(mut g) = s.hover.lock() {
          if *g != next {
            *g = next;
            changed = true;
          }
        }
        if changed {
          let hdr_h = scale_px(HEADER_LOGICAL_H, dpi);
          let hdr_r = RECT { left: 0, top: 0, right: cr.right, bottom: hdr_h };
          let _ = InvalidateRect(Some(hwnd), Some(&hdr_r), false);
        }
        LRESULT(0)
      }
      WM_MOUSELEAVE => {
        s.tracking_mouse.store(false, Ordering::Relaxed);
        let mut changed = false;
        if let Ok(mut g) = s.hover.lock() {
          if *g != HoverButton::None {
            *g = HoverButton::None;
            changed = true;
          }
        }
        if let Ok(mut p) = s.pressed.lock() {
          *p = HoverButton::None;
        }
        if changed {
          let _ = InvalidateRect(Some(hwnd), None, false);
        }
        LRESULT(0)
      }
      WM_LBUTTONDOWN => {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let dpi = s.dpi.load(Ordering::Relaxed).max(96);
        let btn = hit_button(cr, dpi, x, y);
        if let Ok(mut p) = s.pressed.lock() {
          *p = btn;
        }
        LRESULT(0)
      }
      WM_LBUTTONUP => {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let dpi = s.dpi.load(Ordering::Relaxed).max(96);
        let up_btn = hit_button(cr, dpi, x, y);
        let down_btn = s
          .pressed
          .lock()
          .map(|mut p| {
            let v = *p;
            *p = HoverButton::None;
            v
          })
          .unwrap_or(HoverButton::None);

        if down_btn != HoverButton::None && down_btn == up_btn {
          match up_btn {
            HoverButton::Close => {
              let _ = DestroyWindow(hwnd);
            }
            HoverButton::Restore => {
              restore_main_window_now();
            }
            HoverButton::None => {}
          }
        }
        LRESULT(0)
      }
      WM_NCLBUTTONDBLCLK => {
        // Double-clicking the header bar restores the main window instead of maximizing PiP
        restore_main_window_now();
        LRESULT(0)
      }
      WM_LBUTTONDBLCLK => {
        // Double-clicking the live video stage restores the main window
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let mut cr = RECT::default();
        let _ = GetClientRect(hwnd, &mut cr);
        let dpi = s.dpi.load(Ordering::Relaxed).max(96);
        if hit_button(cr, dpi, x, y) == HoverButton::None {
          restore_main_window_now();
        }
        LRESULT(0)
      }
      WM_CLOSE => {
        let _ = DestroyWindow(hwnd);
        LRESULT(0)
      }
      WM_DESTROY => {
        s.hwnd_raw.store(0, Ordering::SeqCst);
        s.open.store(false, Ordering::SeqCst);
        s.state_notify.notify_one();
        PostQuitMessage(0);
        LRESULT(0)
      }
      _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
  }

  fn run_pip_window_thread(
    s: Arc<PipShared>,
    ready_tx: std::sync::mpsc::SyncSender<Result<(), String>>,
  ) {
    unsafe {
      let Ok(hmod) = GetModuleHandleW(None) else {
        let _ = ready_tx.send(Err("GetModuleHandleW falló".into()));
        return;
      };
      let hinstance: HINSTANCE = hmod.into();
      let class_name = w!("FobNativePipWindow");
      let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();

      let wc = WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
        lpfnWndProc: Some(pip_wndproc),
        hInstance: hinstance,
        hCursor: cursor,
        hbrBackground: CreateSolidBrush(rgb(5, 6, 8)),
        lpszClassName: class_name,
        ..Default::default()
      };
      let _ = RegisterClassExW(&wc);

      // Compute initial position (remember last geometry, or bottom-right of primary work area)
      let had_saved_geom = s.saved_geom.lock().ok().map_or(false, |g| g.is_some());
      let (init_x, init_y, init_w, init_h) = if let Ok(Some(g)) = s.saved_geom.lock().map(|g| g.as_ref().map(|v| (v.x, v.y, v.w, v.h))) {
        g
      } else {
        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as *mut _), Default::default());
        let w = DEFAULT_LOGICAL_W;
        let h = DEFAULT_LOGICAL_H;
        let x = (wa.right - w - 20).max(wa.left + 20);
        let y = (wa.bottom - h - 20).max(wa.top + 20);
        (x, y, w, h)
      };

      let hwnd = match CreateWindowExW(
        WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
        class_name,
        w!("FOB · Mini vista"),
        WS_POPUP | WS_THICKFRAME | WS_CLIPCHILDREN | WS_CLIPSIBLINGS,
        init_x,
        init_y,
        init_w,
        init_h,
        None,
        None,
        Some(hinstance),
        None,
      ) {
        Ok(h) => h,
        Err(e) => {
          let _ = ready_tx.send(Err(format!("CreateWindowExW falló: {}", e)));
          return;
        }
      };

      // HiDPI adjust on first creation if we didn't have saved geometry
      let dpi = GetDpiForWindow(hwnd) as i32;
      let dpi = if dpi >= 96 { dpi } else { 96 };
      s.dpi.store(dpi, Ordering::Relaxed);
      if !had_saved_geom && dpi != 96 {
        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as *mut _), Default::default());
        let sw = scale_px(DEFAULT_LOGICAL_W, dpi);
        let sh = scale_px(DEFAULT_LOGICAL_H, dpi);
        let sx = (wa.right - sw - scale_px(20, dpi)).max(wa.left + 16);
        let sy = (wa.bottom - sh - scale_px(20, dpi)).max(wa.top + 16);
        let _ = SetWindowPos(hwnd, None, sx, sy, sw, sh, SWP_NOZORDER | SWP_NOACTIVATE);
      }

      // Windows 11 rounded corners + subtle dark border (intentionally NO DwmExtendFrameIntoClientArea:
      // extending DWM glass enables per-pixel alpha compositing, which makes GDI-painted dark/modal
      // regions transparent/see-through on Intel UHD / Windows DWM drivers!)
      let round_pref = DWMWCP_ROUND;
      let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &round_pref as *const _ as *const _,
        std::mem::size_of_val(&round_pref) as u32,
      );
      let border_col = rgb(44, 48, 60);
      let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        &border_col as *const _ as *const _,
        std::mem::size_of_val(&border_col) as u32,
      );

      s.hwnd_raw.store(hwnd.0 as isize, Ordering::SeqCst);
      let _ = ShowWindow(hwnd, SW_SHOW);
      let _ = InvalidateRect(Some(hwnd), None, false);
      let _ = ready_tx.send(Ok(()));

      let mut msg = MSG::default();
      while GetMessageW(&mut msg, None, 0, 0).into() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
      }

      s.hwnd_raw.store(0, Ordering::SeqCst);
      s.open.store(false, Ordering::SeqCst);
      s.state_notify.notify_one();
    }
  }
}

#[cfg(target_os = "windows")]
pub use imp::{
  close, is_open, notify_state_changed, notify_tab_navigated, on_webview_closing,
  sync_minimize_parking, toggle,
};
