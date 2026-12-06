use std::collections::{HashMap, HashSet};
use std::{io, path};

use sha2::Digest as _;

use tokio::io::AsyncBufReadExt as _;

use crate::core::audit::provider::{self, Agent, Event, Outcome};
use crate::libs::shell;

const RECORD_LIMIT: usize = 1024 * 1024;

pub struct Attempt {
    pub arguments: Vec<&'static str>,
    pub event: usize,
    pub executable: String,
    pub index: usize,
    pub line: usize,
    pub outcome: Outcome,
    pub project: Option<path::PathBuf>,
    pub request: [u8; 32],
    pub time: Option<String>,
}

pub struct Transcript {
    pub attempts: Vec<Attempt>,
    pub issues: Vec<String>,
}

#[derive(Default)]
struct Records {
    attempts: Vec<(String, Attempt)>,
    evidence: HashMap<String, Outcome>,
    ids: HashSet<String>,
    issues: Vec<String>,
    project: Option<path::PathBuf>,
    repeated: HashSet<String>,
}

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("invalid record envelope")]
    Envelope,
    #[error("invalid JSON record")]
    Json(#[from] serde_json::Error),
}

#[tracing::instrument(skip_all)]
pub async fn read(agent: Agent, file: &path::Path, command: Option<&str>) -> Transcript {
    let mut records = Records::default();
    match tokio::fs::File::open(file).await {
        Ok(file) => read_lines(agent, file, command, &mut records).await,
        Err(error) => records.issues.push(format!(
            "cannot open {}: {}",
            crate::utils::output::path_text(file),
            error.kind()
        )),
    }
    let attempts = records
        .attempts
        .into_iter()
        .map(|(id, mut attempt)| {
            if !records.repeated.contains(&id)
                && let Some(outcome) = records.evidence.get(&id)
            {
                attempt.outcome = *outcome;
            }
            attempt
        })
        .collect();
    Transcript {
        attempts,
        issues: records.issues,
    }
}

async fn read_lines(
    agent: Agent,
    file: tokio::fs::File,
    command: Option<&str>,
    records: &mut Records,
) {
    let mut reader = tokio::io::BufReader::new(file);
    let mut bytes = Vec::new();
    let mut line = 0;
    loop {
        bytes.clear();
        match read_record(&mut reader, &mut bytes).await {
            Ok(None) => break,
            Ok(Some(oversized)) => {
                line += 1;
                if oversized {
                    records
                        .issues
                        .push(format!("line {line}: record exceeds {RECORD_LIMIT} bytes"));
                    continue;
                }
                if !bytes.iter().all(u8::is_ascii_whitespace)
                    && let Err(error) = record(agent, &bytes, line, command, records)
                {
                    records.issues.push(format!("line {line}: {error}"));
                }
            }
            Err(error) => {
                records
                    .issues
                    .push(format!("cannot read after line {line}: {:?}", error.kind()));
                break;
            }
        }
    }
}

async fn read_record(
    reader: &mut tokio::io::BufReader<tokio::fs::File>,
    bytes: &mut Vec<u8>,
) -> io::Result<Option<bool>> {
    let mut oversized = false;
    loop {
        let chunk = reader.fill_buf().await?;
        if chunk.is_empty() {
            let status = (oversized || !bytes.is_empty()).then_some(oversized);
            return Ok(status);
        }
        let newline = chunk.iter().position(|byte| *byte == b'\n');
        let length = match newline {
            Some(end) => end,
            None => chunk.len(),
        };
        if !oversized && let Some(part) = chunk.get(..length) {
            if bytes.len() + part.len() <= RECORD_LIMIT {
                bytes.extend_from_slice(part);
            } else {
                oversized = true;
            }
        }
        let terminated = newline.is_some();
        let delimiter = usize::from(terminated);
        reader.consume(length + delimiter);
        if terminated {
            break;
        }
    }
    let status = Some(oversized);
    Ok(status)
}

