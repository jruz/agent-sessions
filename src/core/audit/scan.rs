use std::collections::VecDeque;
use std::{env, io, path};

use sha2::Digest as _;
use tokio::task;

use crate::core::audit::{provider, transcript, view};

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
    #[error("HOME must name an absolute directory")]
    Home,
    #[error("attempt reference not found")]
    NotFound,
    #[error("invalid attempt reference")]
    Reference,
}

struct Source {
    agent: provider::Agent,
    path: path::PathBuf,
    relative: path::PathBuf,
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
    let home = env::var_os("HOME")
        .map(path::PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(Error::Home)?;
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
                let agent = provider::label(source.agent);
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

fn session_id(source: &Source) -> String {
    let mut hash = sha2::Sha256::new();
    let agent = provider::label(source.agent);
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
) -> Vec<Source> {
    let mut files = Vec::new();
    for agent in [
        provider::Agent::Pi,
        provider::Agent::Claude,
        provider::Agent::Codex,
    ] {
        let provider_root = provider::root(agent);
        let root = home.join(provider_root);
        let mut pending = VecDeque::from([path::PathBuf::new()]);
        while let Some(relative) = pending.pop_front() {
            let directory = root.join(&relative);
            let mut entries = match tokio::fs::read_dir(&directory).await {
                Ok(entries) => entries,
                Err(error) => {
                    let kind = error.kind();
                    if !(relative.as_os_str().is_empty() && kind == io::ErrorKind::NotFound) {
                        let issue = path_issue("list", &directory, kind);
                        issues.push(issue);
                    }
                    continue;
                }
            };
            loop {
                match entries.next_entry().await {
                    Ok(Some(entry)) => {
                        add_entry(
                            entry,
                            agent,
                            &relative,
                            selected,
                            &mut pending,
                            &mut files,
                            issues,
                        )
                        .await;
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let kind = error.kind();
                        let issue = path_issue("list", &directory, kind);
                        issues.push(issue);
                        break;
                    }
                }
            }
        }
    }
    files
}

async fn add_entry(
    entry: tokio::fs::DirEntry,
    agent: provider::Agent,
    directory: &path::Path,
    selected: Option<&str>,
    pending: &mut VecDeque<path::PathBuf>,
    files: &mut Vec<Source>,
    issues: &mut Vec<String>,
) {
    let name = entry.file_name();
    let relative = directory.join(name);
    let extension = std::ffi::OsStr::new("jsonl");
    match entry.file_type().await {
        Ok(kind) if kind.is_dir() => pending.push_back(relative),
        Ok(kind) if !kind.is_symlink() && relative.extension() == Some(extension) => {
            let path = entry.path();
            match entry.metadata().await {
                Ok(metadata) if metadata.is_file() => {
                    let source = Source {
                        agent,
                        path,
                        relative,
                    };
                    if selected.is_none_or(|session| session == session_id(&source)) {
                        files.push(source);
                    }
                }
                Ok(_) => (),
                Err(error) => {
                    let reason = error.kind();
                    let issue = path_issue("inspect", &path, reason);
                    issues.push(issue);
                }
            }
        }
        Ok(_) => (),
        Err(error) => {
            let path = entry.path();
            let kind = error.kind();
            let issue = path_issue("inspect", &path, kind);
            issues.push(issue);
        }
    }
}

fn path_issue(action: &str, path: &path::Path, kind: io::ErrorKind) -> String {
    let name = crate::utils::output::path_text(path);
    format!("cannot {action} {name}: {kind}")
}
