use std::io::IsTerminal as _;

use crate::core::conversation::messages::Role;
use crate::core::events::model::{self, Content, Event};
use crate::core::sessions;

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

fn json(event: &Event) -> serde_json::Value {
    let common = serde_json::json!({
        "reference": event.reference, "session": event.session, "agent": sessions::label(event.agent),
        "project": event.project.as_ref().map(|path| path.to_string_lossy()), "time": event.time,
    });
    let specific = match &event.content {
        Content::Message { role, text } => {
            let role = match role {
                Role::User => "user",
                Role::Assistant => "agent",
            };
            serde_json::json!({"kind": "message", "role": role, "text": text})
        }
        Content::Tool {
            tool,
            input,
            output,
            status,
            ..
        } => {
            serde_json::json!({"kind": "tool", "tool": tool, "input": input, "output": output, "status": model::status_name(*status)})
        }
    };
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

pub fn render(events: &[Event], jsonl: bool, brief: bool, query: Option<&str>) -> String {
    let color = std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none();
    events
        .iter()
        .map(|event| render_event(event, jsonl, brief, color, query))
        .collect()
}

fn render_event(
    event: &Event,
    jsonl: bool,
    brief: bool,
    color: bool,
    query: Option<&str>,
) -> String {
    if jsonl {
        return format!("{}\n", json(event));
    }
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
    let content = match &event.content {
        Content::Message { role, text } => {
            let speaker = match (role, color) {
                (Role::User, true) => "\x1b[36mUser:\x1b[0m",
                (Role::Assistant, true) => "\x1b[35mAgent:\x1b[0m",
                (Role::User, false) => "User:",
                (Role::Assistant, false) => "Agent:",
            };
            format!("{speaker}\n{}", visible(text, brief, query))
        }
        Content::Tool {
            tool,
            input,
            output,
            status,
            ..
        } => {
            let output = output.as_deref().map(|text| visible(text, brief, query));
            let output = match output {
                Some(output) => output,
                None => "(no recorded output)".to_string(),
            };
            format!(
                "Tool: {} [{}]\nInput:\n{}\nOutput:\n{output}",
                escape(tool),
                model::status_name(*status),
                visible(input, brief, query)
            )
        }
    };
    format!("{}{content}\n\n", escape(&metadata))
}

fn visible(text: &str, brief: bool, query: Option<&str>) -> String {
    if !brief {
        return escape(text);
    }
    let offset = query.and_then(|query| text.find(query));
    let start = match offset {
        Some(offset) => text
            .char_indices()
            .take_while(|(index, _)| *index < offset)
            .count()
            .saturating_sub(40),
        None => 0,
    };
    let length = match query {
        Some(query) => 240.max(query.chars().count() + 40),
        None => 240,
    };
    let snippet = text.chars().skip(start).take(length).collect::<String>();
    escape(&snippet)
}
