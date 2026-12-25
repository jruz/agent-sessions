use crate::utils::{binary, fixtures};

const ID: &str = "12345678-9abc-4def-8123-456789abcdef";
const MISSING: &str = "00000000-0000-0000-0000-000000000000";
const AGY: (&str, &str) = (
    ".gemini/antigravity-cli/brain/12345678-9abc-4def-8123-456789abcdef/.system_generated/logs/transcript_full.jsonl",
    include_str!("../fixtures/conversation/agy.jsonl"),
);
const PI: (&str, &str) = (
    ".pi/agent/sessions/project/2026-12-07T13-11-11-405Z_12345678-9abc-4def-8123-456789abcdef.jsonl",
    include_str!("../fixtures/conversation/pi.jsonl"),
);
const CLAUDE: (&str, &str) = (
    ".claude/projects/project/12345678-9abc-4def-8123-456789abcdef.jsonl",
    include_str!("../fixtures/conversation/claude.jsonl"),
);
const CODEX: (&str, &str) = (
    ".codex/sessions/2026/12/07/rollout-2026-12-07T13-11-11-12345678-9abc-4def-8123-456789abcdef.jsonl",
    include_str!("../fixtures/conversation/codex.jsonl"),
);

#[test]
fn displays_only_the_selected_agents_conversation() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let other = (
        ".pi/agent/sessions/other/00000000-0000-0000-0000-000000000000.jsonl",
        r#"{"type":"message","message":{"role":"user","content":"unrelated-user"}}"#,
    );
    fixtures::fixture(home, &[AGY, PI, CLAUDE, CODEX, other]);
    for agent in ["agy", "pi", "claude", "codex"] {
        let output = fixtures::run(home, &["conversation", "--agent", agent, "--session", ID]);
        let stderr = binary::stderr(&output);
        assert!(output.status.success(), "{stderr}");
        assert_eq!(stderr, "");
        let stdout = binary::stdout(&output);
        assert_eq!(
            stdout,
            "User:\nInspect the logs.\n\nAgent:\nI\u{2019}ll take a look.\n\nUser:\nJust the summary.\nNo raw logs.\n\nAgent:\nAll clear.\n"
        );
    }
}

#[test]
fn rejects_a_file_with_a_mismatched_session_header() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let transcript = PI.1.replace(ID, MISSING);
    fixtures::fixture(home, &[(PI.0, &transcript)]);
    let output = fixtures::run(home, &["conversation", "--agent", "pi", "--session", ID]);
    assert!(!output.status.success());
    let stdout = binary::stdout(&output);
    assert_eq!(stdout, "");
    let stderr = binary::stderr(&output);
    assert!(stderr.contains("does not confirm the requested session ID"));
}

#[test]
fn rejects_an_incomplete_transcript_without_printing_partial_text() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let transcript = format!("{}{{\n", PI.1);
    fixtures::fixture(home, &[(PI.0, &transcript)]);
    let output = fixtures::run(home, &["conversation", "--agent", "pi", "--session", ID]);
    assert!(!output.status.success());
    let stdout = binary::stdout(&output);
    assert_eq!(stdout, "");
    let stderr = binary::stderr(&output);
    assert!(stderr.contains("invalid JSON record"));
}

#[test]
fn rejects_a_path_instead_of_a_session_id() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let output = fixtures::run(
        home,
        &["conversation", "--agent", "pi", "--session", "../private"],
    );
    assert!(!output.status.success());
    let stdout = binary::stdout(&output);
    assert_eq!(stdout, "");
    let stderr = binary::stderr(&output);
    assert!(stderr.contains("expected a session UUID"));
}

#[test]
fn does_not_fall_back_to_another_agent_with_the_same_id() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(home, &[CLAUDE]);
    let output = fixtures::run(home, &["conversation", "--agent", "pi", "--session", ID]);
    assert!(!output.status.success());
    let stdout = binary::stdout(&output);
    assert_eq!(stdout, "");
    let stderr = binary::stderr(&output);
    assert!(stderr.contains("session not found"));
}

#[test]
fn refuses_to_choose_between_duplicate_session_files() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let duplicate = (
        ".pi/agent/sessions/other/2026-12-07T13-11-11-405Z_12345678-9abc-4def-8123-456789abcdef.jsonl",
        PI.1,
    );
    fixtures::fixture(home, &[PI, duplicate]);
    let output = fixtures::run(home, &["conversation", "--agent", "pi", "--session", ID]);
    assert!(!output.status.success());
    let stdout = binary::stdout(&output);
    assert_eq!(stdout, "");
    let stderr = binary::stderr(&output);
    assert!(stderr.contains("session ID matches more than one file"));
}

#[test]
fn reports_missing_session_without_leaking_other_transcript_contents() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(home, &[PI]);
    let output = fixtures::run(
        home,
        &["conversation", "--agent", "pi", "--session", MISSING],
    );
    assert!(!output.status.success());
    let stdout = binary::stdout(&output);
    assert_eq!(stdout, "");
    let stderr = binary::stderr(&output);
    assert!(stderr.contains("session not found"));
}
