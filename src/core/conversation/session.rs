use std::path;

use crate::core::sessions::{self, Agent};
use crate::core::{agy, jsonl};

use super::messages;

#[derive(Clone, Debug)]
pub struct Id(String);

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("session ID matches multiple agents; specify --agent")]
    Agents,
    #[error("session ID matches more than one file")]
    Ambiguous,
    #[error("could not search all session directories: {0}")]
    Discovery(String),
    #[error(transparent)]
    Home(#[from] sessions::Error),
    #[error("the selected transcript does not confirm the requested session ID")]
    Identity,
    #[error("expected a session UUID (8-4-4-4-12 hexadecimal digits) or numeric Pank ID")]
    InvalidId,
    #[error("session not found")]
    NotFound,
    #[error("could not read a conversation from the selected session: {0}")]
    Unreadable(String),
}

pub fn parse_id(raw: &str) -> Result<Id, Error> {
    if !raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit()) {
        let normalized = raw.to_string();
        let id = Id(normalized);
        return Ok(id);
    }
    if !is_uuid(raw) {
        return Err(Error::InvalidId);
    }
    let normalized = raw.to_ascii_lowercase();
    let id = Id(normalized);
    Ok(id)
}

pub(in crate::core) fn is_uuid(raw: &str) -> bool {
    let groups = [8, 4, 4, 4, 12];
    let parts = raw.split('-');
    parts.clone().count() == groups.len()
        && parts.zip(groups).all(|(part, size)| {
            part.len() == size && part.bytes().all(|byte| byte.is_ascii_hexdigit())
        })
}

#[tracing::instrument(skip_all)]
pub async fn read(
    agent: Option<Agent>,
    id: &Id,
    issues: &mut Vec<String>,
    color: bool,
) -> Result<String, Error> {
    let source = resolve(agent, id, issues).await?;
    read_selected(&source, id, issues, color).await
}

#[tracing::instrument(skip_all)]
pub async fn resolve(
    agent: Option<Agent>,
    id: &Id,
    issues: &mut Vec<String>,
) -> Result<sessions::Source, Error> {
    let home = sessions::home()?;
    let mut matched = Vec::new();
    for provider in [
        Agent::Agy,
        Agent::Pi,
        Agent::Claude,
        Agent::Codex,
        Agent::Pank,
    ] {
        if agent.is_some_and(|agent| agent != provider) {
            continue;
        }
        let sources = sessions::discover(&home, provider, issues).await;
        let matching = sources
            .into_iter()
            .filter(|source| matches_id(provider, id, &source.path));
        matched.extend(matching);
    }
    if !issues.is_empty() {
        let diagnostics = issues.join("; ");
        let error = Error::Discovery(diagnostics);
        return Err(error);
    }
    let mut matched = matched.into_iter();
    let source = matched.next().ok_or(Error::NotFound)?;
    let duplicates: Vec<_> = matched.collect();
    if duplicates.iter().any(|other| other.agent != source.agent) {
        return Err(Error::Agents);
    }
    if !duplicates.is_empty() {
        return Err(Error::Ambiguous);
    }
    Ok(source)
}

async fn read_selected(
    source: &sessions::Source,
    id: &Id,
    issues: &mut Vec<String>,
    color: bool,
) -> Result<String, Error> {
    let mut entries = Vec::new();
    read_records(source, id, issues, |value, _, _, _| {
        if let Some(message) = messages::decode(source.agent, value) {
            let entry = messages::render(&message, color);
            entries.push(entry);
        }
    })
    .await?;
    let text = entries.join("\n");
    Ok(text)
}

#[tracing::instrument(skip_all)]
pub async fn read_records<F>(
    source: &sessions::Source,
    id: &Id,
    issues: &mut Vec<String>,
    mut record: F,
) -> Result<(), Error>
where
    F: FnMut(&serde_json::Value, usize, &[u8], &mut Vec<String>),
{
    let mut confirmed = false;
    let mut mismatch = false;
    let agent = source.agent;
    let read_issues = jsonl::read_with_bytes(
        source,
        jsonl::Mode::Strict,
        |value, line, bytes, diagnostics| {
            match recorded_id(agent, value) {
                Ok(Some(recorded)) if recorded.eq_ignore_ascii_case(&id.0) => confirmed = true,
                Ok(None) => (),
                Ok(Some(_)) | Err(_) => mismatch = true,
            }
            if messages::decode(agent, value).is_some() {
                mismatch |= !confirmed;
            }
            record(value, line, bytes, diagnostics);
        },
    )
    .await;
    if !read_issues.is_empty() {
        issues.extend(read_issues);
        let diagnostics = issues.join("; ");
        let error = Error::Unreadable(diagnostics);
        return Err(error);
    }
    if mismatch || !confirmed {
        return Err(Error::Identity);
    }
    Ok(())
}

fn recorded_id(agent: Agent, record: &serde_json::Value) -> Result<Option<&str>, Error> {
    let kind = jsonl::text(record, "type");
    let id = match (agent, kind) {
        (Agent::Agy, Some("agy_session"))
        | (Agent::Pi, Some("session"))
        | (Agent::Pank, Some("pank_session")) => jsonl::text(record, "id"),
        (Agent::Claude, Some("user" | "assistant")) => jsonl::text(record, "sessionId"),
        (Agent::Codex, Some("session_meta")) => {
            let payload = record.get("payload").ok_or(Error::Identity)?;
            jsonl::text(payload, "id")
        }
        _ => return Ok(None),
    };
    id.map(Some).ok_or(Error::Identity)
}

fn matches_id(agent: Agent, id: &Id, path: &path::Path) -> bool {
    if agent == Agent::Agy {
        return id.0.contains('-')
            && agy::session_id(path).is_some_and(|session| session.eq_ignore_ascii_case(&id.0));
    }
    let Some(stem) = path.file_stem().and_then(std::ffi::OsStr::to_str) else {
        return false;
    };
    let stem = stem.to_ascii_lowercase();
    let Some(prefix) = stem.strip_suffix(&id.0) else {
        return false;
    };
    if agent != Agent::Pank && !id.0.contains('-') {
        return false;
    }
    match agent {
        Agent::Agy => false,
        Agent::Pi => prefix.is_empty() || prefix.ends_with('_'),
        Agent::Claude | Agent::Pank => prefix.is_empty(),
        Agent::Codex => prefix.starts_with("rollout-") && prefix.ends_with('-'),
    }
}
