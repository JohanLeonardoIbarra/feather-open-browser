use tauri::{AppHandle, Emitter, Manager, State};
use crate::history::HistorySession;
use crate::space_manager::{SpaceManager, SpaceManagerHandle};
use crate::state::{ApiInfo, BrowserState, SpaceState, TabState};

#[tauri::command]
pub async fn get_state(state: State<'_, SpaceManagerHandle>) -> Result<BrowserState, String> {
  let mgr = state.lock().await;
  Ok(mgr.get_state())
}

#[tauri::command]
pub async fn create_tab(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  url: Option<String>,
) -> Result<TabState, String> {
  SpaceManager::create_tab(&state, &space_id, url, true).await
}

#[tauri::command]
pub async fn activate_tab(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  tab_id: String,
) -> Result<(), String> {
  SpaceManager::activate_tab(&state, &space_id, &tab_id).await
}

#[tauri::command]
pub async fn close_tab(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  tab_id: String,
) -> Result<(), String> {
  SpaceManager::close_tab(&state, &space_id, &tab_id).await
}

#[tauri::command]
pub async fn navigate(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  tab_id: String,
  url: String,
) -> Result<TabState, String> {
  SpaceManager::navigate(&state, &space_id, &tab_id, &url).await
}

#[tauri::command]
pub async fn go_back(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  tab_id: String,
) -> Result<(), String> {
  SpaceManager::go_back(&state, &space_id, &tab_id).await
}

#[tauri::command]
pub async fn go_forward(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  tab_id: String,
) -> Result<(), String> {
  SpaceManager::go_forward(&state, &space_id, &tab_id).await
}

#[tauri::command]
pub async fn reload(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  tab_id: String,
) -> Result<(), String> {
  SpaceManager::reload(&state, &space_id, &tab_id).await
}

#[tauri::command]
pub async fn create_space(
  state: State<'_, SpaceManagerHandle>,
  name: Option<String>,
) -> Result<SpaceState, String> {
  SpaceManager::create_space(&state, name).await
}

#[tauri::command]
pub async fn activate_space(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
) -> Result<(), String> {
  SpaceManager::activate_space(&state, &space_id).await
}

#[tauri::command]
pub async fn close_space(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
) -> Result<(), String> {
  SpaceManager::close_space(&state, &space_id).await
}

#[tauri::command]
pub async fn get_api_info(state: State<'_, Option<ApiInfo>>) -> Result<Option<ApiInfo>, String> {
  Ok(state.inner().clone())
}

#[tauri::command]
pub fn get_skill_text() -> Result<String, String> {
  Ok(crate::mcp::SKILL_MD.to_string())
}

#[tauri::command]
pub async fn get_action_history(
  state: State<'_, SpaceManagerHandle>,
) -> Result<Vec<HistorySession>, String> {
  let mgr = state.lock().await;
  Ok(mgr.history.sessions())
}

#[tauri::command]
pub async fn set_modal_open(
  state: State<'_, SpaceManagerHandle>,
  open: bool,
) -> Result<(), String> {
  let mut mgr = state.lock().await;
  mgr.modal_open = open;
  mgr.layout();
  Ok(())
}

#[tauri::command]
pub async fn set_viewport_mode(
  state: State<'_, SpaceManagerHandle>,
  space_id: String,
  mobile: bool,
) -> Result<SpaceState, String> {
  SpaceManager::set_viewport_mode(&state, &space_id, mobile).await
}

#[tauri::command]
pub async fn focus_main_window(app: AppHandle) -> Result<(), String> {
  if let Some(win) = app.get_webview_window("main") {
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
  }
  Ok(())
}

#[tauri::command]
pub async fn toggle_pip_window(
  app: AppHandle,
  state: State<'_, SpaceManagerHandle>,
) -> Result<bool, String> {
  #[cfg(not(target_os = "windows"))]
  {
    let _ = (app, state);
    return Err("La mini ventana flotante solo está disponible en Windows.".into());
  }

  #[cfg(target_os = "windows")]
  {
    if let Some(existing) = app.get_webview_window("pip") {
      let _ = existing.close();
      return Ok(false);
    }

    let pip_win = tauri::WebviewWindowBuilder::new(
      &app,
      "pip",
      tauri::WebviewUrl::App("pip.html".into()),
    )
    .title("FOB · Mini vista")
    .inner_size(400.0, 260.0)
    .min_inner_size(260.0, 180.0)
    .decorations(false)
    .always_on_top(true)
    .resizable(true)
    .build()
    .map_err(|e| format!("Error creando mini ventana: {}", e))?;

    if let Some(pip_wv) = app.get_webview("pip") {
      crate::space_manager::set_webview_devtools_enabled(&pip_wv, false);
    }

    let app_clone = app.clone();
    let mgr_arc = state.inner().clone();
    tauri::async_runtime::spawn(async move {
      loop {
        if app_clone.get_webview_window("pip").is_none() {
          break;
        }
        let frame_start = tokio::time::Instant::now();
        let frame = SpaceManager::capture_pip_frame(&mgr_arc).await;
        let payload = frame.unwrap_or_else(|| serde_json::json!({ "status": "standby" }));
        let _ = app_clone.emit_to("pip", "pip:frame", payload);
        let elapsed = frame_start.elapsed();
        let target_frame = tokio::time::Duration::from_millis(41); // ~24 FPS
        if elapsed < target_frame {
          tokio::time::sleep(target_frame - elapsed).await;
        }
      }
    });

    let _ = pip_win.show();
    Ok(true)
  }
}
