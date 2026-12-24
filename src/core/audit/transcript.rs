use std::collections::{HashMap, HashSet};
use std::path;

use sha2::Digest as _;

use crate::core::audit::provider::{self, Event, Outcome};
use crate::core::{jsonl, sessions};
use crate::libs::shell;

pub struct Attempt {
    pub event: usize,
    pub executable: String,
    pub index: usize,
    pub line: usize,
    pub outcome: Outcome,
    pub project: Option<path::PathBuf>,
    pub request: [u8; 32],
    pub source: String,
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
pub async fn read(source: &sessions::Source, command: Option<&str>) -> Transcript {
    let mut records = Records::default();
    let issues = jsonl::read_with_bytes(
        source,
        jsonl::Mode::Recover,
        |value, line, bytes, issues| {
            record(
                source.agent,
                value,
                bytes,
                line,
                command,
                &mut records,
                issues,
            );
        },
    )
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
                        let message = error.to_string();
                        issues.push(message);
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
                                        source: source.clone(),
                                        executable: invocation.name,
                                    },
                                ));
                            }
                        }
                    }
                    Err(error) => {
                        let message = error.to_string();
                        issues.push(message);
                    }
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
