use std::{collections::HashMap, path::Path};

use serde_json::Value;

use crate::core::{conversation::session, diagnostics, jsonl};

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("duplicate Pank entry ID")]
    Duplicate,
    #[error("invalid Pank journal entry")]
    Entry,
    #[error("invalid Pank session header")]
    Header,
    #[error("invalid Pank journal JSON")]
    Json(#[from] serde_json::Error),
    #[error("invalid Pank parent reference")]
    Parent,
    #[error("invalid Pank timestamp")]
    Timestamp(#[from] time::Error),
}

struct Entry<'file> {
    line: usize,
    raw: &'file [u8],
    value: Value,
}

fn failure(line: usize, error: Error) -> diagnostics::Record {
    let message = error.to_string();
    let parser = if let Error::Json(error) = error {
        Some(error)
    } else {
        None
    };
    diagnostics::Record {
        line,
        message,
        parser,
    }
}

fn directory(project: &str) -> String {
    let hash = project
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |current, byte| {
            (current ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("project-{hash:016x}")
}

fn header(path: &Path, value: &Value, id: &str) -> Result<(), Error> {
    let project = jsonl::text(value, "project").ok_or(Error::Header)?;
    let folder = directory(project);
    if jsonl::text(value, "type") != Some("pank_session")
        || value.get("version").and_then(Value::as_u64) != Some(1)
        || value
            .get("parentId")
            .is_some_and(|parent| !parent.is_null())
        || !session::is_uuid(id)
        || path.file_stem().is_none_or(|stem| stem != id)
        || project.trim().is_empty()
        || path
            .parent()
            .and_then(Path::file_name)
            .is_none_or(|name| name != folder.as_str())
    {
        return Err(Error::Header);
    }
    Ok(())
}

fn append<'file>(
    path: &Path,
    entries: &mut HashMap<String, Entry<'file>>,
    line: usize,
    raw: &'file [u8],
) -> Result<Option<String>, Error> {
    let value: Value = serde_json::from_slice(raw)?;
    let id = jsonl::text(&value, "id")
        .filter(|id| !id.is_empty())
        .ok_or(Error::Entry)?;
    let kind = jsonl::text(&value, "type").ok_or(Error::Entry)?;
    if entries.is_empty() {
        header(path, &value, id)?;
    } else {
        let parent = jsonl::text(&value, "parentId").ok_or(Error::Parent)?;
        if kind == "pank_session" || !entries.contains_key(parent) {
            return Err(Error::Parent);
        }
    }
    let checkpoint = (kind == "checkpoint").then(|| id.to_string());
    let key = id.to_string();
    let entry = Entry { line, raw, value };
    if entries.insert(key, entry).is_some() {
        return Err(Error::Duplicate);
    }
    Ok(checkpoint)
}

fn branch<'file>(
    path: &Path,
    bytes: &'file [u8],
) -> Result<Vec<Entry<'file>>, diagnostics::Record> {
    let mut entries = HashMap::new();
    let mut head = None;
    for (index, line) in bytes.split_inclusive(|byte| *byte == b'\n').enumerate() {
        let Some(raw) = line.strip_suffix(b"\n") else {
            break;
        };
        let number = index + 1;
        if let Some(id) =
            append(path, &mut entries, number, raw).map_err(|error| failure(number, error))?
        {
            head = Some(id);
        }
    }
    let mut active = Vec::new();
    while let Some(id) = head {
        let entry = entries
            .remove(&id)
            .ok_or_else(|| failure(1, Error::Parent))?;
        head = jsonl::text(&entry.value, "parentId").map(str::to_string);
        active.push(entry);
    }
    active.reverse();
    Ok(active)
}

fn timestamp(millis: i64) -> Result<String, time::Error> {
    let nanos = i128::from(millis) * 1_000_000;
    let date = time::OffsetDateTime::from_unix_timestamp_nanos(nanos)?;
    let formatted = date.format(&time::format_description::well_known::Rfc3339)?;
    Ok(formatted)
}

fn prepare(value: &mut Value) -> Result<bool, Error> {
    match jsonl::text(value, "type") {
        Some("pank_session") => return Ok(true),
        Some("message") if value.get("provider").is_some_and(Value::is_object) => (),
        Some("message") => return Err(Error::Entry),
        Some("tool_call" | "tool_result") => {
            jsonl::text(value, "callId").ok_or(Error::Entry)?;
        }
        _ => return Ok(false),
    }
    if let Some(field) = value.get_mut("timestamp") {
        let millis = field.as_i64().ok_or(Error::Entry)?;
        let date = timestamp(millis)?;
        *field = Value::String(date);
    }
    Ok(true)
}

pub(in crate::core) fn read(
    path: &Path,
    bytes: &[u8],
    emit: &mut impl FnMut(&Value, usize, &[u8]),
) -> Vec<diagnostics::Record> {
    let active = match branch(path, bytes) {
        Ok(active) => active,
        Err(error) => return vec![error],
    };
    let mut failures = Vec::new();
    for mut entry in active {
        match prepare(&mut entry.value) {
            Ok(true) => emit(&entry.value, entry.line, entry.raw),
            Ok(false) => (),
            Err(error) => {
                let record = failure(entry.line, error);
                failures.push(record);
            }
        }
    }
    failures
}
