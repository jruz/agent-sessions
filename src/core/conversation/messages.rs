use serde_json::Value;

use crate::core::agy;
use crate::core::jsonl::text;
use crate::core::sessions::Agent;

#[derive(Clone, Copy)]
pub enum Role {
    Assistant,
    User,
}

pub struct Message<'record> {
    parts: Vec<&'record str>,
    role: Role,
}

pub fn decode(agent: Agent, record: &Value) -> Option<Message<'_>> {
    let message = match agent {
        Agent::Agy => agy_message(record),
        Agent::Pi => pi(record),
        Agent::Pank => pank(record),
        Agent::Claude => claude(record),
        Agent::Codex => codex(record),
    }?;
    (!message.parts.is_empty()).then_some(message)
}

pub fn body(message: &Message<'_>) -> String {
    message.parts.join("\n")
}

pub fn role(message: &Message<'_>) -> Role {
    message.role
}

pub fn render(message: &Message<'_>, color: bool) -> String {
    let speaker = match (&message.role, color) {
        (Role::User, false) => "User:",
        (Role::Assistant, false) => "Agent:",
        (Role::User, true) => "\x1b[36mUser:\x1b[0m",
        (Role::Assistant, true) => "\x1b[35mAgent:\x1b[0m",
    };
    let body = message.parts.join("\n");
    let length = body.len();
    let mut visible = String::with_capacity(length);
    for ch in body.chars() {
        if ch.is_control() && !matches!(ch, '\n' | '\t') {
            let escaped = ch.escape_unicode();
            visible.extend(escaped);
        } else {
            visible.push(ch);
        }
    }
    format!("{speaker}\n{visible}\n")
}

fn agy_message(record: &Value) -> Option<Message<'_>> {
    match text(record, "type")? {
        "USER_INPUT" => {
            let content = text(record, "content")?;
            let part = agy::user_request(content);
            (!part.is_empty()).then(|| Message {
                parts: vec![part],
                role: Role::User,
            })
        }
        "PLANNER_RESPONSE" => {
            let part = text(record, "content").filter(|part| !part.trim().is_empty())?;
            Some(Message {
                parts: vec![part],
                role: Role::Assistant,
            })
        }
        _ => None,
    }
}

fn pank(record: &Value) -> Option<Message<'_>> {
    if text(record, "type") != Some("message") {
        return None;
    }
    let record = record.get("provider")?;
    let role = text(record, "role")?;
    let role = speaker(role)?;
    let body = record.get("content")?;
    let kind = match role {
        Role::User => "input_text",
        Role::Assistant => "output_text",
    };
    let parts = content(body, kind);
    Some(Message { parts, role })
}

fn pi(record: &Value) -> Option<Message<'_>> {
    if text(record, "type") != Some("message") {
        return None;
    }
    let message = record.get("message")?;
    let role = text(message, "role")?;
    let role = speaker(role)?;
    let body = message.get("content")?;
    let parts = content(body, "text");
    Some(Message { parts, role })
}

fn claude(record: &Value) -> Option<Message<'_>> {
    let kind = text(record, "type")?;
    let role = speaker(kind)?;
    if ["isSidechain", "isMeta", "isCompactSummary"]
        .into_iter()
        .any(|flag| record.get(flag).and_then(Value::as_bool) == Some(true))
    {
        return None;
    }
    let message = record.get("message")?;
    if text(message, "role")? != kind || text(message, "model") == Some("<synthetic>") {
        return None;
    }
    let body = message.get("content")?;
    let parts = content(body, "text")
        .into_iter()
        .filter(|part| !claude_transcript_note(part))
        .collect();
    Some(Message { parts, role })
}

fn claude_transcript_note(part: &str) -> bool {
    [
        "<system-reminder>",
        "<local-command-caveat>",
        "<local-command-stdout>",
        "<local-command-stderr>",
        "<command-name>",
        "<bash-input>",
        "<bash-stdout>",
        "<bash-stderr>",
        "<task-notification>",
    ]
    .into_iter()
    .any(|prefix| part.trim_start().starts_with(prefix))
}

fn codex(record: &Value) -> Option<Message<'_>> {
    if text(record, "type") != Some("event_msg") {
        return None;
    }
    let payload = record.get("payload")?;
    match text(payload, "type")? {
        "user_message" => codex_legacy(payload, Role::User),
        "agent_message" => codex_legacy(payload, Role::Assistant),
        "item_completed" => {
            let item = payload.get("item")?;
            codex_item(item)
        }
        _ => None,
    }
}

fn codex_legacy(payload: &Value, role: Role) -> Option<Message<'_>> {
    let part = text(payload, "message").filter(|part| !part.trim().is_empty())?;
    Some(Message {
        parts: vec![part],
        role,
    })
}

fn codex_item(item: &Value) -> Option<Message<'_>> {
    let (role, kind) = match text(item, "type")? {
        "UserMessage" => (Role::User, "text"),
        "AgentMessage" => (Role::Assistant, "Text"),
        _ => return None,
    };
    let body = item.get("content")?;
    let parts = content(body, kind);
    Some(Message { parts, role })
}

fn speaker(value: &str) -> Option<Role> {
    match value {
        "user" => Some(Role::User),
        "assistant" => Some(Role::Assistant),
        _ => None,
    }
}

fn content<'record>(value: &'record Value, kind: &str) -> Vec<&'record str> {
    if let Some(part) = value.as_str().filter(|part| !part.trim().is_empty()) {
        return vec![part];
    }
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter(|block| text(block, "type") == Some(kind))
        .filter_map(|block| text(block, "text"))
        .filter(|part| !part.trim().is_empty())
        .collect()
}
