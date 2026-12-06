use std::path;

use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Agent {
    Claude,
    Codex,
    Pi,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Error,
    Success,
    Unknown,
}

pub enum Event<'record> {
    Call {
        id: &'record str,
        command: Result<Option<String>, Error>,
    },
    Evidence {
        id: &'record str,
        outcome: Outcome,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("invalid shell arguments")]
    Arguments(#[from] serde_json::Error),
}

pub fn label(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => "pi",
        Agent::Claude => "claude",
        Agent::Codex => "codex",
    }
}

pub fn root(agent: Agent) -> &'static str {
    match agent {
        Agent::Pi => ".pi/agent/sessions",
        Agent::Claude => ".claude/projects",
        Agent::Codex => ".codex/sessions",
    }
}

pub fn project(agent: Agent, record: &Value) -> Option<&path::Path> {
    let kind = text(record, "type")?;
    let cwd = match (agent, kind) {
        (Agent::Pi, "session") | (Agent::Claude, "assistant" | "user") => text(record, "cwd"),
        (Agent::Codex, "session_meta" | "turn_context") => {
            let payload = record.get("payload")?;
            text(payload, "cwd")
        }
        _ => None,
    }?;
    let cwd = path::Path::new(cwd);
    cwd.is_absolute().then_some(cwd)
}

pub fn events(agent: Agent, record: &Value) -> Vec<Event<'_>> {
    let mut events = Vec::new();
    match agent {
        Agent::Pi => pi(record, &mut events),
        Agent::Claude => claude(record, &mut events),
        Agent::Codex => codex(record, &mut events),
    }
    events
}

pub fn text<'value>(value: &'value Value, key: &str) -> Option<&'value str> {
    value.get(key)?.as_str()
}

fn boolean(value: bool) -> Outcome {
    if value {
        Outcome::Error
    } else {
        Outcome::Success
    }
}

fn exit(value: i64) -> Outcome {
    boolean(value != 0)
}

fn add_evidence<'record>(
    events: &mut Vec<Event<'record>>,
    id: &'record str,
    outcome: Option<Outcome>,
) {
    if let Some(outcome) = outcome {
        events.push(Event::Evidence { id, outcome });
    }
}

fn add_call<'record>(
    events: &mut Vec<Event<'record>>,
    id: Option<&'record str>,
    command: Option<&str>,
) {
    if let Some(id) = id {
        let command = command.map(str::to_string);
        events.push(Event::Call {
            id,
            command: Ok(command),
        });
    }
}

fn pi<'record>(record: &'record Value, events: &mut Vec<Event<'record>>) {
    let Some(message) = record
        .get("message")
        .filter(|_| text(record, "type") == Some("message"))
    else {
        return;
    };
    match text(message, "role") {
        Some("toolResult") => {
            let Some(id) = text(message, "toolCallId") else {
                return;
            };
            let flag = message.get("isError").and_then(Value::as_bool).map(boolean);
            let code = message.get("exitCode").and_then(Value::as_i64).map(exit);
            let detail = message
                .pointer("/details/exitCode")
                .and_then(Value::as_i64)
                .map(exit);
            for outcome in [flag, code, detail] {
                add_evidence(events, id, outcome);
            }
        }
        Some("assistant") => {
            for block in blocks(message) {
                if text(block, "type") == Some("toolCall") {
                    let id = text(block, "id");
                    let command = if text(block, "name") == Some("bash") {
                        block.pointer("/arguments/command").and_then(Value::as_str)
                    } else {
                        None
                    };
                    add_call(events, id, command);
                }
            }
        }
        _ => (),
    }
}

fn blocks(message: &Value) -> impl Iterator<Item = &Value> {
    message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn claude<'record>(record: &'record Value, events: &mut Vec<Event<'record>>) {
    let Some(message) = record.get("message") else {
        return;
    };
    for block in blocks(message) {
        match (text(record, "type"), text(block, "type")) {
            (Some("assistant"), Some("tool_use")) => {
                let id = text(block, "id");
                let command = if text(block, "name") == Some("Bash") {
                    block.pointer("/input/command").and_then(Value::as_str)
                } else {
                    None
                };
                add_call(events, id, command);
            }
            (Some("user"), Some("tool_result")) => {
                if let Some(id) = text(block, "tool_use_id") {
                    let outcome = match block.get("is_error") {
                        Some(value) => value.as_bool().map(boolean),
                        None => Some(Outcome::Success),
                    };
                    add_evidence(events, id, outcome);
                }
            }
            _ => (),
        }
    }
}

fn codex<'record>(record: &'record Value, events: &mut Vec<Event<'record>>) {
    if let Some(payload) = record.get("payload") {
        let kind = text(record, "type");
        codex_payload(kind, payload, events);
    }
}

fn codex_payload<'record>(
    kind: Option<&str>,
    payload: &'record Value,
    events: &mut Vec<Event<'record>>,
) {
    let id = text(payload, "call_id");
    match (kind, text(payload, "type")) {
        (Some("response_item"), Some("function_call")) => {
            if let Some(id) = id {
                let command = codex_command(payload);
                events.push(Event::Call { id, command });
            }
        }
        (
            Some("response_item"),
            Some("custom_tool_call" | "tool_search_call" | "local_shell_call" | "mcp_call"),
        ) => add_call(events, id, None),
        (Some("event_msg"), Some("exec_command_end")) => {
            if let Some(id) = id {
                let outcome = payload.get("exit_code").and_then(Value::as_i64).map(exit);
                add_evidence(events, id, outcome);
            }
        }
        (Some("event_msg"), Some("item_completed")) => {
            if let Some(item) = payload.get("item") {
                codex_item(item, events);
            }
        }
        _ => (),
    }
}

fn codex_command(payload: &Value) -> Result<Option<String>, Error> {
    let key = match (text(payload, "namespace"), text(payload, "name")) {
        (None | Some("functions"), Some("exec_command" | "functions.exec_command")) => Some("cmd"),
        (None | Some("functions"), Some("shell_command" | "functions.shell_command")) => {
            Some("command")
        }
        _ => None,
    };
    let arguments = text(payload, "arguments");
    let command = match (key, arguments) {
        (Some(key), Some(arguments)) => {
            let arguments: Value = serde_json::from_str(arguments)?;
            text(&arguments, key).map(str::to_string)
        }
        _ => None,
    };
    Ok(command)
}

fn codex_item<'record>(item: &'record Value, events: &mut Vec<Event<'record>>) {
    if text(item, "type") != Some("CommandExecution") {
        return;
    }
    let (Some(id), Some(status)) = (text(item, "id"), text(item, "status")) else {
        return;
    };
    let outcome = match status {
        "completed" => Outcome::Success,
        "failed" | "declined" => Outcome::Error,
        _ => return,
    };
    let code = item.get("exit_code").and_then(Value::as_i64).map(exit);
    events.push(Event::Evidence { id, outcome });
    add_evidence(events, id, code);
}
