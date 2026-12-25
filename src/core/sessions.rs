use std::collections::VecDeque;
use std::{env, io, path};

use sha2::Digest as _;

#[derive(Clone, Copy, PartialEq, Eq, Debug, clap::ValueEnum)]
pub enum Agent {
    Agy,
    Claude,
    Codex,
    Pank,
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

pub(in crate::core) fn hexadecimal(text: &str) -> bool {
    text.bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

pub(in crate::core) fn short_id(text: &str) -> bool {
    let length = text.len();
    (8..64).contains(&length)
        && hexadecimal(text)
        && text.bytes().any(|byte| byte.is_ascii_alphabetic())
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
        Agent::Agy => "agy",
        Agent::Pi => "pi",
        Agent::Pank => "pank",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

fn root(home: &path::Path, agent: Agent) -> path::PathBuf {
    match agent {
        Agent::Agy => home.join(".gemini/antigravity-cli/brain"),
        Agent::Pank => {
            let config = match env::var_os("PANK_CONFIG_DIR").filter(|dir| !dir.is_empty()) {
                Some(config) => path::PathBuf::from(config),
                None => home.join(".config/pank"),
            };
            config.join("sessions")
        }
        Agent::Pi => home.join(".pi/agent/sessions"),
        Agent::Claude => home.join(".claude/projects"),
        Agent::Codex => home.join(".codex/sessions"),
    }
}

pub fn home() -> Result<path::PathBuf, Error> {
    env::var_os("HOME")
        .map(path::PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or(Error::Home)
}

pub(in crate::core) async fn sources(
    agent: Option<Agent>,
    issues: &mut Vec<String>,
) -> Result<Vec<Source>, Error> {
    let home = home()?;
    let mut sources = Vec::new();
    for provider in [
        Agent::Agy,
        Agent::Pi,
        Agent::Claude,
        Agent::Codex,
        Agent::Pank,
    ] {
        if agent.is_none_or(|selected| selected == provider) {
            let files = discover(&home, provider, issues).await;
            sources.extend(files);
        }
    }
    Ok(sources)
}

#[tracing::instrument(skip_all)]
pub async fn discover(home: &path::Path, agent: Agent, issues: &mut Vec<String>) -> Vec<Source> {
    if agent == Agent::Agy {
        return discover_agy(home, issues).await;
    }
    let mut files = Vec::new();
    let root = root(home, agent);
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
    let journal = directory
        .as_os_str()
        .as_encoded_bytes()
        .starts_with(b"project-");
    let extension = if agent == Agent::Pank && !journal {
        "json"
    } else {
        "jsonl"
    };
    let extension = std::ffi::OsStr::new(extension);
    match entry.file_type().await {
        Ok(kind) if kind.is_dir() => {
            if agent != Agent::Pank || directory.as_os_str().is_empty() {
                pending.push_back(relative);
            }
        }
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

async fn discover_agy(home: &path::Path, issues: &mut Vec<String>) -> Vec<Source> {
    let mut files = Vec::new();
    let root = root(home, Agent::Agy);
    let mut entries = match tokio::fs::read_dir(&root).await {
        Ok(entries) => entries,
        Err(error) => {
            let kind = error.kind();
            if kind != io::ErrorKind::NotFound {
                let issue = path_issue("list", &root, kind);
                issues.push(issue);
            }
            return files;
        }
    };
    loop {
        match entries.next_entry().await {
            Ok(Some(entry)) => add_agy_entry(entry, &mut files, issues).await,
            Ok(None) => break,
            Err(error) => {
                let kind = error.kind();
                let issue = path_issue("list", &root, kind);
                issues.push(issue);
                break;
            }
        }
    }
    files
}

async fn add_agy_entry(
    entry: tokio::fs::DirEntry,
    files: &mut Vec<Source>,
    issues: &mut Vec<String>,
) {
    let kind = match entry.file_type().await {
        Ok(kind) => kind,
        Err(error) => {
            let path = entry.path();
            let reason = error.kind();
            let issue = path_issue("inspect", &path, reason);
            issues.push(issue);
            return;
        }
    };
    if !kind.is_dir() {
        return;
    }
    let name = entry.file_name();
    let relative = path::PathBuf::from(name).join(".system_generated/logs/transcript_full.jsonl");
    let path = entry
        .path()
        .join(".system_generated/logs/transcript_full.jsonl");
    match tokio::fs::symlink_metadata(&path).await {
        Ok(metadata) if metadata.is_file() => files.push(Source {
            agent: Agent::Agy,
            path,
            reference: reference(Agent::Agy, &relative),
        }),
        Ok(_) => (),
        Err(error) => {
            let reason = error.kind();
            if reason != io::ErrorKind::NotFound {
                let issue = path_issue("inspect", &path, reason);
                issues.push(issue);
            }
        }
    }
}
