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

pub fn run(home: &path::Path, args: &[&str]) -> process::Output {
    process::Command::new(env!("CARGO_BIN_EXE_agent-sessions"))
        .current_dir(home)
        .env("HOME", home)
        .args(args)
        .output()
        .expect("run CLI on synthetic HOME")
}
