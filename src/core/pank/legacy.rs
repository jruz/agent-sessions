use std::{collections::HashSet, path::Path};

use serde_json::{Value, json};

use crate::core::{diagnostics, jsonl};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("invalid Pank history item")]
    Item,
    #[error("invalid Pank checkpoint JSON")]
    Json(#[from] serde_json::Error),
    #[error("invalid Pank checkpoint metadata")]
    Metadata,
    #[error("invalid Pank shell output")]
    Output(#[source] serde_json::Error),
}

fn failure(line: usize, error: Error) -> diagnostics::Record {
    let message = error.to_string();
    let parser = match error {
        Error::Json(error) | Error::Output(error) => Some(error),
        Error::Metadata | Error::Item => None,
    };
    diagnostics::Record {
        line,
        message,
        parser,
    }
}

fn decode(path: &Path, bytes: &[u8]) -> Result<(Value, Vec<Value>), Error> {
    let mut value: Value = serde_json::from_slice(bytes)?;
    let id = path
        .file_stem()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or(Error::Metadata)?;
    let project = jsonl::text(&value, "project").ok_or(Error::Metadata)?;
    if project.trim().is_empty() {
        return Err(Error::Metadata);
    }
    let header = json!({"type":"pank_session","id":id,"project":project});
    let history = value.get_mut("history").ok_or(Error::Metadata)?.take();
    let Value::Array(history) = history else {
        return Err(Error::Metadata);
    };
    Ok((header, history))
}

pub(in crate::core) fn read(
    path: &Path,
    bytes: &[u8],
    emit: &mut impl FnMut(&Value, usize, &[u8]),
) -> Vec<diagnostics::Record> {
    let (header, history) = match decode(path, bytes) {
        Ok(data) => data,
        Err(error) => return vec![failure(0, error)],
    };
    emit(&header, 0, &[]);
    let shells = history
        .iter()
        .filter_map(|item| {
            if jsonl::text(item, "type") == Some("function_call")
                && jsonl::text(item, "name") == Some("shell")
            {
                return jsonl::text(item, "call_id");
            }
            None
        })
        .collect::<HashSet<_>>();
    let mut failures = Vec::new();
    for (index, item) in history.iter().enumerate() {
        let line = index + 1;
        match entry(item, &shells) {
            Ok(value) => {
                let raw = item.to_string();
                let encoded = raw.as_bytes();
                emit(&value, line, encoded);
            }
            Err(error) => {
                let record = failure(line, error);
                failures.push(record);
            }
        }
    }
    failures
}

fn entry(item: &Value, shells: &HashSet<&str>) -> Result<Value, Error> {
    let value = match jsonl::text(item, "type") {
        Some("function_call") => {
            let id = jsonl::text(item, "call_id").ok_or(Error::Item)?;
            let name = jsonl::text(item, "name").ok_or(Error::Item)?;
            let arguments = item.get("arguments").ok_or(Error::Item)?;
            json!({"type":"tool_call","callId":id,"name":name,"arguments":arguments})
        }
        Some("function_call_output") => {
            let id = jsonl::text(item, "call_id").ok_or(Error::Item)?;
            let content = item.get("output").ok_or(Error::Item)?;
            let status = if shells.contains(id) {
                shell_status(content)?
            } else {
                None
            };
            json!({"type":"tool_result","callId":id,"content":content,"status":status})
        }
        _ if item.is_object() => json!({"type":"message","provider":item}),
        _ => return Err(Error::Item),
    };
    Ok(value)
}

fn shell_status(content: &Value) -> Result<Option<&'static str>, Error> {
    let Some(output) = content
        .as_str()
        .filter(|text| text.trim_start().starts_with('{'))
    else {
        return Ok(None);
    };
    let parsed: Value = serde_json::from_str(output).map_err(Error::Output)?;
    if jsonl::text(&parsed, "stdout").is_none() || jsonl::text(&parsed, "stderr").is_none() {
        return Ok(None);
    }
    let status = parsed
        .get("status")
        .and_then(Value::as_i64)
        .map(|code| if code == 0 { "success" } else { "error" });
    Ok(status)
}
