use crate::utils::{binary, events, fixtures};

#[test]
fn reads_only_the_saved_pank_branch_and_ignores_an_unfinished_checkpoint() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let pending = r#"{"type":"checkpoint","id":"next","parentId":"draft","state":{"history":[]}}"#;
    let transcript = format!("{}{pending}", events::PANK.1);
    fixtures::fixture(home, &[(events::PANK.0, &transcript)]);
    let id = "44444444-4444-4444-8444-444444444444";
    let read = fixtures::run(home, &["read", id, "--full", "--jsonl"]);
    let messages = events::jsonl(&read);
    let bodies: Vec<_> = messages
        .iter()
        .map(|row| events::text(row, "text"))
        .collect();
    assert_eq!(bodies, ["Check the build", "Missing dependency"]);
    let first = messages.first().expect("user request");
    let reference = events::text(first, "reference");
    let session = events::text(first, "session");
    let saved = format!("{transcript}\n");
    fixtures::fixture(home, &[(events::PANK.0, &saved)]);
    let resumed = fixtures::run(home, &["read", session, "--agent", "pank"]);
    assert!(resumed.status.success());
    assert!(binary::stdout(&resumed).contains("Unsaved request"));
    assert!(!binary::stdout(&resumed).contains("Abandoned reply"));
    let event = fixtures::run(home, &["event", reference, "--context", "0", "--jsonl"]);
    assert_eq!(events::one(&events::jsonl(&event)), first);
}

#[test]
fn reads_legacy_pank_ids_and_pairs_shell_results_without_a_timestamp() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let checkpoint = r#"{"project":"scratch","history":[
        {"role":"user","content":"Run build"},
        {"type":"function_call","call_id":"check","name":"shell","arguments":"{\"command\":\"cargo build\"}"},
        {"type":"function_call_output","call_id":"check","output":"{\"status\":1,\"stdout\":\"\",\"stderr\":\"Compilation failed\"}"},
        {"role":"assistant","content":[{"type":"output_text","text":"Needs a fix"}]}]}"#;
    for id in [
        "1797037847253990650",
        "11111111-2222-4333-8444-555555555555",
    ] {
        let path = format!(".config/pank/sessions/rust/{id}.json");
        fixtures::fixture(home, &[(&path, checkpoint)]);
        let output = fixtures::run(home, &["read", id, "--include-tools", "--full", "--jsonl"]);
        let rows = events::jsonl(&output);
        let [user, tool, reply]: &[_; 3] =
            rows.as_slice().try_into().expect("user, tool and reply");
        assert_eq!(events::text(user, "text"), "Run build");
        assert_eq!(events::text(tool, "status"), "error");
        assert!(events::text(tool, "output").contains("Compilation failed"));
        assert_eq!(events::text(reply, "text"), "Needs a fix");
        assert_eq!(
            rows,
            events::search(home, &["--session", id, "--agent", "pank"])
        );
    }
    assert_eq!(events::search(home, &["--project", "scratch"]).len(), 0);
}

#[test]
fn reads_the_search_session_hash_with_optional_paired_tools() {
    let directory = events::home();
    let home = directory.path();
    let selected = events::search(home, &["--agent", "pi"]);
    let first = selected.first().expect("Pi event");
    let session = events::text(first, "session");
    let output = fixtures::run(home, &["read", session, "--full", "--jsonl"]);
    let conversation = events::jsonl(&output);
    let expected: Vec<_> = selected
        .iter()
        .filter(|row| events::text(row, "kind") == "message")
        .collect();
    assert_eq!(conversation.iter().collect::<Vec<_>>(), expected);
    let with_tools = fixtures::run(
        home,
        &["read", session, "--include-tools", "--full", "--jsonl"],
    );
    assert_eq!(events::jsonl(&with_tools), selected);
    let tool = events::search(
        home,
        &[
            "--agent",
            "pi",
            "--command",
            "chrome-cli",
            "--status",
            "error",
        ],
    );
    let failure = events::one(&tool);
    assert_eq!(events::text(failure, "output"), "Needle browser failure");
    assert!(events::text(failure, "input").contains("chrome-cli pages"));
    let plain = fixtures::run(home, &["read", session]);
    assert!(plain.status.success());
    let text = binary::stdout(&plain);
    assert!(text.contains("Needle user request"));
    assert!(text.contains("Needle agent reply"));
    assert!(!text.contains("Needle browser failure"));
    let detailed = fixtures::run(home, &["read", session, "--include-tools"]);
    assert!(detailed.status.success());
    assert!(binary::stdout(&detailed).contains("Needle browser failure"));
}

