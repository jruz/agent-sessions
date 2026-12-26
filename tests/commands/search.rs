use crate::utils::{binary, events, fixtures};

#[test]
fn finds_active_pank_tool_calls_and_pairs_results_by_call_across_interleaved_tools() {
    let directory = events::home();
    let home = directory.path();
    fixtures::fixture(home, &[events::PANK]);
    let matches = events::search(
        home,
        &[
            "--project",
            "/synthetic/pank",
            "--command",
            "cargo",
            "--status",
            "error",
        ],
    );
    let build = events::one(&matches);
    assert_eq!(events::text(build, "agent"), "pank");
    assert_eq!(events::text(build, "time"), "2026-03-02T10:00:02Z");
    assert!(events::text(build, "input").contains("cargo build"));
    assert_eq!(events::text(build, "output"), "Build failed");
    let files = events::search(
        home,
        &["--agent", "pank", "--tool", "read", "--status", "success"],
    );
    assert_eq!(events::text(events::one(&files), "output"), "Project notes");
    for hidden in ["Abandoned reply", "Unsaved request"] {
        assert_eq!(events::search(home, &[hidden]).len(), 0);
    }
    let report = fixtures::run(home, &["tools", "--command", "cargo"]);
    assert!(report.status.success());
    assert!(binary::stdout(&report).contains("pank\t\"/synthetic/pank\""));
    assert!(binary::stdout(&report).contains("\terror\t"));
}

#[test]
fn finds_agy_tool_calls_pairs_parallel_results_and_inspects_events() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let id = "66666666-6666-4666-8666-666666666666";
    let transcript = include_str!("../fixtures/search/agy.jsonl");
    let history = format!(
        r#"{{"display":"Check the Agy build","timestamp":1772532000000,"workspace":"/synthetic/agy","conversationId":"{id}"}}"#
    );
    fixtures::fixture(
        home,
        &[
            (
                &format!(
                    ".gemini/antigravity-cli/brain/{id}/.system_generated/logs/transcript_full.jsonl"
                ),
                transcript,
            ),
            (".gemini/antigravity-cli/history.jsonl", &history),
        ],
    );
    let failed = events::search(
        home,
        &[
            "--agent",
            "agy",
            "--project",
            "/synthetic/agy",
            "--command",
            "cargo",
            "--status",
            "error",
        ],
    );
    let build = events::one(&failed);
    assert_eq!(events::text(build, "tool"), "run_command");
    assert_eq!(events::text(build, "time"), "2026-03-03T10:00:01Z");
    assert!(events::text(build, "input").contains("cargo check --all-targets"));
    assert!(events::text(build, "output").contains("Agy build failed"));
    let read_ok = events::search(
        home,
        &[
            "--agent",
            "agy",
            "--tool",
            "read_file",
            "--status",
            "success",
        ],
    );
    assert!(events::text(events::one(&read_ok), "output").contains("agy-demo"));
    let canceled = events::search(
        home,
        &["--agent", "agy", "--tool", "read_file", "--status", "error"],
    );
    assert!(events::text(events::one(&canceled), "output").contains("Step was canceled"));
    let running = events::search(
        home,
        &[
            "--agent",
            "agy",
            "--command",
            "cargo",
            "--status",
            "unknown",
        ],
    );
    assert!(events::text(events::one(&running), "input").contains("cargo test"));
    let reference = events::text(build, "reference");
    let inspected = fixtures::run(home, &["event", reference, "--jsonl"]);
    let context = events::jsonl(&inspected);
    assert!(
        context
            .iter()
            .any(|row| events::text(row, "reference") == reference)
    );
    let full = fixtures::run(
        home,
        &[
            "read",
            id,
            "--agent",
            "agy",
            "--include-tools",
            "--full",
            "--jsonl",
        ],
    );
    let all = events::jsonl(&full);
    assert_eq!(all.len(), 6);
    let report = fixtures::run(home, &["tools", "--command", "cargo"]);
    assert!(report.status.success());
    let rows = binary::stdout(&report);
    assert!(rows.contains("agy\t\"/synthetic/agy\""));
    assert!(rows.contains("\terror\t"));
    assert!(rows.contains("\tunknown\t"));
}

