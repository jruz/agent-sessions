use std::path;

use crate::core::audit::provider::Outcome;
use crate::core::audit::transcript::Attempt;
use crate::core::sessions;

pub fn reference(session: &str, attempt: &Attempt) -> String {
    let request = hex::encode(attempt.request);
    format!(
        "{session}:{}:{}:{}:{request}",
        attempt.line, attempt.event, attempt.index
    )
}

pub fn row(agent: sessions::Agent, session: &str, attempt: &Attempt) -> String {
    let project = match &attempt.project {
        Some(project) => crate::utils::output::path_text(project),
        None => "unknown".to_string(),
    };
    let time = match &attempt.time {
        Some(time) => time.as_str(),
        None => "unknown",
    };
    let outcome = match attempt.outcome {
        Outcome::Success => "success",
        Outcome::Error => "error",
        Outcome::Unknown => "unknown",
    };
    format!(
        "{}\t{project}\t{session}\t{time}\t{outcome}\t{}",
        sessions::label(agent),
        reference(session, attempt)
    )
}

pub fn tools(
    agent: sessions::Agent,
    session: &str,
    project: Option<&path::Path>,
    attempts: &[Attempt],
) -> Vec<String> {
    attempts
        .iter()
        .filter(|attempt| project.is_none_or(|project| attempt.project.as_deref() == Some(project)))
        .map(|attempt| row(agent, session, attempt))
        .collect()
}

pub fn show(
    agent: sessions::Agent,
    session: &str,
    target: &str,
    attempts: &[Attempt],
) -> Vec<String> {
    let Some(focus) = attempts
        .iter()
        .find(|attempt| reference(session, attempt) == target)
    else {
        return Vec::new();
    };
    let same_command: Vec<_> = attempts
        .iter()
        .filter(|attempt| {
            attempt.executable == focus.executable && attempt.project == focus.project
        })
        .collect();
    let Some(index) = same_command
        .iter()
        .position(|attempt| std::ptr::eq(*attempt, focus))
    else {
        return Vec::new();
    };
    let name = if focus.executable == "chrome-cli" {
        "chrome-cli"
    } else {
        "[executable]"
    };
    same_command
        .iter()
        .enumerate()
        .filter(|(other, _)| other.abs_diff(index) <= 2)
        .map(|(other, attempt)| {
            let marker = if other == index { ">" } else { " " };
            let summary = row(agent, session, attempt);
            let arguments = attempt.arguments.join(" ");
            format!("{marker}\t{summary}\t{name} {arguments}")
        })
        .collect()
}
