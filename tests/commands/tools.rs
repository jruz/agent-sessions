use crate::utils::binary::{stderr, stdout};
use crate::utils::fixtures::{
    ALPHA, BETA, DELTA, GAMMA, assert_invalid_record_logged, fixture, run,
};

#[test]
fn finds_requests_across_projects_with_transcript_local_outcomes() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixture(home, &[ALPHA, BETA, DELTA, GAMMA]);
    let output = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(output.status.success());
    assert_eq!(stderr(&output), "");
    let rows = stdout(&output);
    let mut attempts: Vec<_> = rows
        .lines()
        .skip(1)
        .map(|row| {
            let fields: Vec<_> = row.split('\t').collect();
            let [agent, project, _, time, outcome, _]: [&str; 6] =
                fields.try_into().expect("six columns");
            (agent, project, time, outcome)
        })
        .collect();
    attempts.sort_unstable();
    assert_eq!(
        attempts,
        [
            (
                "claude",
                "\"/synthetic/beta\"",
                "2026-01-03T03:04:05.001Z",
                "success"
            ),
            (
                "codex",
                "\"/synthetic/gamma\"",
                "2026-01-04T03:04:05Z",
                "unknown"
            ),
            (
                "codex",
                "\"/synthetic/gamma\"",
                "2026-01-04T03:04:06Z",
                "unknown"
            ),
            (
                "codex",
                "\"/synthetic/gamma\"",
                "2026-01-04T03:04:07Z",
                "success"
            ),
            (
                "pi",
                "\"/synthetic/alpha\"",
                "2026-01-02T03:04:05Z",
                "error"
            ),
            (
                "pi",
                "\"/synthetic/alpha\"",
                "2026-01-02T03:04:06Z",
                "success"
            ),
            (
                "pi",
                "\"/synthetic/delta\"",
                "2026-01-05T03:04:05Z",
                "unknown"
            ),
            (
                "pi",
                "\"/synthetic/delta\"",
                "2026-01-05T03:04:05Z",
                "unknown"
            ),
        ]
    );
    for private in [
        "fixture-secret",
        "fixture-output-secret",
        "private-session-id",
        "chrome-cli",
        "demo.jsonl",
        "shared",
    ] {
        assert!(!rows.contains(private));
    }
}

#[test]
fn finds_substitutions_and_control_flow_without_matching_literal_data() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let control = include_str!("../fixtures/audit/.pi/agent/sessions/control/demo.jsonl");
    fixture(home, &[(".pi/agent/sessions/control/demo.jsonl", control)]);
    let output = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(output.status.success());
    assert_eq!(stderr(&output), "");
    let rows = stdout(&output);
    for (time, count) in [
        ("01Z", 1),
        ("02Z", 3),
        ("03Z", 3),
        ("04Z", 1),
        ("05Z", 0),
        ("06Z", 1),
        ("07Z", 1),
    ] {
        let fields = format!("03:04:{time}\tunknown\t");
        assert_eq!(rows.matches(&fields).count(), count, "request at {time}");
    }
    let total: usize = 11;
    assert_eq!(rows.lines().count(), total);
}

#[test]
fn finds_commands_beyond_eight_nested_launchers_shells_and_substitutions() {
    let command = "chrome-cli pages; touch transcript-executed";
    let depth: usize = 12;
    let launchers = format!(
        "{}sh -c '{command}'",
        "sandbox exec command -p env A=B ".repeat(depth)
    );
    let shell_source = command.to_string();
    let shells = (0..depth).fold(shell_source, |source, _| {
        let escaped = source.replace('\'', "'\\''");
        format!("sh -c '{escaped}'")
    });
    let substitution_source = command.to_string();
    let substitutions = (0..depth).fold(substitution_source, |source, _| {
        format!("echo \"$({source})\"")
    });
    for source in [launchers, shells, substitutions] {
        let directory = tempfile::tempdir().expect("synthetic HOME");
        let home = directory.path();
        let session = serde_json::json!({"type": "session", "cwd": "/synthetic/deep"});
        let request = serde_json::json!({
            "type": "message",
            "timestamp": "2026-01-06T03:04:01Z",
            "message": {
                "role": "assistant",
                "content": [{
                    "type": "toolCall",
                    "id": "deep",
                    "name": "bash",
                    "arguments": {"command": source}
                }]
            }
        });
        let transcript = format!("{session}\n{request}\n");
        fixture(home, &[(".pi/agent/sessions/deep/demo.jsonl", &transcript)]);
        let output = run(home, &["tools", "--command", "chrome-cli"]);
        assert!(output.status.success());
        assert_eq!(stderr(&output), "");
        let rows = stdout(&output);
        assert_eq!(rows.lines().count(), 2, "command: {source}");
        assert!(rows.contains("03:04:01Z\tunknown\t"));
        assert!(!home.join("transcript-executed").exists());
    }
}

#[test]
fn reads_codex_shell_functions_but_not_opaque_tools_or_output_status() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let formats = include_str!("../fixtures/audit/.codex/sessions/2026/01/07/formats.jsonl");
    fixture(
        home,
        &[(".codex/sessions/2026/01/07/formats.jsonl", formats)],
    );
    let output = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(output.status.success());
    assert_eq!(stderr(&output), "");
    let rows = stdout(&output);
    let total: usize = 3;
    assert_eq!(rows.lines().count(), total);
    assert!(rows.contains("03:04:01Z\tunknown\t"));
    assert!(rows.contains("03:04:02Z\terror\t"));
}

#[test]
fn reads_large_records_and_continues_at_the_next_line() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let (path, records) = ALPHA;
    let size: usize = 1024 * 1024;
    let padding = "x".repeat(size);
    let record = serde_json::json!({"type": "custom", "data": padding});
    let contents = format!("{record}\n{records}{record}");
    fixture(home, &[(path, &contents)]);
    let output = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(output.status.success());
    let rows = stdout(&output);
    assert!(rows.contains("\terror\t"));
    assert!(rows.contains("\tsuccess\t"));
    assert_eq!(stderr(&output), "");
}

#[test]
fn reports_bad_paths_and_logs_bad_records_without_losing_matches() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixture(
        home,
        &[
            ALPHA,
            (".claude/projects", "not a directory"),
            (
                ".pi/agent/sessions/invalid.jsonl",
                "not JSON fixture-output-secret\n",
            ),
        ],
    );
    let output = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(output.status.success());
    let rows = stdout(&output);
    assert!(rows.contains("\terror\t"));
    let warnings = stderr(&output);
    assert!(warnings.contains(".claude/projects"));
    assert!(!warnings.contains("invalid JSON record"));
    assert_invalid_record_logged(home, "fixture-output-secret");
    assert!(!warnings.contains("fixture-output-secret"));
    assert!(!warnings.contains(".codex"));
}