#[test]
fn lists_all_providers_and_event_kinds_without_a_query() {
    let directory = events::home();
    let home = directory.path();
    let rows = events::search(home, &[]);
    assert_ne!(rows.len(), 0);
    assert_eq!(rows, events::search(home, &["--in", "all"]));
    for agent in ["pi", "claude", "codex"] {
        let selected = events::search(home, &["--agent", agent]);
        assert_ne!(selected.len(), 0);
        assert!(
            selected
                .iter()
                .all(|row| events::text(row, "agent") == agent)
        );
        for kind in ["message", "tool"] {
            assert!(selected.iter().any(|row| events::text(row, "kind") == kind));
        }
    }
}

#[test]
fn preserves_full_messages_and_tool_text_in_human_readable_search() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let padding = "\u{9577}".repeat(500);
    let message = format!("message-start {padding} Needle user request {padding} message-end");
    let input = format!("chrome-cli {padding} Needle input {padding} input-end");
    let output = format!("output-start {padding} Needle browser failure {padding} output-end");
    let transcript = events::PI
        .1
        .replace("Needle user request", &message)
        .replace("chrome-cli pages", &input)
        .replace("Needle browser failure", &output);
    fixtures::fixture(home, &[(events::PI.0, &transcript)]);
    for (scope, query, expected) in [
        ("conversations", "Needle user request", message.as_str()),
        ("inputs", "Needle input", input.as_str()),
        ("outputs", "Needle browser failure", output.as_str()),
    ] {
        let result = fixtures::run(home, &["search", query, "--in", scope]);
        assert!(result.status.success());
        assert!(binary::stdout(&result).contains(expected), "{scope}");
    }
    let result = fixtures::run(home, &["search"]);
    assert!(result.status.success());
    let rendered = binary::stdout(&result);
    for expected in [&message, &input, &output] {
        assert!(rendered.contains(expected));
    }
}

#[test]
fn searches_literal_case_sensitive_text_in_each_scope() {
    let directory = events::home();
    let home = directory.path();
    for (scope, query, kind, expected) in [
        ("conversations", "Needle user", "message", 1),
        ("tools", "Needle.txt", "tool", 1),
        ("inputs", "Needle.txt", "tool", 1),
        ("outputs", "Needle browser", "tool", 1),
        ("all", "Needle", "", 6),
        ("all", "needle", "", 0),
        ("all", "Needle.*", "", 0),
        ("all", "fixture-hidden-context", "", 0),
        ("inputs", "Needle browser", "", 0),
        ("outputs", "Needle.txt", "", 0),
    ] {
        let rows = events::search(home, &[query, "--in", scope]);
        assert_eq!(rows.len(), expected, "{scope}: {query}");
        if !kind.is_empty() {
            assert!(rows.iter().all(|row| events::text(row, "kind") == kind));
        }
    }
    let conversations = events::search(home, &["--in", "conversations"]);
    assert!(
        conversations
            .iter()
            .all(|row| events::text(row, "kind") == "message")
    );
    let tools = events::search(home, &["--in", "tools"]);
    assert!(tools.iter().all(|row| events::text(row, "kind") == "tool"));
}

#[test]
fn matches_recorded_tools_and_parsed_commands_not_mentions() {
    let directory = events::home();
    let home = directory.path();
    let rows = events::search(home, &["--command", "chrome-cli"]);
    assert_eq!(rows.len(), 4);
    for row in &rows {
        assert!(!events::text(row, "input").contains("echo chrome-cli"));
    }
    for (tool, count) in [
        ("bash", 3),
        ("Bash", 1),
        ("exec_command", 3),
        ("read", 6),
        ("mcp__fixture__lookup", 1),
    ] {
        let selected = events::search(home, &["--tool", tool]);
        assert_eq!(selected.len(), count, "recorded tool {tool}");
        assert!(selected.iter().all(|row| events::text(row, "tool") == tool));
    }
    assert_eq!(events::search(home, &["--tool", "READ"]).len(), 0);
    assert_eq!(events::search(home, &["--command", "chrome"]).len(), 0);
    assert!(!home.join("fixture-must-not-exist").exists());
}

