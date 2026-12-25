use std::{path, process};

use crate::utils::{binary, fixtures};

pub const CLAUDE: (&str, &str) = (
    ".claude/projects/unified/22222222-2222-4222-8222-222222222222.jsonl",
    include_str!("../fixtures/search/claude.jsonl"),
);
pub const CODEX: (&str, &str) = (
    ".codex/sessions/2026/03/01/33333333-3333-4333-8333-333333333333.jsonl",
    include_str!("../fixtures/search/codex.jsonl"),
);
pub const PANK: (&str, &str) = (
    ".config/pank/sessions/project-f0ae14a259822076/44444444-4444-4444-8444-444444444444.jsonl",
    include_str!("../fixtures/search/pank.jsonl"),
);
pub const PI: (&str, &str) = (
    ".pi/agent/sessions/unified/11111111-1111-4111-8111-111111111111.jsonl",
    include_str!("../fixtures/search/pi.jsonl"),
);

pub fn home() -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(home, &[PI, CLAUDE, CODEX]);
    directory
}

pub fn text<'event>(event: &'event serde_json::Value, field: &str) -> &'event str {
    event
        .get(field)
        .and_then(serde_json::Value::as_str)
        .expect("string event field")
}

pub fn rows(output: &process::Output) -> Vec<serde_json::Value> {
    assert!(output.status.success(), "{}", binary::stderr(output));
    binary::stdout(output)
        .lines()
        .map(|line| serde_json::from_str(line).expect("JSONL row"))
        .collect()
}

pub fn jsonl(output: &process::Output) -> Vec<serde_json::Value> {
    let events = rows(output);
    for event in &events {
        assert_ne!(text(event, "reference"), "");
        assert_ne!(text(event, "session"), "");
        assert!(matches!(
            text(event, "agent"),
            "agy" | "pi" | "claude" | "codex" | "pank"
        ));
        for field in ["project", "time"] {
            let value = event.get(field).expect("nullable common field");
            assert!(value.is_null() || value.is_string());
        }
        let kind = text(event, "kind");
        assert!(matches!(kind, "message" | "tool"));
        if kind == "message" {
            assert!(matches!(text(event, "role"), "user" | "agent"));
            text(event, "text");
        } else {
            text(event, "tool");
            text(event, "input");
            let value = event.get("output").expect("nullable tool output");
            assert!(value.is_null() || value.is_string());
            assert!(matches!(
                text(event, "status"),
                "success" | "error" | "unknown"
            ));
        }
    }
    events
}

pub fn search(home: &path::Path, filters: &[&str]) -> Vec<serde_json::Value> {
    let filters = filters.iter().copied();
    let arguments: Vec<_> = ["search", "--jsonl"].into_iter().chain(filters).collect();
    let output = fixtures::run(home, &arguments);
    jsonl(&output)
}

pub fn one(events: &[serde_json::Value]) -> &serde_json::Value {
    assert_eq!(events.len(), 1);
    events.first().expect("one event")
}
