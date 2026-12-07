use std::collections::{HashMap, HashSet};
use std::path;

use sha2::Digest as _;

use crate::core::audit::provider::{self, Event, Outcome};
use crate::core::{jsonl, sessions};
use crate::libs::shell;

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
    project: Option<path::PathBuf>,
    repeated: HashSet<String>,
}

#[tracing::instrument(skip_all)]
pub async fn read(agent: sessions::Agent, file: &path::Path, command: Option<&str>) -> Transcript {
    let mut records = Records::default();
    let issues = jsonl::read_with_bytes(file, |value, line, bytes, issues| {
        record(agent, value, bytes, line, command, &mut records, issues);
    })
    .await;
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
    Transcript { attempts, issues }
}

fn record(
    agent: sessions::Agent,
    value: &serde_json::Value,
    bytes: &[u8],
    line: usize,
    command: Option<&str>,
    records: &mut Records,
    issues: &mut Vec<String>,
) {
    if let Some(project) = provider::project(agent, value) {
        let normalized = crate::utils::output::normalize_path(project);
        records.project = Some(normalized);
    }
    let time = jsonl::text(value, "timestamp").filter(|value| timestamp(value));
    let events = provider::events(agent, value);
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
                        issues.push(format!("line {line}: {error}"));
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
                    Err(error) => issues.push(format!("line {line}: {error}")),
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
