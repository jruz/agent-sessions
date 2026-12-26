use crate::utils::{binary, events, fixtures};

const ID: &str = "12345678-9abc-4def-8123-456789abcdef";
const MISSING: &str = "00000000-0000-0000-0000-000000000000";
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

fn arguments<'input>(command: &'input str, id: &'input str) -> Vec<&'input str> {
    if command == "conversation" {
        return vec![command, "--session", id];
    }
    vec![command, id]
}

#[test]
fn discovers_unique_uuids_in_each_store_without_using_uuid_version() {
    for (agent, fixture) in [("pi", PI), ("claude", CLAUDE), ("codex", CODEX)] {
        let directory = tempfile::tempdir().expect("synthetic HOME");
        let home = directory.path();
        fixtures::fixture(home, &[fixture]);
        for command in ["read", "conversation"] {
            for id in [ID.to_string(), ID.to_ascii_uppercase()] {
                let selected = arguments(command, &id);
                let output = fixtures::run(home, &selected);
                assert!(output.status.success(), "{}", binary::stderr(&output));
                assert_eq!(binary::stderr(&output), "");
                assert!(binary::stdout(&output).contains("All clear."));
            }
            let mut selected = arguments(command, ID);
            selected.extend(["--agent", agent]);
            let explicit = fixtures::run(home, &selected);
            let automatic = arguments(command, ID);
            let inferred = fixtures::run(home, &automatic);
            assert!(explicit.status.success(), "{}", binary::stderr(&explicit));
            assert_eq!(binary::stdout(&explicit), binary::stdout(&inferred));
        }
        let output = fixtures::run(home, &["read", ID, "--full", "--include-tools", "--jsonl"]);
        let decoded = events::jsonl(&output);
        assert!(
            decoded
                .iter()
                .all(|event| events::text(event, "agent") == agent)
        );
        let first = decoded.first().expect("resolved event");
        let reference = events::text(first, "session");
        let referenced = fixtures::run(
            home,
            &["read", reference, "--full", "--include-tools", "--jsonl"],
        );
        assert_eq!(events::jsonl(&referenced), decoded);
    }
}

#[test]
fn requires_an_agent_for_cross_store_duplicates_without_printing_conversations() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(home, &[PI, CLAUDE, CODEX]);
    for command in ["read", "conversation"] {
        let automatic = arguments(command, ID);
        let output = fixtures::run(home, &automatic);
        assert!(!output.status.success());
        assert_eq!(binary::stdout(&output), "");
        let error = binary::stderr(&output);
        assert!(error.contains("multiple agents"));
        assert!(error.contains("--agent"));
        assert!(!error.contains("Inspect the logs."));
        assert!(!error.contains("All clear."));
        for agent in ["pi", "claude", "codex"] {
            let mut selected = arguments(command, ID);
            selected.extend(["--agent", agent]);
            let resolved = fixtures::run(home, &selected);
            assert!(resolved.status.success(), "{}", binary::stderr(&resolved));
            assert!(binary::stdout(&resolved).contains("All clear."));
        }
    }
}

#[test]
fn reports_missing_and_invalid_ids_without_output() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(home, &[PI]);
    for command in ["read", "conversation"] {
        for (id, message) in [
            (MISSING, "session not found"),
            (
                "12345678-9abc-zdef-8123-456789abcdef",
                "expected a session UUID",
            ),
        ] {
            let selected = arguments(command, id);
            let output = fixtures::run(home, &selected);
            assert!(!output.status.success());
            assert_eq!(binary::stdout(&output), "");
            assert!(binary::stderr(&output).contains(message));
        }
        let mut selected = arguments(command, ID);
        selected.extend(["--agent", "claude"]);
        let output = fixtures::run(home, &selected);
        assert!(!output.status.success());
        assert_eq!(binary::stdout(&output), "");
        assert!(binary::stderr(&output).contains("session not found"));
    }
}

#[test]
fn preserves_opaque_session_references_and_explicit_agent_filters() {
    let directory = events::home();
    let home = directory.path();
    for agent in ["pi", "claude", "codex"] {
        let selected = events::search(home, &["--agent", agent]);
        let first = selected.first().expect("provider event");
        let session = events::text(first, "session");
        let implicit = fixtures::run(
            home,
            &["read", session, "--full", "--include-tools", "--jsonl"],
        );
        let explicit = fixtures::run(
            home,
            &[
                "read",
                session,
                "--agent",
                agent,
                "--full",
                "--include-tools",
                "--jsonl",
            ],
        );
        assert_eq!(events::jsonl(&implicit), selected);
        assert_eq!(events::jsonl(&explicit), selected);
    }
}

#[test]
fn rejects_duplicate_files_within_one_agent() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let duplicate = (
        ".pi/agent/sessions/other/12345678-9abc-4def-8123-456789abcdef.jsonl",
        PI.1,
    );
    fixtures::fixture(home, &[PI, duplicate]);
    for command in ["read", "conversation"] {
        for agent in [None, Some("pi")] {
            let mut selected = arguments(command, ID);
            if let Some(agent) = agent {
                selected.extend(["--agent", agent]);
            }
            let output = fixtures::run(home, &selected);
            assert!(!output.status.success());
            assert_eq!(binary::stdout(&output), "");
            assert!(binary::stderr(&output).contains("session ID matches more than one file"));
        }
    }
}
