use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{create_dir_all, read_to_string, write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_HISTORY_SESSIONS: usize = 20;
pub const SESSION_IDLE_SPLIT_MS: u64 = 12_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HistoryAction {
  pub seq: usize,
  pub timestamp: u64,
  #[serde(rename = "type")]
  pub action_type: String,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub url: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  #[serde(rename = "ref")]
  pub ref_id: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub selector: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub text: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub x: Option<f64>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub y: Option<f64>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub value: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub key: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub until: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub ms: Option<u64>,
  pub ok: bool,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub error: Option<String>,
  #[serde(skip_serializing_if = "Option::is_none")]
  pub screenshot_data_url: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct HistorySession {
  pub id: String,
  #[serde(default)]
  pub space_id: String,
  pub name: String,
  pub initial_url: String,
  pub last_url: String,
  pub started_at: u64,
  pub updated_at: u64,
  pub actions: Vec<HistoryAction>,
}

pub struct ActionHistory {
  sessions: Vec<HistorySession>,
  storage_path: PathBuf,
}

impl ActionHistory {
  pub fn load_default() -> Self {
    let storage_path = default_history_path();
    Self::load(storage_path)
  }

  pub fn load(storage_path: PathBuf) -> Self {
    let mut sessions = read_to_string(&storage_path)
      .ok()
      .and_then(|raw| serde_json::from_str::<Vec<HistorySession>>(&raw).ok())
      .unwrap_or_default();
    if sessions.len() > MAX_HISTORY_SESSIONS {
      sessions.truncate(MAX_HISTORY_SESSIONS);
    }
    Self {
      sessions,
      storage_path,
    }
  }

  pub fn sessions(&self) -> Vec<HistorySession> {
    self.sessions.clone()
  }

  pub fn start_session(&mut self, space_id: &str, name: &str, initial_url: Option<&str>) {
    self.start_session_at(space_id, name, initial_url, now_ms());
  }

  fn start_session_at(&mut self, space_id: &str, name: &str, initial_url: Option<&str>, now: u64) {
    let url = initial_url.unwrap_or("about:blank").to_string();
    self.sessions.insert(
      0,
      HistorySession {
        id: uuid::Uuid::new_v4().to_string(),
        space_id: space_id.to_string(),
        name: name.to_string(),
        initial_url: url.clone(),
        last_url: url,
        started_at: now,
        updated_at: now,
        actions: Vec::new(),
      },
    );
    if self.sessions.len() > MAX_HISTORY_SESSIONS {
      self.sessions.truncate(MAX_HISTORY_SESSIONS);
    }
    self.save();
  }

  pub fn record_action(&mut self, space_id: &str, space_name: &str, action: HistoryAction) {
    self.record_action_at(space_id, space_name, action, now_ms(), SESSION_IDLE_SPLIT_MS);
  }

  fn record_action_at(
    &mut self,
    space_id: &str,
    space_name: &str,
    mut action: HistoryAction,
    now: u64,
    idle_split_ms: u64,
  ) {
    if action.timestamp == 0 {
      action.timestamp = now;
    }

    let reuse_latest = self.sessions.first().is_some_and(|latest| {
      (latest.space_id == space_id || (latest.space_id.is_empty() && latest.id == space_id))
        && now.saturating_sub(latest.updated_at) <= idle_split_ms
    });

    if !reuse_latest {
      self.start_session_at(space_id, space_name, action.url.as_deref(), now);
    }

    let session = &mut self.sessions[0];
    action.seq = session.actions.len() + 1;
    if let Some(ref url) = action.url {
      if !url.is_empty() && url != "about:blank" {
        if session.initial_url == "about:blank" || session.initial_url.is_empty() {
          session.initial_url = url.clone();
        }
        session.last_url = url.clone();
      }
    }
    session.updated_at = now;
    session.actions.push(action);
    self.save();
  }

  fn save(&self) {
    if let Some(parent) = self.storage_path.parent() {
      let _ = create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(&self.sessions) {
      let _ = write(&self.storage_path, json);
    }
  }
}

pub fn action_from_json(
  action: &Value,
  current_url: Option<&str>,
  ok: bool,
  error: Option<&str>,
) -> HistoryAction {
  let action_type = action
    .get("type")
    .and_then(|v| v.as_str())
    .unwrap_or("unknown")
    .to_string();

  let url = action
    .get("url")
    .and_then(|v| v.as_str())
    .map(str::to_string)
    .or_else(|| current_url.map(str::to_string));

  HistoryAction {
    seq: 0,
    timestamp: now_ms(),
    action_type,
    url,
    ref_id: action.get("ref").and_then(|v| v.as_str()).map(str::to_string),
    selector: action.get("selector").and_then(|v| v.as_str()).map(str::to_string),
    text: action.get("text").and_then(|v| v.as_str()).map(str::to_string),
    x: action.get("x").and_then(|v| v.as_f64()),
    y: action.get("y").and_then(|v| v.as_f64()),
    value: action.get("value").and_then(|v| v.as_str()).map(str::to_string),
    key: action.get("key").and_then(|v| v.as_str()).map(str::to_string),
    until: action.get("until").and_then(|v| v.as_str()).map(str::to_string),
    ms: action
      .get("ms")
      .or_else(|| action.get("durationMs"))
      .or_else(|| action.get("timeoutMs"))
      .and_then(|v| v.as_u64()),
    ok,
    error: error.map(str::to_string),
    screenshot_data_url: None,
  }
}

fn now_ms() -> u64 {
  SystemTime::now()
    .duration_since(UNIX_EPOCH)
    .map(|d| d.as_millis() as u64)
    .unwrap_or(0)
}

fn default_history_path() -> PathBuf {
  crate::agent_api::default_config_base_dir()
    .join("feather-open-browser")
    .join("history.json")
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  #[test]
  fn keeps_at_most_ten_sessions_newest_first() {
    let dir = std::env::temp_dir().join(format!("fob-history-test-{}", uuid::Uuid::new_v4()));
    let path = dir.join("history.json");
    let mut history = ActionHistory::load(path.clone());

    for i in 1..=22 {
      history.start_session(&format!("s-{i}"), &format!("Session {i}"), Some("http://localhost:5173"));
    }

    let sessions = history.sessions();
    assert_eq!(sessions.len(), MAX_HISTORY_SESSIONS);
    assert_eq!(sessions[0].space_id, "s-22");
    assert_eq!(sessions[19].space_id, "s-3");

    let reloaded = ActionHistory::load(path);
    assert_eq!(reloaded.sessions().len(), MAX_HISTORY_SESSIONS);
    assert_eq!(reloaded.sessions()[0].space_id, "s-22");

    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn splits_into_new_record_after_idle_gap_on_same_space() {
    let dir = std::env::temp_dir().join(format!("fob-history-split-{}", uuid::Uuid::new_v4()));
    let path = dir.join("history.json");
    let mut history = ActionHistory::load(path);

    let act1 = action_from_json(&json!({ "type": "click", "text": "Primero" }), Some("http://localhost:5173/"), true, None);
    let act2 = action_from_json(&json!({ "type": "click", "text": "Segundo" }), Some("http://localhost:5173/"), true, None);
    let act3 = action_from_json(&json!({ "type": "click", "text": "Otro prompt" }), Some("http://localhost:5173/"), true, None);

    history.record_action_at("space-1", "Sandbox", act1, 1_000, SESSION_IDLE_SPLIT_MS);
    history.record_action_at("space-1", "Sandbox", act2, 3_000, SESSION_IDLE_SPLIT_MS);
    history.record_action_at("space-1", "Sandbox", act3, 20_000, SESSION_IDLE_SPLIT_MS);

    let sessions = history.sessions();
    assert_eq!(sessions.len(), 2);
    assert_eq!(sessions[0].actions.len(), 1);
    assert_eq!(sessions[0].actions[0].text.as_deref(), Some("Otro prompt"));
    assert_eq!(sessions[1].actions.len(), 2);

    let _ = std::fs::remove_dir_all(&dir);
  }

  #[test]
  fn records_actions_and_screenshots_in_order() {
    let dir = std::env::temp_dir().join(format!("fob-history-act-{}", uuid::Uuid::new_v4()));
    let path = dir.join("history.json");
    let mut history = ActionHistory::load(path);

    history.start_session("s-1", "Test", None);
    let act1 = action_from_json(&json!({ "type": "navigate", "url": "http://localhost:5173/" }), None, true, None);
    history.record_action("s-1", "Test", act1);

    let act2 = action_from_json(
      &json!({ "type": "click", "text": "Abrir modal" }),
      Some("http://localhost:5173/"),
      true,
      None,
    );
    history.record_action("s-1", "Test", act2);

    let mut shot = action_from_json(
      &json!({ "type": "screenshot" }),
      Some("http://localhost:5173/"),
      true,
      None,
    );
    shot.screenshot_data_url = Some("data:image/png;base64,abc".into());
    history.record_action("s-1", "Test", shot);

    let sessions = history.sessions();
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].initial_url, "http://localhost:5173/");
    assert_eq!(sessions[0].actions.len(), 3);
    assert_eq!(sessions[0].actions[0].seq, 1);
    assert_eq!(sessions[0].actions[1].text.as_deref(), Some("Abrir modal"));
    assert_eq!(
      sessions[0].actions[2].screenshot_data_url.as_deref(),
      Some("data:image/png;base64,abc")
    );

    let _ = std::fs::remove_dir_all(&dir);
  }
}
