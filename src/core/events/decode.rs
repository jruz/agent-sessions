use std::collections::{HashMap, HashSet};

use serde_json::Value;
use sha2::Digest as _;

use crate::core::audit::provider;
use crate::core::conversation::{messages, session};
use crate::core::events::model::{Content, Event, Status};
use crate::core::{agy, jsonl, sessions};

type Decoded = Vec<(Option<String>, Content)>;

#[derive(Debug, thiserror::Error)]
enum Error {
    #[error("invalid tool arguments")]
    Arguments(#[from] serde_json::Error),
    #[error("invalid shell command source")]
    Command,
}

#[derive(Default)]
struct Records {
    calls: HashSet<String>,
    events: Vec<(Option<String>, Event)>,
    evidence: HashMap<String, Status>,
    outputs: HashMap<String, Vec<String>>,
    project: Option<std::path::PathBuf>,
    repeated: HashSet<String>,
}

#[tracing::instrument(skip_all)]
pub async fn read(source: &sessions::Source) -> (Vec<Event>, Vec<String>) {
    let mut records = Records::default();
    let issues = jsonl::read_with_bytes(
        source,
        jsonl::Mode::Recover,
        |value, line, bytes, issues| {
            record(source, value, line, bytes, &mut records, issues);
        },
    )
    .await;
    finish(records, issues)
}

#[tracing::instrument(skip_all)]
pub async fn read_verified(
    source: &sessions::Source,
    id: &session::Id,
) -> Result<(Vec<Event>, Vec<String>), session::Error> {
    let mut records = Records::default();
    let mut issues = Vec::new();
    session::read_records(
        source,
        id,
        &mut issues,
        |value, line, bytes, diagnostics| {
            record(source, value, line, bytes, &mut records, diagnostics);
        },
    )
    .await?;
    let decoded = finish(records, issues);
    Ok(decoded)
}

fn finish(records: Records, issues: Vec<String>) -> (Vec<Event>, Vec<String>) {
    let events = records
        .events
        .into_iter()
        .map(|(id, mut event)| {
            if let (Some(id), Content::Tool { output, status, .. }) = (id, &mut event.content)
                && !records.repeated.contains(&id)
            {
                *output = records.outputs.get(&id).map(|parts| parts.join("\n"));
                if let Some(recorded) = records.evidence.get(&id) {
                    *status = *recorded;
                }
            }
            event
        })
        .collect();
    (events, issues)
}

fn evidence(records: &mut Records, id: &str, status: Status) {
    let key = id.to_string();
    records
        .evidence
        .entry(key)
        .and_modify(|previous| {
            if *previous != status {
                *previous = Status::Unknown;
            }
        })
        .or_insert(status);
}

fn record(
    source: &sessions::Source,
    value: &Value,
    line: usize,
    bytes: &[u8],
    records: &mut Records,
    issues: &mut Vec<String>,
) {
    let agent = source.agent;
    let session = &source.reference;
    if let Some(project) = provider::project(agent, value) {
        let project = crate::utils::output::normalize_path(project);
        records.project = Some(project);
    }
    let provider_events = if agent == sessions::Agent::Claude
        && jsonl::text(value, "type") != value.pointer("/message/role").and_then(Value::as_str)
    {
        Vec::new()
    } else {
        provider::events(agent, value)
    };
    for item in provider_events {
        if let provider::Event::Evidence { id, outcome } = item {
            let status = match outcome {
                provider::Outcome::Success => Status::Success,
                provider::Outcome::Error => Status::Error,
                provider::Outcome::Unknown => Status::Unknown,
            };
            evidence(records, id, status);
        }
    }
    let mut contents = Vec::new();
    if let Some(message) = messages::decode(agent, value) {
        let content = Content::Message {
            role: messages::role(&message),
            text: messages::body(&message),
        };
        contents.push((None, content));
    }
    tools(agent, value, records, &mut contents, issues);
    let digest = sha2::Sha256::digest(bytes);
    let fingerprint = hex::encode(digest);
    for (index, (id, content)) in contents.into_iter().enumerate() {
        let event = Event {
            reference: format!("event:{session}:{line}:{index}:{fingerprint}"),
            session: session.clone(),
            agent,
            project: records.project.clone(),
            time: jsonl::text(value, "timestamp").map(str::to_string),
            content,
        };
        records.events.push((id, event));
    }
}

fn text_output(value: &Value) -> Option<String> {
    if let Some(text) = value.as_str() {
        let text = text.to_string();
        return Some(text);
    }
    if let Some(text) = jsonl::text(value, "text") {
        let text = text.to_string();
        return Some(text);
    }
    if let Some(content) = value.get("content") {
        return text_output(content);
    }
    let parts: Vec<_> = value
        .as_array()?
        .iter()
        .filter(|block| {
            matches!(
                jsonl::text(block, "type"),
                Some("text" | "output_text" | "input_text")
            )
        })
        .filter_map(|block| jsonl::text(block, "text"))
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n"))
}

fn call(
    block: &Value,
    id_key: &str,
    input_key: &str,
    records: &mut Records,
    contents: &mut Decoded,
    issues: &mut Vec<String>,
    agent: sessions::Agent,
) {
    let (Some(id), Some(tool)) = (jsonl::text(block, id_key), jsonl::text(block, "name")) else {
        return;
    };
    let Some(input) = block.get(input_key) else {
        return;
    };
    let input = match input.as_str() {
        Some(text) => text.to_string(),
        None => input.to_string(),
    };
    let key = id.to_string();
    if !records.calls.insert(key) {
        let repeated = id.to_string();
        records.repeated.insert(repeated);
    }
    let command = match command(agent, block, input_key) {
        Ok(command) => command,
        Err(error) => {
            let diagnostic = error.to_string();
            issues.push(diagnostic);
            None
        }
    };
    let recorded = id.to_string();
    let identity = Some(recorded);
    let content = Content::Tool {
        tool: tool.to_string(),
        input,
        output: None,
        status: Status::Unknown,
        command,
    };
    contents.push((identity, content));
}

fn command(
    agent: sessions::Agent,
    block: &Value,
    input_key: &str,
) -> Result<Option<String>, Error> {
    if agent == sessions::Agent::Agy {
        if jsonl::text(block, "name") != Some("run_command") {
            return Ok(None);
        }
        let command = agy::command(block)?;
        if command.is_none() {
            return Err(Error::Command);
        }
        return Ok(command);
    }
    let tool = jsonl::text(block, "name");
    let namespace = jsonl::text(block, "namespace");
    let key = match (agent, namespace, tool, input_key) {
        (
            sessions::Agent::Codex,
            None | Some("functions"),
            Some("exec_command" | "functions.exec_command"),
            "arguments",
        ) => Some("cmd"),
        (sessions::Agent::Pank, _, Some("shell"), _)
        | (sessions::Agent::Pi, _, Some("bash"), _)
        | (sessions::Agent::Claude, _, Some("Bash"), _)
        | (
            sessions::Agent::Codex,
            None | Some("functions"),
            Some("shell_command" | "functions.shell_command"),
            "arguments",
        ) => Some("command"),
        _ => None,
    };
    let Some(input) = block.get(input_key) else {
        return Ok(None);
    };
    let parsed;
    let input = if let Some(text) = input.as_str()
        && (key.is_some() || (agent == sessions::Agent::Codex && input_key == "arguments"))
    {
        parsed = serde_json::from_str::<Value>(text)?;
        &parsed
    } else {
        input
    };
    let command = key
        .and_then(|key| jsonl::text(input, key))
        .map(str::to_string);
    if key.is_some() && command.is_none() {
        return Err(Error::Command);
    }
    Ok(command)
}

fn result(block: &Value, id_key: &str, output_key: &str, records: &mut Records) {
    if let (Some(id), Some(output)) = (
        jsonl::text(block, id_key),
        block.get(output_key).and_then(text_output),
    ) {
        let key = id.to_string();
        let outputs = records.outputs.entry(key).or_default();
        if !outputs.contains(&output) {
            outputs.push(output);
        }
    }
}

fn blocks(message: &Value) -> impl Iterator<Item = &Value> {
    message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn agy_tools(
    value: &Value,
    records: &mut Records,
    contents: &mut Decoded,
    issues: &mut Vec<String>,
) {
    match jsonl::text(value, "type") {
        Some("PLANNER_RESPONSE") => {
            let calls = value
                .get("tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for block in calls {
                call(
                    block,
                    "id",
                    "args",
                    records,
                    contents,
                    issues,
                    sessions::Agent::Agy,
                );
            }
        }
        Some("GENERIC") => result(value, "call_id", "content", records),
        _ => (),
    }
}

fn tools(
    agent: sessions::Agent,
    value: &Value,
    records: &mut Records,
    contents: &mut Decoded,
    issues: &mut Vec<String>,
) {
    match agent {
        sessions::Agent::Agy => agy_tools(value, records, contents, issues),
        sessions::Agent::Pank => match jsonl::text(value, "type") {
            Some("tool_call") => call(
                value,
                "callId",
                "arguments",
                records,
                contents,
                issues,
                agent,
            ),
            Some("tool_result") => result(value, "callId", "content", records),
            _ => (),
        },
        sessions::Agent::Pi => {
            if jsonl::text(value, "type") != Some("message") {
                return;
            }
            let Some(message) = value.get("message") else {
                return;
            };
            match jsonl::text(message, "role") {
                Some("assistant") => {
                    for block in blocks(message)
                        .filter(|block| jsonl::text(block, "type") == Some("toolCall"))
                    {
                        call(block, "id", "arguments", records, contents, issues, agent);
                    }
                }
                Some("toolResult") => result(message, "toolCallId", "content", records),
                _ => (),
            }
        }
        sessions::Agent::Claude => {
            let Some(message) = value.get("message") else {
                return;
            };
            match (jsonl::text(value, "type"), jsonl::text(message, "role")) {
                (Some("assistant"), Some("assistant")) => {
                    for block in blocks(message)
                        .filter(|block| jsonl::text(block, "type") == Some("tool_use"))
                    {
                        call(block, "id", "input", records, contents, issues, agent);
                    }
                }
                (Some("user"), Some("user")) => {
                    for block in blocks(message)
                        .filter(|block| jsonl::text(block, "type") == Some("tool_result"))
                    {
                        result(block, "tool_use_id", "content", records);
                    }
                }
                _ => (),
            }
        }
        sessions::Agent::Codex => {
            let Some(payload) = value.get("payload") else {
                return;
            };
            match (jsonl::text(value, "type"), jsonl::text(payload, "type")) {
                (Some("response_item"), Some("function_call")) => {
                    call(
                        payload,
                        "call_id",
                        "arguments",
                        records,
                        contents,
                        issues,
                        agent,
                    );
                }
                (Some("response_item"), Some("custom_tool_call")) => {
                    call(
                        payload, "call_id", "input", records, contents, issues, agent,
                    );
                }
                (
                    Some("response_item"),
                    Some("function_call_output" | "custom_tool_call_output"),
                ) => result(payload, "call_id", "output", records),
                (Some("event_msg"), Some("exec_command_end")) => {
                    result(payload, "call_id", "aggregated_output", records);
                }
                (Some("event_msg"), Some("item_completed")) => {
                    if let Some(item) = payload.get("item") {
                        result(item, "id", "aggregated_output", records);
                    }
                }
                _ => (),
            }
        }
    }
}
