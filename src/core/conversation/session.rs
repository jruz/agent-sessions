use std::path;

use crate::core::jsonl;
use crate::core::sessions::{self, Agent};

use super::messages;

#[derive(Clone, Debug)]
pub struct Id(String);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("session ID matches more than one file")]
    Ambiguous,
    #[error("could not search all session directories")]
    Discovery,
    #[error(transparent)]
    Home(#[from] sessions::Error),
    #[error("the selected transcript does not confirm the requested session ID")]
    Identity,
    #[error("expected a session UUID (8-4-4-4-12 hexadecimal digits)")]
    InvalidId,
    #[error("session not found")]
    NotFound,
    #[error("could not read a conversation from the selected session")]
    Unreadable,
}

pub fn parse_id(raw: &str) -> Result<Id, Error> {
    let groups = [8, 4, 4, 4, 12];
    let parts = raw.split('-');
    if parts.clone().count() != groups.len()
        || !parts.zip(groups).all(|(part, size)| {
            part.len() == size && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
    {
        return Err(Error::InvalidId);
    }
    let normalized = raw.to_ascii_lowercase();
    let id = Id(normalized);
    Ok(id)
}

#[tracing::instrument(skip_all)]
pub async fn read(
    agent: Agent,
    id: &Id,
    issues: &mut Vec<String>,
    color: bool,
) -> Result<String, Error> {
    let home = sessions::home()?;
    let sources = sessions::discover(&home, agent, issues).await;
    if !issues.is_empty() {
        return Err(Error::Discovery);
    }
    let paths = sources.into_iter().map(|source| source.path);
    let path = select(agent, id, paths)?;
    read_selected(agent, id, &path, issues, color).await
}

async fn read_selected(
    agent: Agent,
    id: &Id,
    path: &path::Path,
    issues: &mut Vec<String>,
    color: bool,
) -> Result<String, Error> {
    let mut entries = Vec::new();
    let mut confirmed = false;
    let mut mismatch = false;
    let read_issues = jsonl::read(path, |value, _line| {
        match recorded_id(agent, value) {
            Ok(Some(recorded)) if recorded.eq_ignore_ascii_case(&id.0) => confirmed = true,
            Ok(None) => (),
            Ok(Some(_)) | Err(_) => mismatch = true,
        }
        if let Some(message) = messages::decode(agent, value) {
            mismatch |= !confirmed;
            let entry = messages::render(&message, color);
            entries.push(entry);
        }
    })
    .await;
    if !read_issues.is_empty() {
        issues.extend(read_issues);
        return Err(Error::Unreadable);
    }
    if mismatch || !confirmed {
        return Err(Error::Identity);
    }
    let text = entries.join("\n");
    Ok(text)
}

fn recorded_id(agent: Agent, record: &serde_json::Value) -> Result<Option<&str>, Error> {
    let kind = jsonl::text(record, "type");
    let id = match (agent, kind) {
        (Agent::Pi, Some("session")) => jsonl::text(record, "id"),
        (Agent::Claude, Some("user" | "assistant")) => jsonl::text(record, "sessionId"),
        (Agent::Codex, Some("session_meta")) => {
            let payload = record.get("payload").ok_or(Error::Identity)?;
            jsonl::text(payload, "id")
        }
        _ => return Ok(None),
    };
    id.map(Some).ok_or(Error::Identity)
}

fn select(
    agent: Agent,
    id: &Id,
    paths: impl Iterator<Item = path::PathBuf>,
) -> Result<path::PathBuf, Error> {
    let mut matched = paths.filter(|path| matches_id(agent, id, path));
    let path = matched.next().ok_or(Error::NotFound)?;
    if matched.next().is_some() {
        return Err(Error::Ambiguous);
    }
    Ok(path)
}

fn matches_id(agent: Agent, id: &Id, path: &path::Path) -> bool {
    let Some(stem) = path.file_stem().and_then(std::ffi::OsStr::to_str) else {
        return false;
    };
    let stem = stem.to_ascii_lowercase();
    let Some(prefix) = stem.strip_suffix(&id.0) else {
        return false;
    };
    match agent {
        Agent::Pi => prefix.is_empty() || prefix.ends_with('_'),
        Agent::Claude => prefix.is_empty(),
        Agent::Codex => prefix.starts_with("rollout-") && prefix.ends_with('-'),
    }
}