#[test]
fn filters_status_for_shell_and_non_shell_tools_using_recorded_evidence() {
    let directory = events::home();
    let home = directory.path();
    for status in ["success", "error", "unknown"] {
        let rows = events::search(home, &["--status", status]);
        assert_ne!(rows.len(), 0);
        assert!(rows.iter().all(
            |row| events::text(row, "kind") == "tool" && events::text(row, "status") == status
        ));
    }
    let failed = events::search(home, &["--command", "chrome-cli", "--status", "error"]);
    assert_eq!(failed.len(), 3);
    let lookup = events::search(
        home,
        &["--tool", "mcp__fixture__lookup", "--status", "error"],
    );
    assert_eq!(lookup.len(), 1);
    let successful = events::search(home, &["--tool", "read", "--status", "success"]);
    assert_eq!(successful.len(), 1);
    let unknown = events::search(home, &["--tool", "read", "--status", "unknown"]);
    assert_eq!(unknown.len(), 5);
    for query in [
        "untimed.txt",
        "conflict.txt",
        "duplicate-one.txt",
        "duplicate-two.txt",
        "codex.txt",
    ] {
        let selected = events::search(home, &[query, "--status", "unknown"]);
        assert_eq!(selected.len(), 1, "unknown evidence for {query}");
    }
    let completed = events::search(
        home,
        &[
            "--agent",
            "codex",
            "--command",
            "printf",
            "--status",
            "success",
        ],
    );
    assert_eq!(completed.len(), 1);
    let failed_item = events::search(
        home,
        &[
            "--agent",
            "codex",
            "--command",
            "false",
            "--status",
            "error",
        ],
    );
    assert_eq!(failed_item.len(), 1);
}

#[test]
fn combines_filters_with_exact_normalized_projects_and_session_hashes() {
    let directory = events::home();
    let home = directory.path();
    let rows = events::search(home, &["--project", "/synthetic/./unified/"]);
    assert_ne!(rows.len(), 0);
    assert!(
        rows.iter()
            .all(|row| events::text(row, "project") == "/synthetic/unified")
    );
    assert_eq!(
        events::search(home, &["--project", "/synthetic/uni"]).len(),
        0
    );
    let first = rows.first().expect("Pi event");
    let session = events::text(first, "session");
    let listed = fixtures::run(home, &["list", "--all", "--agent", "pi", "--jsonl"]);
    let sessions = events::rows(&listed);
    let listed_session = events::one(&sessions);
    let short = events::text(listed_session, "id");
    let uuid = "11111111-1111-4111-8111-111111111111";
    assert!(!session.contains(uuid));
    for id in [session, short, uuid] {
        assert_eq!(rows, events::search(home, &["--session", id]));
    }
    let selected = events::search(
        home,
        &[
            "chrome-cli",
            "--in",
            "inputs",
            "--tool",
            "bash",
            "--command",
            "chrome-cli",
            "--status",
            "error",
            "--agent",
            "pi",
            "--project",
            "/synthetic/unified",
            "--session",
            session,
            "--since",
            "2026-03-01T10:00:02Z",
            "--until",
            "2026-03-01T10:00:02Z",
        ],
    );
    assert_eq!(selected.len(), 1);
    assert_eq!(events::text(events::one(&selected), "status"), "error");
    assert_eq!(
        events::search(home, &["--session", session, "--agent", "claude"]).len(),
        0
    );
}

#[test]
fn rejects_a_uuid_when_the_recorded_session_id_does_not_match() {
    let directory = events::home();
    let home = directory.path();
    let uuid = "11111111-1111-4111-8111-111111111111";
    let other = events::PI
        .1
        .replace(uuid, "99999999-9999-4999-8999-999999999999");
    fixtures::fixture(home, &[(events::PI.0, &other)]);
    let output = fixtures::run(home, &["search", "--session", uuid, "--jsonl"]);
    assert!(!output.status.success());
    assert_eq!(binary::stdout(&output), "");
    assert!(binary::stderr(&output).contains("does not confirm"));
}

