use std::collections::VecDeque;
use std::{env, io, path};

use sha2::Digest as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Agent {
    Claude,
    Codex,
    Pi,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("HOME must name an absolute directory")]
    Home,
}

pub struct Source {
    pub agent: Agent,
    pub path: path::PathBuf,
    pub reference: String,
}

fn reference(agent: Agent, relative: &path::Path) -> String {
    let mut hash = sha2::Sha256::new();
    let agent = label(agent);
    let relative = relative.as_os_str().as_encoded_bytes();
    hash.update(agent);
    hash.update([0]);
    hash.update(relative);
    let digest = hash.finalize();
    hex::encode(digest)
}

pub fn label(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => "pi",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

fn root(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => ".pi/agent/sessions",
        Agent::Claude => ".claude/projects",
        Agent::Codex => ".codex/sessions",
    }
}

pub fn home() -> Result<path::PathBuf, Error> {
    env::var_os("HOME")
        .map(path::PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(Error::Home)
}

#[tracing::instrument(skip_all)]
pub async fn discover(home: &path::Path, agent: Agent, issues: &mut Vec<String>) -> Vec<Source> {
    let mut files = Vec::new();
    let provider_root = root(agent);
    let root = home.join(provider_root);
    let initial = path::PathBuf::new();
    let mut pending = VecDeque::from([initial]);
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
                    add_entry(entry, agent, &relative, &mut pending, &mut files, issues).await;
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
    files
}

async fn add_entry(
    entry: tokio::fs::DirEntry,
    agent: Agent,
    directory: &path::Path,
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
                Ok(metadata) if metadata.is_file() => files.push(Source {
                    agent,
                    path,
                    reference: reference(agent, &relative),
                }),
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
