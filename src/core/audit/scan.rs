use std::{env, io, path};

use sha2::Digest as _;
use tokio::task;

use crate::core::audit::{transcript, view};
use crate::core::sessions;

const READ_LIMIT: usize = 8;

pub enum Query {
    Show {
        reference: String,
    },
    Tools {
        command: String,
        project: Option<path::PathBuf>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("provide a bare executable name")]
    Command,
    #[error("cannot resolve the current directory")]
    CurrentDirectory(#[source] io::Error),
    #[error(transparent)]
    Home(#[from] sessions::Error),
    #[error("attempt reference not found")]
    NotFound,
    #[error("invalid attempt reference")]
    Reference,
}

pub struct Report {
    pub issues: Vec<String>,
    pub rows: Vec<String>,
}

pub fn tools_query(command: String, project: Option<path::PathBuf>) -> Result<Query, Error> {
    if command.is_empty()
        || command.contains('/')
        || command
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(Error::Command);
    }
    let project = match project {
        Some(project) if project.is_relative() => {
            let current = match env::current_dir() {
                Ok(current) => current,
                Err(error) => {
                    let error = Error::CurrentDirectory(error);
                    return Err(error);
                }
            };
            let absolute = current.join(project);
            Some(absolute)
        }
        other => other,
    };
    let project = project.as_deref().map(crate::utils::output::normalize_path);
    Ok(Query::Tools { command, project })
}

fn target_session(reference: &str) -> Option<&str> {
    let (session, rest) = reference.split_once(':')?;
    let mut parts = rest.split(':');
    if !digest(session) {
        return None;
    }
    for _part in ["line", "event", "index"] {
        if !parts
            .next()
            .is_some_and(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return None;
        }
    }
    let request = parts.next()?;
    (digest(request) && parts.next().is_none()).then_some(session)
}

fn digest(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

#[tracing::instrument(skip_all)]
pub async fn run(query: &Query) -> Result<Report, Error> {
    let selected = match query {
        Query::Show { reference } => {
            let session = target_session(reference).ok_or(Error::Reference)?;
            Some(session)
        }
        Query::Tools { .. } => None,
    };
    let home = sessions::home()?;
    let mut issues = Vec::new();
    let sources = discover(&home, selected, &mut issues).await;
    let mut rows = Vec::new();
    let mut tasks = task::JoinSet::new();
    let mut sources = sources.into_iter();
    loop {
        while tasks.len() < READ_LIMIT {
            let Some(source) = sources.next() else {
                break;
            };
            let command = match query {
                Query::Tools { command, .. } => {
                    let command = command.clone();
                    Some(command)
                }
                Query::Show { .. } => None,
            };
            task::JoinSet::spawn(&mut tasks, async move {
                let session = session_id(&source);
                let command = command.as_deref();
                let transcript = transcript::read(source.agent, &source.path, command).await;
                (source, session, transcript)
            });
        }
        match tasks.join_next().await {
            Some(Ok((source, session, transcript))) => {
                let agent = sessions::label(source.agent);
                let diagnostics = transcript
                    .issues
                    .into_iter()
                    .map(|message| format!("{agent} {session}: {message}"));
                issues.extend(diagnostics);
                let matches = match query {
                    Query::Tools { project, .. } => {
                        let project = project.as_deref();
                        view::tools(source.agent, &session, project, &transcript.attempts)
                    }
                    Query::Show { reference } => {
                        view::show(source.agent, &session, reference, &transcript.attempts)
                    }
                };
                rows.extend(matches);
            }
            Some(Err(error)) => {
                let detail = if error.is_cancelled() {
                    "cancelled"
                } else {
                    "failed"
                };
                issues.push(format!("transcript reader task {detail}"));
            }
            None => break,
        }
    }
    if selected.is_none() {
        rows.sort_unstable();
    }
    issues.sort_unstable();
    Ok(Report { issues, rows })
}

pub fn require_match(query: &Query, report: &Report) -> Result<(), Error> {
    if matches!(query, Query::Show { .. }) && report.rows.is_empty() {
        return Err(Error::NotFound);
    }
    Ok(())
}

pub(in crate::core) fn session_id(source: &sessions::Source) -> String {
    let mut hash = sha2::Sha256::new();
    let agent = sessions::label(source.agent);
    let relative = source.relative.as_os_str().as_encoded_bytes();
    hash.update(agent);
    hash.update([0]);
    hash.update(relative);
    let digest = hash.finalize();
    hex::encode(digest)
}

async fn discover(
    home: &path::Path,
    selected: Option<&str>,
    issues: &mut Vec<String>,
) -> Vec<sessions::Source> {
    let mut files = Vec::new();
    for agent in [
        sessions::Agent::Pi,
        sessions::Agent::Claude,
        sessions::Agent::Codex,
    ] {
        let sources = sessions::discover(home, agent, issues).await;
        let matches = sources
            .into_iter()
            .filter(|source| selected.is_none_or(|session| session == session_id(source)));
        files.extend(matches);
    }
    files
}