#[test]
fn compares_inclusive_time_instants_with_offsets_and_excludes_missing_time() {
    let directory = events::home();
    let home = directory.path();
    let rows = events::search(
        home,
        &[
            "--since",
            "2026-03-01T11:00:02+01:00",
            "--until",
            "2026-03-01T05:00:02-05:00",
        ],
    );
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| events::text(row, "kind") == "tool"));
    let untimed = events::search(home, &["untimed.txt"]);
    assert!(
        events::one(&untimed)
            .get("time")
            .expect("nullable time")
            .is_null()
    );
    assert_eq!(
        events::search(home, &["untimed.txt", "--since", "2020-01-01T00:00:00Z"]).len(),
        0
    );
    assert_eq!(
        events::search(home, &["untimed.txt", "--until", "2030-01-01T00:00:00Z"]).len(),
        0
    );
}

#[test]
fn rejects_invalid_filters_and_reversed_time_ranges() {
    let directory = events::home();
    let home = directory.path();
    for arguments in [
        vec!["search", "--since", "yesterday"],
        vec!["search", "--until", "2026-03-01"],
        vec![
            "search",
            "--since",
            "2026-03-02T00:00:00Z",
            "--until",
            "2026-03-01T00:00:00Z",
        ],
        vec!["search", "--in", "everything"],
        vec!["search", "--status", "failed"],
        vec!["search", "--agent", "other"],
        vec!["search", "--command", "/usr/bin/chrome-cli"],
        vec!["search", "--session", "../private"],
        vec![
            "search",
            "--session",
            "11111111-1111-4111-8111-11111111111z",
        ],
    ] {
        let output = fixtures::run(home, &arguments);
        assert!(!output.status.success(), "{arguments:?}");
        assert_eq!(binary::stdout(&output), "");
        assert_ne!(binary::stderr(&output), "");
    }
}

#[test]
fn appends_private_diagnostics_in_the_selected_state_directory() {
    use std::os::unix::fs::PermissionsExt as _;
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let state = home.join("state");
    let transcript = format!("{}not JSON private-request\n", events::PI.1);
    fixtures::fixture(home, &[(events::PI.0, &transcript)]);
    for _attempt in 0..2_usize {
        let output = fixtures::command(home)
            .env("XDG_STATE_HOME", &state)
            .args(["search", "Needle user request", "--jsonl"])
            .output()
            .expect("search with a custom state directory");
        assert_eq!(binary::stderr(&output), "");
        let matches = events::jsonl(&output);
        assert_eq!(
            events::text(events::one(&matches), "text"),
            "Needle user request"
        );
    }
    let path = state.join("agent-sessions/errors.jsonl");
    let permissions = path.metadata().expect("private log").permissions();
    assert_eq!(permissions.mode() & 0o077, 0);
    let log = std::fs::read_to_string(path).expect("logged diagnostics");
    assert_eq!(log.lines().count(), 2);
    assert!(!log.contains("private-request"));
    assert!(!log.contains("Needle user request"));
    assert!(
        !home
            .join(".local/state/agent-sessions/errors.jsonl")
            .exists()
    );
}

#[test]
fn reports_a_logging_failure_without_losing_matches_or_printing_private_text() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(
        home,
        &[
            events::PI,
            (".local/state", "not a directory"),
            (
                ".pi/agent/sessions/invalid.jsonl",
                "not JSON private-request\n",
            ),
        ],
    );
    let output = fixtures::run(home, &["search", "Needle user request", "--jsonl"]);
    let matches = events::jsonl(&output);
    assert_eq!(
        events::text(events::one(&matches), "text"),
        "Needle user request"
    );
    let warning = binary::stderr(&output);
    assert!(warning.contains("cannot write error log"));
    assert!(!warning.contains("private-request"));
}

#[test]
fn logs_invalid_records_and_keeps_valid_events() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixtures::fixture(
        home,
        &[
            events::PI,
            (".claude/projects", "not a directory"),
            (
                ".pi/agent/sessions/invalid.jsonl",
                "not JSON fixture-private-diagnostic\n",
            ),
        ],
    );
    let output = fixtures::run(home, &["search", "--jsonl"]);
    let rows = events::jsonl(&output);
    assert_ne!(rows.len(), 0);
    let warnings = binary::stderr(&output);
    assert!(warnings.contains(".claude/projects"));
    assert!(!warnings.contains("invalid JSON record"));
    fixtures::assert_invalid_record_logged(home, "fixture-private-diagnostic");
    assert!(!warnings.contains("fixture-private-diagnostic"));
    assert!(!warnings.contains("ambiguous tool call or contradictory status"));
}
