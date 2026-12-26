use std::fs::{create_dir_all, remove_file, write};
#[cfg(unix)]
use std::fs::{set_permissions, Permissions};
use std::io::ErrorKind;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use serde_json::{json, Value};
use tiny_http::{Header, Method, Response, Server, StatusCode};
use uuid::Uuid;

use crate::space_manager::{SpaceManager, SpaceManagerHandle};
use crate::state::{ApiInfo, ExtractOptions, GetHtmlOptions, SnapshotOptions};

pub const DEFAULT_AGENT_API_PORT: u16 = 19222;

pub struct AgentApiServer {
  pub host: String,
  pub port: u16,
  pub token: String,
  pub config_path: PathBuf,
  pub legacy_config_path: Option<PathBuf>,
}

impl AgentApiServer {
  pub fn start(manager: SpaceManagerHandle) -> Result<Self, String> {
    let host = "127.0.0.1".to_string();
    let start_port = resolve_start_port();
    let (server, port) = bind_http_server(&host, start_port)?;

    let (config_path, legacy_config_path) = determine_config_paths();
    if let Some(parent) = config_path.parent() {
      let _ = create_dir_all(parent);
    }
    let token = load_or_create_token(&config_path);

    let config_content = json!({
      "host": host,
      "port": port,
      "token": token,
      "protocol": "open-browser-agent-api-v1"
    });

    let json_str = serde_json::to_string_pretty(&config_content).unwrap();
    write(&config_path, &json_str)
      .map_err(|e| format!("Error escribiendo agent-api.json en {:?}: {}", config_path, e))?;

    #[cfg(unix)]
    let _ = set_permissions(&config_path, Permissions::from_mode(0o600));

    if let Some(ref legacy) = legacy_config_path {
      if let Some(parent) = legacy.parent() {
        let _ = create_dir_all(parent);
      }
      let _ = write(legacy, &json_str);
      #[cfg(unix)]
      let _ = set_permissions(legacy, Permissions::from_mode(0o600));
    }

    let server_arc = Arc::new(server);
    let token_clone = token.clone();
    let manager_clone = manager.clone();

    thread::spawn(move || {
      for mut request in server_arc.incoming_requests() {
        let origin = request.headers().iter().find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("origin"));
        if origin.is_some() {
          let res = json_response(403, &json!({ "error": "Las solicitudes desde páginas web no están permitidas." }));
          let _ = request.respond(res);
          continue;
        }

        let url = request.url().to_string();
        let path = url.split('?').next().unwrap_or("").to_string();

        if path == "/mcp" {
          if request.method() != &Method::Post {
            let res = json_response(405, &json!({ "error": "Método no permitido. Usa POST con JSON-RPC." }));
            let _ = request.respond(res);
            continue;
          }
          let auth_header = request
            .headers()
            .iter()
            .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("authorization"))
            .map(|h| h.value.as_str().to_string())
            .unwrap_or_default();
          let supplied_token = auth_header.trim_start_matches("Bearer ").trim();
          if supplied_token != token_clone {
            let res = json_response(401, &json!({ "error": "Token ausente o incorrecto." }));
            let _ = request.respond(res);
            continue;
          }
          let body = read_json_body(&mut request);
          let mgr = manager_clone.clone();
          let (status, payload) = crate::mcp::dispatch(&mgr, body);
          match payload {
            Some(value) => {
              let _ = request.respond(json_response(status, &value));
            }
            None => {
              let empty = Response::new(
                StatusCode(status),
                Vec::new(),
                std::io::Cursor::new(Vec::new()),
                None,
                None,
              );
              let _ = request.respond(empty);
            }
          }
          continue;
        }

        if request.method() == &Method::Get && path == "/health" {
          let res = json_response(200, &json!({ "ok": true, "service": "open-browser-agent-api-v1" }));
          let _ = request.respond(res);
          continue;
        }

        let auth_header = request
          .headers()
          .iter()
          .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case("authorization"))
          .map(|h| h.value.as_str().to_string())
          .unwrap_or_default();

        let supplied_token = auth_header.trim_start_matches("Bearer ").trim();
        if supplied_token != token_clone {
          let res = json_response(401, &json!({ "error": "Token ausente o incorrecto." }));
          let _ = request.respond(res);
          continue;
        }

        let handle = tauri::async_runtime::handle();
        let mgr = manager_clone.clone();

        match (request.method(), path.as_str()) {
          (&Method::Get, "/v1/spaces") => {
            let spaces = handle.block_on(async {
              let m = mgr.lock().await;
              m.get_state().spaces
            });
            let _ = request.respond(json_response(200, &json!({ "spaces": spaces })));
          }

          (&Method::Post, "/v1/spaces") => {
            let body = read_json_body(&mut request);
            let name = body.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
            let target_url = body.get("url").and_then(|v| v.as_str()).map(|s| s.to_string());
            let ignore_cert_errors = body
              .get("ignoreCertErrors")
              .and_then(|v| v.as_bool())
              .unwrap_or(false);

            let result = handle.block_on(async {
              let (space, tab, nav) =
                SpaceManager::create_space_with_options(&mgr, name, target_url, ignore_cert_errors)
                  .await?;
              let snapshot = SpaceManager::snapshot(&mgr, &space.id, &tab.id)
                .await
                .ok();
              Ok::<Value, String>(json!({
                "space": space,
                "tab": tab,
                "navigation": nav,
                "snapshot": snapshot
              }))
            });

            match result {
              Ok(payload) => {
                let _ = request.respond(json_response(201, &payload));
              }
              Err(err) => {
                let _ = request.respond(json_response(400, &json!({ "error": err })));
              }
            }
          }

          _ => {
            let segments: Vec<&str> = path.trim_matches('/').split('/').collect();
            if segments.len() == 3 && segments[0] == "v1" && segments[1] == "spaces" && request.method() == &Method::Delete {
              let space_id = percent_decode(segments[2]);
              let res = handle.block_on(SpaceManager::close_space(&mgr, &space_id));
              match res {
                Ok(_) => { let _ = request.respond(json_response(200, &json!({ "closed": true }))); }
                Err(err) => { let _ = request.respond(json_response(404, &json!({ "error": err }))); }
              }
            } else if segments.len() == 4 && segments[0] == "v1" && segments[1] == "spaces" && segments[3] == "tabs" {
              let space_id = percent_decode(segments[2]);
              if request.method() == &Method::Get {
                let tabs = handle.block_on(async {
                  let m = mgr.lock().await;
                  m.spaces.get(&space_id).map(|s| s.to_state().tabs)
                });
                match tabs {
                  Some(t) => { let _ = request.respond(json_response(200, &json!({ "tabs": t }))); }
                  None => { let _ = request.respond(json_response(404, &json!({ "error": "No existe ese Space." }))); }
                }
              } else if request.method() == &Method::Post {
                let body = read_json_body(&mut request);
                let target = body.get("url").and_then(|v| v.as_str()).map(|s| s.to_string());
                let res = handle.block_on(async {
                  let (tab, nav) = SpaceManager::create_tab_with_status(&mgr, &space_id, target, true).await?;
                  let snapshot = SpaceManager::snapshot(&mgr, &space_id, &tab.id).await.ok();
                  Ok::<Value, String>(json!({
                    "tab": tab,
                    "navigation": nav,
                    "snapshot": snapshot
                  }))
                });
                match res {
                  Ok(payload) => { let _ = request.respond(json_response(201, &payload)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else {
                let _ = request.respond(json_response(404, &json!({ "error": "Ruta no encontrada." })));
              }
            } else if segments.len() >= 5 && segments[0] == "v1" && segments[1] == "spaces" && segments[3] == "tabs" {
              let space_id = percent_decode(segments[2]);
              let tab_id = percent_decode(segments[4]);
              let operation = segments.get(5).copied().unwrap_or("");

              if operation.is_empty() && request.method() == &Method::Delete {
                let res = handle.block_on(SpaceManager::close_tab(&mgr, &space_id, &tab_id));
                match res {
                  Ok(_) => { let _ = request.respond(json_response(200, &json!({ "closed": true }))); }
                  Err(err) => { let _ = request.respond(json_response(404, &json!({ "error": err }))); }
                }
              } else if operation == "navigate" && request.method() == &Method::Post {
                let body = read_json_body(&mut request);
                let target = body.get("url").and_then(|v| v.as_str()).unwrap_or("");
                let res = handle.block_on(async {
                  let (tab, nav) = SpaceManager::navigate_with_status(&mgr, &space_id, &tab_id, target).await?;
                  let snapshot = SpaceManager::snapshot(&mgr, &space_id, &tab_id).await.ok();
                  Ok::<Value, String>(json!({
                    "tab": tab,
                    "ok": nav.ok,
                    "errorCode": nav.error_code,
                    "httpStatus": nav.http_status,
                    "navigation": nav,
                    "snapshot": snapshot
                  }))
                });
                match res {
                  Ok(payload) => { let _ = request.respond(json_response(200, &payload)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "snapshot" && request.method() == &Method::Get {
                let options = SnapshotOptions {
                  selector: parse_query_param(&url, "selector"),
                  role: parse_query_param(&url, "role"),
                  offset: parse_query_param(&url, "offset").and_then(|v| v.parse().ok()),
                  limit: parse_query_param(&url, "limit").and_then(|v| v.parse().ok()),
                  include_tables: parse_query_param(&url, "includeTables").map(|v| v != "false" && v != "0"),
                  max_table_rows: parse_query_param(&url, "maxTableRows").and_then(|v| v.parse().ok()),
                  table_row_offset: parse_query_param(&url, "tableRowOffset").and_then(|v| v.parse().ok()),
                };
                let res = handle.block_on(SpaceManager::snapshot_with_options(&mgr, &space_id, &tab_id, options));
                match res {
                  Ok(snap) => { let _ = request.respond(json_response(200, &snap)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "extract" && (request.method() == &Method::Get || request.method() == &Method::Post) {
                let body = if request.method() == &Method::Post {
                  read_json_body(&mut request)
                } else {
                  json!({})
                };
                let selector = body
                  .get("selector")
                  .and_then(|v| v.as_str())
                  .map(|s| s.to_string())
                  .or_else(|| parse_query_param(&url, "selector"))
                  .unwrap_or_default();
                let limit = body
                  .get("limit")
                  .and_then(|v| v.as_u64())
                  .map(|n| n as usize)
                  .or_else(|| parse_query_param(&url, "limit").and_then(|v| v.parse().ok()));
                let offset = body
                  .get("offset")
                  .and_then(|v| v.as_u64())
                  .map(|n| n as usize)
                  .or_else(|| parse_query_param(&url, "offset").and_then(|v| v.parse().ok()));
                let include_attributes = body
                  .get("includeAttributes")
                  .and_then(|v| v.as_bool())
                  .or_else(|| parse_query_param(&url, "includeAttributes").map(|v| v == "true" || v == "1"));

                let res = handle.block_on(SpaceManager::extract(
                  &mgr,
                  &space_id,
                  &tab_id,
                  ExtractOptions {
                    selector,
                    limit,
                    offset,
                    include_attributes,
                  },
                ));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "actions" && request.method() == &Method::Post {
                let body = read_json_body(&mut request);
                let actions = body.get("actions").cloned().unwrap_or(json!([]));
                let res = handle.block_on(SpaceManager::run_actions(&mgr, &space_id, &tab_id, actions));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "html" && request.method() == &Method::Get {
                let options = GetHtmlOptions {
                  ref_id: parse_query_param(&url, "ref"),
                  selector: parse_query_param(&url, "selector"),
                  max_chars: parse_query_param(&url, "maxChars").and_then(|v| v.parse().ok()),
                  offset: parse_query_param(&url, "offset").and_then(|v| v.parse().ok()),
                  text_only: parse_query_param(&url, "textOnly").map(|v| v == "true" || v == "1"),
                };
                let res = handle.block_on(SpaceManager::get_html(&mgr, &space_id, &tab_id, options));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "screenshot" && request.method() == &Method::Get {
                let res = handle.block_on(SpaceManager::screenshot(&mgr, &space_id, &tab_id));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "screenshot"
                && segments.get(6).copied() == Some("save")
                && request.method() == &Method::Post
              {
                let body = read_json_body(&mut request);
                let output_dir = body.get("outputDir").and_then(|v| v.as_str()).unwrap_or("");
                let filename = body.get("filename").and_then(|v| v.as_str());
                let full_page = body.get("fullPage").and_then(|v| v.as_bool()).unwrap_or(false);
                let res = handle.block_on(SpaceManager::save_hd_screenshot(
                  &mgr,
                  &space_id,
                  &tab_id,
                  output_dir,
                  filename,
                  full_page,
                ));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "console" && request.method() == &Method::Get {
                let limit = parse_query_param(&url, "limit").and_then(|v| v.parse().ok());
                let res = handle.block_on(SpaceManager::get_console_logs(&mgr, &space_id, &tab_id, limit));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else if operation == "network" && request.method() == &Method::Get {
                let limit = parse_query_param(&url, "limit").and_then(|v| v.parse().ok());
                let res = handle.block_on(SpaceManager::get_network_requests(&mgr, &space_id, &tab_id, limit));
                match res {
                  Ok(val) => { let _ = request.respond(json_response(200, &val)); }
                  Err(err) => { let _ = request.respond(json_response(400, &json!({ "error": err }))); }
                }
              } else {
                let _ = request.respond(json_response(404, &json!({ "error": "Ruta no encontrada." })));
              }
            } else {
              let _ = request.respond(json_response(404, &json!({ "error": "Ruta no encontrada." })));
            }
          }
        }
      }
    });

    Ok(Self {
      host,
      port,
      token,
      config_path,
      legacy_config_path,
    })
  }

  pub fn to_api_info(&self) -> ApiInfo {
    ApiInfo {
      port: self.port,
      token: self.token.clone(),
    }
  }
}

impl Drop for AgentApiServer {
  fn drop(&mut self) {
    let _ = remove_file(&self.config_path);
    if let Some(ref legacy) = self.legacy_config_path {
      let _ = remove_file(legacy);
    }
  }
}

fn determine_config_paths() -> (PathBuf, Option<PathBuf>) {
  if let Ok(path) = std::env::var("FEATHER_OPEN_BROWSER_CONFIG") {
    return (PathBuf::from(path), None);
  }
  if let Ok(path) = std::env::var("OPEN_BROWSER_CONFIG") {
    return (PathBuf::from(path), None);
  }
  if let Ok(user_data) = std::env::var("FEATHER_OPEN_BROWSER_USER_DATA") {
    return (PathBuf::from(user_data).join("agent-api.json"), None);
  }
  if let Ok(user_data) = std::env::var("OPEN_BROWSER_USER_DATA") {
    return (PathBuf::from(user_data).join("agent-api.json"), None);
  }
  let base = default_config_base_dir();
  (
    base.join("feather-open-browser").join("agent-api.json"),
    Some(base.join("open-browser").join("agent-api.json")),
  )
}

#[cfg(target_os = "windows")]
pub(crate) fn default_config_base_dir() -> PathBuf {
  std::env::var_os("APPDATA")
    .map(PathBuf::from)
    .or_else(|| {
      std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(|home| PathBuf::from(home).join("AppData").join("Roaming"))
    })
    .unwrap_or_else(|| PathBuf::from(".").join("AppData").join("Roaming"))
}

#[cfg(target_os = "macos")]
pub(crate) fn default_config_base_dir() -> PathBuf {
  std::env::var_os("HOME")
    .map(PathBuf::from)
    .unwrap_or_else(|| PathBuf::from("."))
    .join("Library")
    .join("Application Support")
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
pub(crate) fn default_config_base_dir() -> PathBuf {
  std::env::var_os("XDG_CONFIG_HOME")
    .map(PathBuf::from)
    .unwrap_or_else(|| {
      std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config")
    })
}

fn read_json_body(request: &mut tiny_http::Request) -> Value {
  let mut content = Vec::new();
  let _ = request.as_reader().read_to_end(&mut content);
  if content.is_empty() {
    return json!({});
  }
  serde_json::from_slice(&content).unwrap_or(json!({}))
}

fn json_response(status: u16, value: &Value) -> Response<std::io::Cursor<Vec<u8>>> {
  let bytes = serde_json::to_vec(value).unwrap_or_default();
  let content_type = Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap();
  let cache_control = Header::from_bytes(&b"Cache-Control"[..], &b"no-store"[..]).unwrap();
  let nosniff = Header::from_bytes(&b"X-Content-Type-Options"[..], &b"nosniff"[..]).unwrap();

  Response::new(
    StatusCode(status),
    vec![content_type, cache_control, nosniff],
    std::io::Cursor::new(bytes),
    None,
    None,
  )
}

fn percent_decode(input: &str) -> String {
  let bytes = input.as_bytes();
  let mut out = Vec::with_capacity(bytes.len());
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'%' && i + 2 < bytes.len() {
      if let (Some(h), Some(l)) = (
        (bytes[i + 1] as char).to_digit(16),
        (bytes[i + 2] as char).to_digit(16),
      ) {
        out.push(((h << 4) | l) as u8);
        i += 3;
        continue;
      }
    } else if bytes[i] == b'+' {
      out.push(b' ');
      i += 1;
      continue;
    }
    out.push(bytes[i]);
    i += 1;
  }
  String::from_utf8_lossy(&out).into_owned()
}

fn parse_query_param(url: &str, param: &str) -> Option<String> {
  let query = url.split('?').nth(1)?;
  for pair in query.split('&') {
    let mut parts = pair.splitn(2, '=');
    if let (Some(k), Some(v)) = (parts.next(), parts.next()) {
      if percent_decode(k) == param {
        return Some(percent_decode(v));
      }
    }
  }
  None
}

fn resolve_start_port() -> u16 {
  for key in ["FEATHER_OPEN_BROWSER_PORT", "OPEN_BROWSER_PORT"] {
    if let Ok(raw) = std::env::var(key) {
      if let Ok(port) = raw.trim().parse::<u16>() {
        if port > 0 {
          return port;
        }
      }
    }
  }
  DEFAULT_AGENT_API_PORT
}

/// Loads a persistent local Bearer token next to `config_path`, or generates
/// and stores one on first run so MCP clients do not have to re-authenticate.
fn load_or_create_token(config_path: &std::path::Path) -> String {
  for key in ["FEATHER_OPEN_BROWSER_TOKEN", "OPEN_BROWSER_TOKEN"] {
    if let Ok(raw) = std::env::var(key) {
      let trimmed = raw.trim();
      if !trimmed.is_empty() {
        return trimmed.to_string();
      }
    }
  }

  let token_path = config_path.with_file_name("agent-api.token");
  if let Ok(existing) = std::fs::read_to_string(&token_path) {
    let trimmed = existing.trim();
    if !trimmed.is_empty() {
      return trimmed.to_string();
    }
  }

  let generated = format!(
    "{}{}",
    Uuid::new_v4().to_string().replace('-', ""),
    Uuid::new_v4().to_string().replace('-', "")
  );
  if write(&token_path, &generated).is_ok() {
    #[cfg(unix)]
    let _ = set_permissions(&token_path, Permissions::from_mode(0o600));
  }
  generated
}

/// Binds the local HTTP server starting at `start_port`, incrementing to the
/// next available port if the current one is already in use or excluded.
fn bind_http_server(host: &str, start_port: u16) -> Result<(Server, u16), String> {
  let initial = start_port.max(1);
  for port in initial..=u16::MAX {
    let addr = format!("{host}:{port}");
    match Server::http(&addr) {
      Ok(server) => {
        let bound_port = server.server_addr().to_ip().map(|a| a.port()).unwrap_or(port);
        return Ok((server, bound_port));
      }
      Err(err) => {
        let retryable = err
          .downcast_ref::<std::io::Error>()
          .is_some_and(|io_err| matches!(io_err.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied));
        if retryable && port < u16::MAX {
          continue;
        }
        return Err(format!("Error iniciando tiny_http en {addr}: {err}"));
      }
    }
  }
  Err(format!("No se encontró un puerto disponible desde {initial}"))
}

#[cfg(test)]
mod tests {
  use super::*;
  use std::net::TcpListener;

  #[test]
  fn bind_http_server_uses_requested_port_when_available() {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let free_port = probe.local_addr().unwrap().port();
    drop(probe);

    let (server, bound_port) = bind_http_server("127.0.0.1", free_port).unwrap();
    assert_eq!(bound_port, free_port);
    drop(server);
  }

  #[test]
  fn bind_http_server_increments_when_port_is_occupied() {
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let start_port = occupied.local_addr().unwrap().port();
    if start_port == u16::MAX {
      return;
    }

    let (server, bound_port) = bind_http_server("127.0.0.1", start_port).unwrap();
    assert!(bound_port > start_port);
    drop(server);
    drop(occupied);
  }

  #[test]
  fn load_or_create_token_persists_across_calls() {
    let dir = std::env::temp_dir().join(format!("fob-token-test-{}", Uuid::new_v4()));
    let _ = create_dir_all(&dir);
    let config_path = dir.join("agent-api.json");

    let first = load_or_create_token(&config_path);
    let second = load_or_create_token(&config_path);
    assert!(!first.is_empty());
    assert_eq!(first, second);

    let _ = std::fs::remove_dir_all(&dir);
  }
}
