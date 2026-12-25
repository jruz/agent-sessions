use std::{fs, path, process};

pub const ALPHA: (&str, &str) = (
    ".pi/agent/sessions/alpha/demo.jsonl",
    include_str!("../fixtures/audit/.pi/agent/sessions/alpha/demo.jsonl"),
);
pub const BETA: (&str, &str) = (
    ".claude/projects/beta/demo.jsonl",
    include_str!("../fixtures/audit/.claude/projects/beta/demo.jsonl"),
);
pub const DELTA: (&str, &str) = (
    ".pi/agent/sessions/delta/demo.jsonl",
    include_str!("../fixtures/audit/.pi/agent/sessions/delta/demo.jsonl"),
);
pub const GAMMA: (&str, &str) = (
    ".codex/sessions/2026/01/04/demo.jsonl",
    include_str!("../fixtures/audit/.codex/sessions/2026/01/04/demo.jsonl"),
);

pub fn fixture(home: &path::Path, files: &[(&str, &str)]) {
    for (relative, content) in files {
        let file = home.join(relative);
        let parent = file.parent().expect("fixture parent");
        fs::create_dir_all(parent).expect("create fixture directory");
        fs::write(file, content).expect("write synthetic transcript");
    }
}

pub fn assert_invalid_record_logged(home: &path::Path, private: &str) {
    let path = home.join(".local/state/agent-sessions/errors.jsonl");
    let log = fs::read_to_string(path).expect("error log");
    assert!(!log.contains(private));
    let entry: serde_json::Value = serde_json::from_str(&log).expect("one logged error");
    assert_eq!(entry.get("agent").expect("agent"), "pi");
    let line = entry.get("line").and_then(serde_json::Value::as_u64);
    assert_eq!(line, Some(1));
    assert_eq!(
        entry.get("message").expect("message"),
        "invalid JSON record"
    );
    let session = entry
        .get("session")
        .and_then(serde_json::Value::as_str)
        .expect("session");
    assert_eq!(session.len(), 64);
    let column = entry
        .get("column")
        .and_then(serde_json::Value::as_u64)
        .expect("column");
    assert!(column > 0);
    let cause = entry
        .get("cause")
        .and_then(serde_json::Value::as_str)
        .expect("parser reason");
    assert_ne!(cause, "");
}

pub fn command(home: &path::Path) -> process::Command {
    let mut command = process::Command::new(env!("CARGO_BIN_EXE_agent-sessions"));
    command
        .current_dir(home)
        .env("HOME", home)
        .env_remove("PANK_CONFIG_DIR")
        .env_remove("XDG_STATE_HOME");
    command
}

pub fn run(home: &path::Path, args: &[&str]) -> process::Output {
    command(home)
        .args(args)
        .output()
        .expect("run CLI on synthetic HOME")
}
