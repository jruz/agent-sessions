use std::io::IsTerminal as _;

use crate::core::conversation::messages::Role;
use crate::core::events::model::{self, Content, Event};
use crate::core::sessions;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    Compact,
    Full,
}

pub fn escape(text: &str) -> String {
    text.chars()
        .flat_map(|ch| {
            if ch.is_control() && !matches!(ch, '\n' | '\t') {
                ch.escape_unicode().to_string().chars().collect::<Vec<_>>()
            } else {
                vec![ch]
            }
        })
        .collect()
}

fn show_output(detail: Detail, status: model::Status) -> bool {
    detail == Detail::Full || status != model::Status::Success
}

fn json(event: &Event, detail: Detail) -> serde_json::Value {
    let specific = match &event.content {
        Content::Message { role, text } => {
            let role = match role {
                Role::User => "user",
                Role::Assistant => "agent",
            };
            if detail == Detail::Compact {
                return serde_json::json!({"role": role, "text": text});
            }
            serde_json::json!({"kind": "message", "role": role, "text": text})
        }
        Content::Tool {
            tool,
            input,
            output,
            status,
            ..
        } => {
            let name = model::status_name(*status);
            if detail == Detail::Full {
                serde_json::json!({"kind": "tool", "tool": tool, "input": input, "output": output, "status": name})
            } else if show_output(detail, *status) && output.is_some() {
                return serde_json::json!({"tool": tool, "input": input, "status": name, "output": output});
            } else {
                return serde_json::json!({"tool": tool, "input": input, "status": name});
            }
        }
    };
    let common = serde_json::json!({
        "reference": event.reference, "session": event.session, "agent": sessions::label(event.agent),
        "project": event.project.as_ref().map(|path| path.to_string_lossy()), "time": event.time,
    });
    let fields = [common, specific]
        .into_iter()
        .filter_map(|value| match value {
            serde_json::Value::Object(fields) => Some(fields),
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_)
            | serde_json::Value::Array(_) => None,
        })
        .flatten()
        .collect();
    serde_json::Value::Object(fields)
}

fn use_color() -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

pub fn render_session(events: &[Event], jsonl: bool) -> String {
    render_events(events, jsonl, Detail::Compact)
}

pub fn render(events: &[Event], jsonl: bool) -> String {
    render_events(events, jsonl, Detail::Full)
}

fn render_events(events: &[Event], jsonl: bool, detail: Detail) -> String {
    let color = use_color();
    events
        .iter()
        .map(|event| {
            if jsonl {
                return format!("{}\n", json(event, detail));
            }
            let content = render_content(&event.content, color, detail);
            match detail {
                Detail::Compact => content,
                Detail::Full => format!("{}{content}", metadata(event)),
            }
        })
        .collect()
}

fn metadata(event: &Event) -> String {
    let project = match &event.project {
        Some(project) => crate::utils::output::path_text(project),
        None => "unknown".to_string(),
    };
    let time = match &event.time {
        Some(time) => time.as_str(),
        None => "unknown",
    };
    let metadata = format!(
        "{} session={} agent={} project={project} time={time}\n",
        event.reference,
        event.session,
        sessions::label(event.agent),
    );
    escape(&metadata)
}

fn render_content(content: &Content, color: bool, detail: Detail) -> String {
    let content = match content {
        Content::Message { role, text } => {
            let speaker = match (role, color) {
                (Role::User, true) => "\x1b[36mUser:\x1b[0m",
                (Role::Assistant, true) => "\x1b[35mAgent:\x1b[0m",
                (Role::User, false) => "User:",
                (Role::Assistant, false) => "Agent:",
            };
            format!("{speaker}\n{}", escape(text))
        }
        Content::Tool {
            tool,
            input,
            output,
            status,
            ..
        } => {
            let call = format!(
                "Tool: {} [{}]\nInput:\n{}",
                escape(tool),
                model::status_name(*status),
                escape(input)
            );
            match output {
                Some(text) if show_output(detail, *status) => {
                    format!("{call}\nOutput:\n{}", escape(text))
                }
                None if detail == Detail::Full => format!("{call}\nOutput:\n(no recorded output)"),
                _ => call,
            }
        }
    };
    format!("{content}\n\n")
}