fn record(
    agent: Agent,
    bytes: &[u8],
    line: usize,
    command: Option<&str>,
    records: &mut Records,
) -> Result<(), Error> {
    let value = serde_json::from_slice(bytes)?;
    if provider::text(&value, "type").is_none() {
        return Err(Error::Envelope);
    }
    if let Some(project) = provider::project(agent, &value) {
        let normalized = crate::utils::output::normalize_path(project);
        records.project = Some(normalized);
    }
    let time = provider::text(&value, "timestamp").filter(|value| timestamp(value));
    let events = provider::events(agent, &value);
    let mut request = None;
    for (event, item) in events.into_iter().enumerate() {
        match item {
            Event::Call {
                id,
                command: source,
            } => {
                let owned = id.to_string();
                if !records.ids.insert(owned) {
                    let repeated = id.to_string();
                    records.repeated.insert(repeated);
                }
                let source = match source {
                    Ok(Some(source)) => source,
                    Ok(None) => continue,
                    Err(error) => {
                        records.issues.push(format!("line {line}: {error}"));
                        continue;
                    }
                };
                match shell::invocations(&source) {
                    Ok(invocations) => {
                        for (index, invocation) in invocations.into_iter().enumerate() {
                            if command.is_none_or(|name| name == invocation.name) {
                                let fingerprint = request.get_or_insert_with(|| {
                                    let digest = sha2::Sha256::digest(bytes);
                                    <[u8; 32]>::from(digest)
                                });
                                records.attempts.push((
                                    id.to_string(),
                                    Attempt {
                                        line,
                                        event,
                                        index,
                                        project: records.project.clone(),
                                        request: *fingerprint,
                                        time: time.map(str::to_string),
                                        outcome: Outcome::Unknown,
                                        arguments: redact(&invocation),
                                        executable: invocation.name,
                                    },
                                ));
                            }
                        }
                    }
                    Err(error) => records.issues.push(format!("line {line}: {error}")),
                }
            }
            Event::Evidence { id, outcome } => {
                let id = id.to_string();
                records
                    .evidence
                    .entry(id)
                    .and_modify(|previous| {
                        if *previous != outcome {
                            *previous = Outcome::Unknown;
                        }
                    })
                    .or_insert(outcome);
            }
        }
    }
    Ok(())
}

fn timestamp(value: &str) -> bool {
    let Some((date, time)) = value.split_once('T') else {
        return false;
    };
    date.len() == 10
        && date.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 4 | 7) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
        && time.len() <= 24
        && time.len() >= 9
        && time
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b':' | b'.' | b'+' | b'-' | b'Z'))
}

fn redact(invocation: &shell::Invocation) -> Vec<&'static str> {
    if invocation.name != "chrome-cli" {
        return vec!["[redacted]"; invocation.arguments.len()];
    }
    let mut rendered = Vec::new();
    let mut verb = None;
    let mut value_pending = false;
    let mut opaque = false;
    for value in &invocation.arguments {
        let value = value.as_deref();
        if opaque || value_pending {
            rendered.push("[redacted]");
            value_pending = false;
        } else if value == Some("--") {
            rendered.push("--");
            opaque = true;
        } else if let Some(flag) = known(value, &["--json", "--help", "-h", "--version"]) {
            rendered.push(flag);
        } else if verb.is_none() {
            verb = chrome_verb(value);
            if let Some(verb) = verb {
                rendered.push(verb);
            } else {
                rendered.push("[redacted]");
                opaque = true;
            }
        } else if let Some((flag, inline)) = chrome_option(verb, value) {
            rendered.push(flag);
            if inline {
                rendered.push("[redacted]");
            }
            value_pending = !inline;
        } else {
            rendered.push("[redacted]");
            opaque =
                verb != Some("navigate") || !matches!(value, Some(text) if !text.starts_with('-'));
        }
    }
    rendered
}

fn known(value: Option<&str>, words: &[&'static str]) -> Option<&'static str> {
    let value = value?;
    words.iter().copied().find(|word| *word == value)
}

fn chrome_verb(value: Option<&str>) -> Option<&'static str> {
    known(
        value,
        &[
            "back",
            "click",
            "console",
            "daemon-start",
            "daemon-status",
            "daemon-stop",
            "drag",
            "emulate",
            "eval",
            "fill",
            "fill-form",
            "hover",
            "kill",
            "kill-all",
            "launch",
            "navigate",
            "network",
            "new-page",
            "oneshot",
            "pages",
            "press",
            "reload",
            "screenshot",
            "scroll",
            "snapshot",
            "text",
            "wait",
        ],
    )
}

fn chrome_option(verb: Option<&str>, value: Option<&str>) -> Option<(&'static str, bool)> {
    let value = value?;
    let (flag, inline) = match value.split_once('=') {
        Some((flag, _)) => (flag, true),
        None => (value, false),
    };
    let options: &[&str] = match verb {
        Some("navigate") => &["--session", "-s", "--port", "--timeout", "--init-script"],
        Some(
            "back" | "click" | "console" | "drag" | "emulate" | "eval" | "fill" | "fill-form"
            | "hover" | "kill" | "network" | "new-page" | "pages" | "press" | "reload"
            | "screenshot" | "scroll" | "snapshot" | "text" | "wait",
        ) => &["--session", "-s", "--port"],
        _ => &[],
    };
    let candidate = Some(flag);
    let recognized = known(candidate, options)?;
    Some((recognized, inline))
}
