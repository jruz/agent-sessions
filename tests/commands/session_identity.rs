use crate::utils::{binary, events, fixtures};

const ID: &str = "12345678-9abc-4def-8123-456789abcdef";
const OTHER: &str = "00000000-0000-0000-0000-000000000000";

#[test]
fn rejects_uuid_filenames_with_different_recorded_ids_in_each_store() {
    for (agent, path, transcript) in [
        (
            "pi",
            ".pi/agent/sessions/project/12345678-9abc-4def-8123-456789abcdef.jsonl",
            include_str!("../fixtures/conversation/pi.jsonl"),
        ),
        (
            "claude",
            ".claude/projects/project/12345678-9abc-4def-8123-456789abcdef.jsonl",
            include_str!("../fixtures/conversation/claude.jsonl"),
        ),
        (
            "codex",
            ".codex/sessions/rollout-2026-12-07-12345678-9abc-4def-8123-456789abcdef.jsonl",
            include_str!("../fixtures/conversation/codex.jsonl"),
        ),
    ] {
        let directory = tempfile::tempdir().expect("synthetic HOME");
        let home = directory.path();
        let mismatched = transcript.replace(ID, OTHER);
        fixtures::fixture(home, &[(path, &mismatched)]);
        for arguments in [
            vec!["read", ID],
            vec!["read", ID, "--agent", agent, "--jsonl", "--include-tools"],
            vec!["conversation", "--session", ID],
            vec!["conversation", "--session", ID, "--agent", agent],
        ] {
            let output = fixtures::run(home, &arguments);
            assert!(!output.status.success());
            assert_eq!(binary::stdout(&output), "");
            assert!(binary::stderr(&output).contains("does not confirm the requested session ID"));
            assert!(!binary::stderr(&output).contains("Inspect the logs."));
        }
    }
}

#[test]
fn rejects_wrong_agent_opaque_reads_without_changing_search_no_match_behavior() {
    let directory = events::home();
    let home = directory.path();
    for (agent, wrong) in [("pi", "claude"), ("claude", "codex"), ("codex", "pi")] {
        let selected = events::search(home, &["--agent", agent]);
        let first = selected.first().expect("provider event");
        let session = events::text(first, "session");
        let output = fixtures::run(home, &["read", session, "--agent", wrong, "--jsonl"]);
        assert!(!output.status.success());
        assert_eq!(binary::stdout(&output), "");
        assert!(binary::stderr(&output).contains("session not found"));
        let search = fixtures::run(
            home,
            &["search", "--session", session, "--agent", wrong, "--jsonl"],
        );
        assert!(search.status.success(), "{}", binary::stderr(&search));
        assert_eq!(binary::stdout(&search), "");
    }
}
