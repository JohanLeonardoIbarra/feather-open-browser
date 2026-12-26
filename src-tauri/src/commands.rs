use tauri::{AppHandle, Manager, State};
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
pub async fn focus_main_window(
  app: AppHandle,
  state: State<'_, SpaceManagerHandle>,
) -> Result<(), String> {
  if let Some(win) = app.get_webview_window("main") {
    let _ = win.unminimize();
    let _ = win.show();
    let _ = win.set_focus();
  }
  let mgr = state.lock().await;
  mgr.layout();
  Ok(())
}

#[tauri::command]
pub async fn toggle_pip_window(
  app: AppHandle,
  state: State<'_, SpaceManagerHandle>,
) -> Result<bool, String> {
  let res = crate::pip::toggle(&app, state.inner().clone()).await;
  if let Err(ref e) = res {
    log::error!("toggle_pip_window error: {}", e);
  }
  res
}

#[tauri::command]
pub fn save_history_image(
  app: AppHandle,
  data_url: String,
  suggested_name: Option<String>,
) -> Result<String, String> {
  use base64::Engine;

  let trimmed = data_url.trim();
  let (header, b64) = trimmed
    .split_once(',')
    .ok_or_else(|| "Formato de imagen inválido.".to_string())?;
  if !header.starts_with("data:image/") || !header.contains(";base64") {
    return Err("Solo se admiten imágenes data URL en base64.".into());
  }

  let ext = if header.contains("image/jpeg") || header.contains("image/jpg") {
    "jpg"
  } else if header.contains("image/webp") {
    "webp"
  } else {
    "png"
  };

  let bytes = base64::engine::general_purpose::STANDARD
    .decode(b64.as_bytes())
    .map_err(|e| format!("Error decodificando la imagen: {}", e))?;
  if bytes.is_empty() {
    return Err("La imagen está vacía.".into());
  }

  let download_dir = app
    .path()
    .download_dir()
    .or_else(|_| app.path().desktop_dir())
    .unwrap_or_else(|_| std::env::temp_dir());
  std::fs::create_dir_all(&download_dir)
    .map_err(|e| format!("No se pudo acceder a la carpeta de descargas: {}", e))?;

  let raw_stem = suggested_name
    .as_deref()
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .unwrap_or("captura-fob");
  let leaf = raw_stem.rsplit(|c| c == '/' || c == '\\').next().unwrap_or(raw_stem);
  let stem_no_ext = leaf
    .strip_suffix(".png")
    .or_else(|| leaf.strip_suffix(".PNG"))
    .or_else(|| leaf.strip_suffix(".jpg"))
    .or_else(|| leaf.strip_suffix(".JPG"))
    .or_else(|| leaf.strip_suffix(".jpeg"))
    .or_else(|| leaf.strip_suffix(".JPEG"))
    .or_else(|| leaf.strip_suffix(".webp"))
    .unwrap_or(leaf);
  let clean_stem: String = stem_no_ext
    .chars()
    .map(|c| {
      if c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
        '-'
      } else {
        c
      }
    })
    .collect();
  let clean_stem = clean_stem.trim().trim_matches('.');
  let final_stem = if clean_stem.is_empty() { "captura-fob" } else { clean_stem };

  let mut target = download_dir.join(format!("{final_stem}.{ext}"));
  let mut idx = 2u32;
  while target.exists() && idx < 10_000 {
    target = download_dir.join(format!("{final_stem} ({idx}).{ext}"));
    idx += 1;
  }

  std::fs::write(&target, &bytes)
    .map_err(|e| format!("No se pudo guardar la imagen: {}", e))?;
  Ok(target.to_string_lossy().to_string())
}
