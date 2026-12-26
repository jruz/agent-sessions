use std::path;

use serde_json::Value;

use crate::core::{agy, jsonl, sessions};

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

pub fn project(agent: sessions::Agent, record: &Value) -> Option<&path::Path> {
    let kind = jsonl::text(record, "type")?;
    let cwd = match (agent, kind) {
        (sessions::Agent::Pi, "session") | (sessions::Agent::Claude, "assistant" | "user") => {
            jsonl::text(record, "cwd")
        }
        (sessions::Agent::Agy, "agy_session") | (sessions::Agent::Pank, "pank_session") => {
            jsonl::text(record, "project")
        }
        (sessions::Agent::Codex, "session_meta" | "turn_context") => {
            let payload = record.get("payload")?;
            jsonl::text(payload, "cwd")
        }
        _ => None,
    }?;
    let cwd = path::Path::new(cwd);
    cwd.is_absolute().then_some(cwd)
}

pub fn events(agent: sessions::Agent, record: &Value) -> Vec<Event<'_>> {
    let mut events = Vec::new();
    match agent {
        sessions::Agent::Agy => agy_events(record, &mut events),
        sessions::Agent::Pi => pi(record, &mut events),
        sessions::Agent::Pank => pank(record, &mut events),
        sessions::Agent::Claude => claude(record, &mut events),
        sessions::Agent::Codex => codex(record, &mut events),
    }
    events
}

fn agy_events<'record>(record: &'record Value, events: &mut Vec<Event<'record>>) {
    match jsonl::text(record, "type") {
        Some("PLANNER_RESPONSE") => {
            let calls = record
                .get("tool_calls")
                .and_then(Value::as_array)
                .into_iter()
                .flatten();
            for block in calls {
                let Some(id) = jsonl::text(block, "id") else {
                    continue;
                };
                let command = agy::command(block).map_err(Error::Arguments);
                events.push(Event::Call { id, command });
            }
        }
        Some("GENERIC") => {
            let Some(id) = jsonl::text(record, "call_id") else {
                return;
            };
            let outcome = match record.get("exit_code").and_then(Value::as_i64) {
                Some(code) => {
                    let result = exit(code);
                    Some(result)
                }
                None => match jsonl::text(record, "status") {
                    Some("DONE") => Some(Outcome::Success),
                    Some("ERROR" | "FAILED" | "CANCELED") => Some(Outcome::Error),
                    Some("RUNNING") => Some(Outcome::Unknown),
                    _ => None,
                },
            };
            add_evidence(events, id, outcome);
        }
        _ => (),
    }
}

fn pank<'record>(record: &'record Value, events: &mut Vec<Event<'record>>) {
    let Some(id) = jsonl::text(record, "callId") else {
        return;
    };
    match jsonl::text(record, "type") {
        Some("tool_call") => {
            let command = if jsonl::text(record, "name") == Some("shell") {
                pank_command(record)
            } else {
                Ok(None)
            };
            events.push(Event::Call { id, command });
        }
        Some("tool_result") => {
            let outcome = match jsonl::text(record, "status") {
                Some("success") => Outcome::Success,
                Some("error") => Outcome::Error,
                _ => Outcome::Unknown,
            };
            events.push(Event::Evidence { id, outcome });
        }
        _ => (),
    }
}

fn pank_command(record: &Value) -> Result<Option<String>, Error> {
    let Some(arguments) = record.get("arguments") else {
        return Ok(None);
    };
    let parsed;
    let arguments = if let Some(text) = arguments.as_str() {
        parsed = serde_json::from_str::<Value>(text)?;
        &parsed
    } else {
        arguments
    };
    let command = jsonl::text(arguments, "command").map(str::to_string);
    Ok(command)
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
        .filter(|_| jsonl::text(record, "type") == Some("message"))
    else {
        return;
    };
    match jsonl::text(message, "role") {
        Some("toolResult") => {
            let Some(id) = jsonl::text(message, "toolCallId") else {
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
                if jsonl::text(block, "type") == Some("toolCall") {
                    let id = jsonl::text(block, "id");
                    let command = if jsonl::text(block, "name") == Some("bash") {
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
        match (jsonl::text(record, "type"), jsonl::text(block, "type")) {
            (Some("assistant"), Some("tool_use")) => {
                let id = jsonl::text(block, "id");
                let command = if jsonl::text(block, "name") == Some("Bash") {
                    block.pointer("/input/command").and_then(Value::as_str)
                } else {
                    None
                };
                add_call(events, id, command);
            }
            (Some("user"), Some("tool_result")) => {
                if let Some(id) = jsonl::text(block, "tool_use_id") {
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
        let kind = jsonl::text(record, "type");
        codex_payload(kind, payload, events);
    }
}

fn codex_payload<'record>(
    kind: Option<&str>,
    payload: &'record Value,
    events: &mut Vec<Event<'record>>,
) {
    let id = jsonl::text(payload, "call_id");
    match (kind, jsonl::text(payload, "type")) {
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
    let key = match (
        jsonl::text(payload, "namespace"),
        jsonl::text(payload, "name"),
    ) {
        (None | Some("functions"), Some("exec_command" | "functions.exec_command")) => Some("cmd"),
        (None | Some("functions"), Some("shell_command" | "functions.shell_command")) => {
            Some("command")
        }
        _ => None,
    };
    let arguments = jsonl::text(payload, "arguments");
    let command = match (key, arguments) {
        (Some(key), Some(arguments)) => {
            let arguments: Value = serde_json::from_str(arguments)?;
            jsonl::text(&arguments, key).map(str::to_string)
        }
        _ => None,
    };
    Ok(command)
}

fn codex_item<'record>(item: &'record Value, events: &mut Vec<Event<'record>>) {
    if jsonl::text(item, "type") != Some("CommandExecution") {
        return;
    }
    let (Some(id), Some(status)) = (jsonl::text(item, "id"), jsonl::text(item, "status")) else {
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
