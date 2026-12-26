use std::collections::VecDeque;
use std::{io, path};

use serde_json::{Map, Value};
use tokio::io::AsyncBufReadExt as _;

use crate::core::conversation::session;
use crate::core::jsonl;

#[derive(Debug, thiserror::Error)]
pub(in crate::core) enum Error {
    #[error("cannot read Agy history: {0}")]
    HistoryIo(#[from] io::Error),
    #[error("invalid Agy history JSON: {0}")]
    HistoryJson(#[from] serde_json::Error),
}

#[derive(Default)]
pub(in crate::core) struct State {
    next_call: usize,
    pending: VecDeque<String>,
}

pub(in crate::core) fn session_id(transcript: &path::Path) -> Option<&str> {
    let logs = transcript.parent()?;
    let generated = logs.parent()?;
    let directory = generated.parent()?;
    let name = directory.file_name()?.to_str()?;
    session::is_uuid(name).then_some(name)
}

pub(in crate::core) async fn session_record(
    transcript: &path::Path,
) -> Result<Option<Value>, Error> {
    let Some(id) = session_id(transcript) else {
        return Ok(None);
    };
    let mut record = Map::new();
    let kind_key = "type".to_string();
    let kind_text = "agy_session".to_string();
    let kind_value = Value::String(kind_text);
    record.insert(kind_key, kind_value);
    let id_key = "id".to_string();
    let id_text = id.to_string();
    let id_value = Value::String(id_text);
    record.insert(id_key, id_value);
    if let Some(project) = project_from_history(transcript, id).await? {
        let project_key = "project".to_string();
        let project_value = Value::String(project);
        record.insert(project_key, project_value);
    }
    let header = Value::Object(record);
    let header = Some(header);
    Ok(header)
}

pub(in crate::core) fn discard_pending(state: &mut State) {
    state.pending.clear();
}

pub(in crate::core) fn normalize(state: &mut State, record: &mut Value) {
    let Some(object) = record.as_object_mut() else {
        return;
    };
    if !object.contains_key("timestamp") {
        let created_at = object
            .get("created_at")
            .and_then(Value::as_str)
            .map(str::to_string);
        if let Some(timestamp) = created_at {
            let key = "timestamp".to_string();
            let value = Value::String(timestamp);
            object.insert(key, value);
        }
    }
    match object.get("type").and_then(Value::as_str) {
        Some("USER_INPUT") => discard_pending(state),
        Some("PLANNER_RESPONSE") => {
            discard_pending(state);
            if let Some(calls) = object.get_mut("tool_calls").and_then(Value::as_array_mut) {
                for call in calls {
                    state.next_call += 1;
                    let id = format!("agy-call-{}", state.next_call);
                    let queued = id.clone();
                    state.pending.push_back(queued);
                    let Some(call_object) = call.as_object_mut() else {
                        continue;
                    };
                    let key = "id".to_string();
                    let value = Value::String(id);
                    call_object.insert(key, value);
                }
            }
        }
        Some("GENERIC") => {
            if let Some(id) = state.pending.pop_front() {
                let key = "call_id".to_string();
                let value = Value::String(id);
                object.insert(key, value);
            }
        }
        _ => (),
    }
}

pub(in crate::core) fn command(block: &Value) -> Result<Option<String>, serde_json::Error> {
    if jsonl::text(block, "name") != Some("run_command") {
        return Ok(None);
    }
    let Some(args) = block.get("args") else {
        return Ok(None);
    };
    let Some(raw) = jsonl::text(args, "CommandLine") else {
        return Ok(None);
    };
    if raw.starts_with('"') && raw.ends_with('"') {
        let decoded: String = serde_json::from_str(raw)?;
        let decoded = Some(decoded);
        return Ok(decoded);
    }
    let command = raw.to_string();
    let command = Some(command);
    Ok(command)
}

pub(in crate::core) fn user_request(content: &str) -> &str {
    const START: &str = "<USER_REQUEST>";
    const END: &str = "</USER_REQUEST>";
    let after_start = content.split_once(START).map(|(_, rest)| rest);
    if let Some(rest) = after_start
        && let Some((inner, _)) = rest.split_once(END)
    {
        return inner.trim();
    }
    content.trim()
}

fn history_path(transcript: &path::Path) -> Option<path::PathBuf> {
    let logs = transcript.parent()?;
    let generated = logs.parent()?;
    let conversation = generated.parent()?;
    let brain = conversation.parent()?;
    let root = brain.parent()?;
    let path = root.join("history.jsonl");
    Some(path)
}

async fn project_from_history(transcript: &path::Path, id: &str) -> Result<Option<String>, Error> {
    let Some(history) = history_path(transcript) else {
        return Ok(None);
    };
    let file = match tokio::fs::File::open(history).await {
        Ok(file) => file,
        Err(error) => {
            if error.kind() == io::ErrorKind::NotFound {
                return Ok(None);
            }
            let failure = Error::HistoryIo(error);
            return Err(failure);
        }
    };
    let mut reader = tokio::io::BufReader::new(file);
    let mut bytes = Vec::new();
    let mut matched = None;
    loop {
        bytes.clear();
        let read = reader.read_until(b'\n', &mut bytes).await?;
        if read == 0 {
            break;
        }
        if bytes.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let value: Value = serde_json::from_slice(&bytes)?;
        let Some(conversation) = jsonl::text(&value, "conversationId") else {
            continue;
        };
        if !conversation.eq_ignore_ascii_case(id) {
            continue;
        }
        if let Some(workspace) = jsonl::text(&value, "workspace") {
            let candidate = path::Path::new(workspace);
            if candidate.is_absolute() {
                let project = workspace.to_string();
                matched = Some(project);
            }
        }
    }
    Ok(matched)
}