#[test]
fn reads_large_messages_with_and_without_a_trailing_newline() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let size: usize = 2 * 1024 * 1024;
    let text = "x".repeat(size);
    let session = "77777777-7777-4777-8777-777777777777";
    let header = serde_json::json!({
        "type": "session", "id": session, "cwd": "/synthetic/large"
    });
    let message = serde_json::json!({
        "type": "message",
        "timestamp": "2026-03-03T10:00:00Z",
        "message": {"role": "user", "content": text}
    });
    for ending in ["\n", ""] {
        let transcript = format!("{header}\n{message}{ending}");
        fixtures::fixture(
            home,
            &[(
                ".pi/agent/sessions/large/77777777-7777-4777-8777-777777777777.jsonl",
                &transcript,
            )],
        );
        let output = fixtures::run(home, &["read", session, "--full", "--jsonl"]);
        assert_eq!(binary::stderr(&output), "");
        let conversation = events::jsonl(&output);
        assert_eq!(events::text(events::one(&conversation), "text"), text);
    }
}

#[test]
fn resolves_each_provider_without_crossing_sessions() {
    let directory = events::home();
    let home = directory.path();
    for agent in ["pi", "claude", "codex"] {
        let selected = events::search(home, &["--agent", agent]);
        let first = selected.first().expect("provider event");
        let session = events::text(first, "session");
        let output = fixtures::run(
            home,
            &["read", session, "--include-tools", "--full", "--jsonl"],
        );
        assert_eq!(events::jsonl(&output), selected);
    }
}

#[test]
fn shows_focused_messages_and_tools_with_chronological_context() {
    let directory = events::home();
    let home = directory.path();
    let selected = events::search(
        home,
        &[
            "--agent",
            "pi",
            "--command",
            "chrome-cli",
            "--status",
            "error",
        ],
    );
    let focus = events::one(&selected);
    let reference = events::text(focus, "reference");
    for (arguments, count) in [
        (vec!["event", reference, "--jsonl"], 5),
        (vec!["event", reference, "--context", "1", "--jsonl"], 3),
        (vec!["event", reference, "--context", "0", "--jsonl"], 1),
    ] {
        let output = fixtures::run(home, &arguments);
        let shown = events::jsonl(&output);
        assert_eq!(shown.len(), count);
        assert!(shown.contains(focus));
        assert!(shown.windows(2).all(|pair| {
            let first = pair.first().expect("first neighbor");
            let last = pair.last().expect("second neighbor");
            events::text(first, "time") <= events::text(last, "time")
        }));
        assert!(
            shown
                .iter()
                .all(|row| events::text(row, "session") == events::text(focus, "session"))
        );
    }
    let messages = events::search(home, &["Needle user request", "--in", "conversations"]);
    let message = events::one(&messages);
    let output = fixtures::run(
        home,
        &[
            "event",
            events::text(message, "reference"),
            "--context",
            "0",
            "--jsonl",
        ],
    );
    assert_eq!(events::one(&events::jsonl(&output)), message);
    let plain = fixtures::run(home, &["event", reference, "--context", "0"]);
    assert!(plain.status.success());
    let text = binary::stdout(&plain);
    assert!(text.contains("chrome-cli pages"));
    assert!(text.contains("Needle browser failure"));
}

#[test]
fn preserves_structured_and_dynamic_inputs_without_executing_them() {
    let directory = events::home();
    let home = directory.path();
    let structured = events::search(home, &["Needle.txt", "--in", "inputs"]);
    let tool = events::one(&structured);
    let input_text = events::text(tool, "input");
    let input: serde_json::Value = serde_json::from_str(input_text).expect("structured input JSON");
    let offset: u64 = 2;
    assert_eq!(
        input,
        serde_json::json!({"path":"Needle.txt", "offset":offset})
    );
    let dynamic = events::search(home, &["fixture-must-not-exist", "--in", "inputs"]);
    let dynamic_tool = events::one(&dynamic);
    let shown = fixtures::run(
        home,
        &[
            "event",
            events::text(dynamic_tool, "reference"),
            "--context",
            "0",
            "--jsonl",
        ],
    );
    assert_eq!(events::one(&events::jsonl(&shown)), dynamic_tool);
    assert!(events::text(dynamic_tool, "input").contains("$(touch fixture-must-not-exist)"));
    assert!(!home.join("fixture-must-not-exist").exists());
}

