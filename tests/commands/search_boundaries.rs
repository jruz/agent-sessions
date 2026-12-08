use crate::utils::{events, fixtures};

#[test]
fn does_not_parse_namespaced_codex_tools_as_shell_commands() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(
        home,
        &[(
            ".codex/sessions/2026/03/02/boundaries.jsonl",
            include_str!("../fixtures/search/codex-boundaries.jsonl"),
        )],
    );
    let selected = events::search(home, &["--tool", "exec_command"]);
    let tool = events::one(&selected);
    assert!(events::text(tool, "input").contains("chrome-cli pages"));
    assert_eq!(events::text(tool, "output"), "MCP result");
    assert_eq!(events::search(home, &["--command", "chrome-cli"]).len(), 0);
}

#[test]
fn searches_structured_codex_output_without_treating_it_as_status_evidence() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(
        home,
        &[(
            ".codex/sessions/2026/03/02/boundaries.jsonl",
            include_str!("../fixtures/search/codex-boundaries.jsonl"),
        )],
    );
    let selected = events::search(
        home,
        &["structured result", "--in", "outputs", "--tool", "read"],
    );
    let tool = events::one(&selected);
    assert!(events::text(tool, "output").contains("structured result"));
    assert_eq!(events::text(tool, "status"), "unknown");
    assert_eq!(
        events::search(home, &["--tool", "read", "--status", "error"]).len(),
        0
    );
}

#[test]
fn ignores_tool_calls_in_result_roles_and_mismatched_provider_envelopes() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(
        home,
        &[
            (
                ".pi/agent/sessions/boundaries/demo.jsonl",
                include_str!("../fixtures/search/pi-boundaries.jsonl"),
            ),
            (
                ".claude/projects/boundaries/demo.jsonl",
                include_str!("../fixtures/search/claude-boundaries.jsonl"),
            ),
        ],
    );
    assert_eq!(events::search(home, &["--in", "tools"]).len(), 0);
    assert_eq!(events::search(home, &["--command", "chrome-cli"]).len(), 0);
}