#[test]
fn keeps_references_after_append_and_rejects_replaced_events() {
    let directory = events::home();
    let home = directory.path();
    let selected = events::search(home, &["Needle user request"]);
    let focus = events::one(&selected);
    let reference = events::text(focus, "reference");
    let session = events::text(focus, "session");
    let appended = format!(
        "{}{}\n",
        events::PI.1,
        r#"{"type":"message","timestamp":"2026-03-01T10:00:10Z","message":{"role":"user","content":"appended message"}}"#
    );
    fixtures::fixture(home, &[(events::PI.0, &appended)]);
    let shown = fixtures::run(home, &["event", reference, "--context", "0", "--jsonl"]);
    assert_eq!(events::one(&events::jsonl(&shown)), focus);
    let read = fixtures::run(home, &["read", session, "--full", "--jsonl"]);
    assert!(
        events::jsonl(&read)
            .iter()
            .any(|row| events::text(row, "text") == "appended message")
    );
    let replaced = appended.replace("Needle user request", "replacement request");
    fixtures::fixture(home, &[(events::PI.0, &replaced)]);
    let stale = fixtures::run(home, &["event", reference, "--jsonl"]);
    assert!(!stale.status.success());
    assert_eq!(binary::stdout(&stale), "");
    assert_ne!(binary::stderr(&stale), "");
    let refreshed = events::search(home, &["replacement request"]);
    assert_ne!(
        events::text(events::one(&refreshed), "reference"),
        reference
    );
}

#[test]
fn preserves_terminal_controls_in_jsonl_and_escapes_human_output() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let text = "control \u{1b}[31m visible";
    let header = r#"{"type":"session","id":"77777777-7777-4777-8777-777777777777","cwd":"/synthetic/controls"}"#;
    let message = serde_json::json!({
        "type": "message",
        "timestamp": "2026-03-03T10:00:00Z",
        "message": {"role": "user", "content": text}
    });
    let transcript = format!("{header}\n{message}\n");
    fixtures::fixture(
        home,
        &[(".pi/agent/sessions/controls/demo.jsonl", &transcript)],
    );
    let selected = events::search(home, &["control"]);
    let event = events::one(&selected);
    assert_eq!(events::text(event, "text"), text);
    let session = events::text(event, "session");
    let reference = events::text(event, "reference");
    for arguments in [
        vec!["search", "control"],
        vec!["read", session],
        vec!["event", reference, "--context", "0"],
    ] {
        let output = fixtures::run(home, &arguments);
        assert!(output.status.success());
        let rendered = binary::stdout(&output);
        assert!(rendered.contains("control \\u{1b}[31m visible"));
        assert!(!rendered.contains('\u{1b}'));
    }
}

#[test]
fn rejects_invalid_or_missing_opaque_references_without_partial_output() {
    let directory = events::home();
    let home = directory.path();
    for arguments in [
        vec!["read", "../private", "--jsonl"],
        vec![
            "read",
            "0000000000000000000000000000000000000000000000000000000000000000",
            "--jsonl",
        ],
        vec!["event", "invalid-reference", "--jsonl"],
        vec!["event", "invalid-reference", "--context", "-1", "--jsonl"],
    ] {
        let output = fixtures::run(home, &arguments);
        assert!(!output.status.success());
        assert_eq!(binary::stdout(&output), "");
        assert_ne!(binary::stderr(&output), "");
    }
}

#[test]
fn rejects_removed_show_command() {
    let directory = events::home();
    let home = directory.path();
    let selected = events::search(home, &["Needle user request"]);
    let focus = events::one(&selected);
    let reference = events::text(focus, "reference");
    for arguments in [
        vec!["show", reference],
        vec!["show", reference, "--jsonl"],
        vec!["show", "--help"],
    ] {
        let output = fixtures::run(home, &arguments);
        assert!(!output.status.success());
        assert_eq!(binary::stdout(&output), "");
        assert!(binary::stderr(&output).contains("unrecognized subcommand 'show'"));
    }
}
