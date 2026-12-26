use crate::utils::{binary, events, fixtures};

#[test]
fn lists_each_conversation_by_last_activity_across_agents_and_time_zones() {
    let directory = events::home();
    let home = directory.path();
    let undated = r#"{"type":"message","message":{"role":"user","content":"Undated request"}}"#;
    fixtures::fixture(
        home,
        &[
            events::PANK,
            (".pi/agent/sessions/undated.jsonl", undated),
            (
                ".pi/agent/sessions/empty.jsonl",
                r#"{"type":"session","cwd":"/empty"}"#,
            ),
        ],
    );
    let output = fixtures::run(home, &["list", "--all", "--jsonl"]);
    assert_eq!(binary::stderr(&output), "");
    let rows = events::rows(&output);
    let messages: Vec<_> = rows
        .iter()
        .map(|row| events::text(row, "first_message"))
        .collect();
    assert_eq!(
        messages,
        [
            "Check the build",
            "Needle user request",
            "Needle Codex request",
            "Needle Claude request",
            "Undated request"
        ]
    );
    let newest = rows.first().expect("latest conversation");
    assert_eq!(events::text(newest, "agent"), "pank");
    assert_eq!(events::text(newest, "project"), "/synthetic/pank");
    assert_eq!(events::text(newest, "time"), "2026-03-02T10:00:06Z");
    let oldest = rows.last().expect("undated conversation");
    assert!(oldest.get("time").expect("nullable time").is_null());
    let plain = fixtures::run(home, &["list", "--all", "--limit", "1"]);
    assert!(plain.status.success());
    let listing = binary::stdout(&plain);
    for value in [
        "2026-03-02",
        "pank",
        events::text(newest, "id"),
        "/synthetic/pank",
        "Check the build",
    ] {
        assert!(listing.contains(value), "missing {value}");
    }
    assert!(!listing.contains("Needle"));
    assert!(!listing.contains("Build failed"));
}

#[test]
fn opens_the_same_conversation_from_filtered_short_ids_and_full_references() {
    let directory = events::home();
    let home = directory.path();
    fixtures::fixture(home, &[events::PANK]);
    let all = fixtures::run(home, &["list", "--all", "--jsonl"]);
    let all = events::rows(&all);
    assert_eq!(all.len(), 4);
    for row in &all {
        let agent = events::text(row, "agent");
        let project = events::text(row, "project");
        let filtered = fixtures::run(
            home,
            &[
                "list",
                "--agent",
                agent,
                "--project",
                project,
                "--limit",
                "1",
                "--jsonl",
            ],
        );
        let rows = events::rows(&filtered);
        assert_eq!(events::one(&rows), row);
        let short = events::text(row, "id");
        let full = events::text(row, "session");
        assert!(!short.is_empty() && short.len() < full.len());
        for selector in [short, full] {
            let read = fixtures::run(home, &["read", selector, "--full", "--jsonl"]);
            let messages = events::jsonl(&read);
            let first = messages.first().expect("first message");
            assert_eq!(events::text(first, "session"), full);
            assert_eq!(
                events::text(first, "text"),
                events::text(row, "first_message")
            );
        }
        let other = if agent == "pi" { "pank" } else { "pi" };
        let denied = fixtures::run(home, &["read", short, "--agent", other]);
        assert!(!denied.status.success());
        assert_eq!(binary::stdout(&denied), "");
    }
}

#[test]
fn honors_the_pank_config_directory_and_rejects_mismatched_journals() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let config = home.join("alternate");
    let relative = events::PANK
        .0
        .strip_prefix(".config/pank/")
        .expect("Pank session path");
    let mut list = fixtures::command(home);
    list.env("PANK_CONFIG_DIR", &config)
        .args(["list", "--all", "--agent", "pank", "--jsonl"]);
    fixtures::fixture(home, &[events::PANK]);
    let empty = list.output().expect("no sessions in alternate config");
    assert!(empty.status.success());
    assert_eq!(binary::stdout(&empty), "");
    fixtures::fixture(&config, &[(relative, events::PANK.1)]);
    let found = list.output().expect("alternate config");
    let rows = events::rows(&found);
    assert_eq!(
        events::text(events::one(&rows), "first_message"),
        "Check the build"
    );
    for (original, replacement) in [
        ("/synthetic/pank", "/other/project"),
        (
            "44444444-4444-4444-8444-444444444444",
            "55555555-5555-4555-8555-555555555555",
        ),
    ] {
        let invalid = events::PANK.1.replace(original, replacement);
        fixtures::fixture(&config, &[(relative, &invalid)]);
        let hidden = list.output().expect("list mismatched journal");
        assert!(hidden.status.success());
        assert_eq!(binary::stdout(&hidden), "");
        assert_eq!(binary::stderr(&hidden), "");
        let log = home.join(".local/state/agent-sessions/errors.jsonl");
        let diagnostics = std::fs::read_to_string(log).expect("Pank diagnostic");
        assert!(diagnostics.contains("pank"));
        assert!(!diagnostics.contains("Check the build"));
        assert!(!diagnostics.contains(replacement));
    }
}

#[test]
fn filters_before_limiting_and_resolves_dot_from_the_working_directory() {
    let directory = events::home();
    let home = directory.path();
    let project = home.to_str().expect("temporary project path");
    let local = events::CLAUDE.1.replace("/synthetic/claude", project);
    fixtures::fixture(home, &[(events::CLAUDE.0, &local)]);
    for [flag, value] in [["--project", "."], ["--agent", "claude"]] {
        let output = fixtures::run(home, &["list", "--jsonl", "--limit", "1", flag, value]);
        let rows = events::rows(&output);
        assert_eq!(events::text(events::one(&rows), "project"), project);
    }
    let empty = fixtures::run(
        home,
        &["list", "--project", ".", "--agent", "pi", "--jsonl"],
    );
    assert!(empty.status.success());
    assert_eq!(binary::stdout(&empty), "");
    for invalid in ["-1", "two"] {
        let error = fixtures::run(home, &["list", "--limit", invalid]);
        assert!(!error.status.success());
        assert_eq!(binary::stdout(&error), "");
        assert_ne!(binary::stderr(&error), "");
    }
}

#[test]
fn defaults_to_twenty_local_conversations_and_keeps_scope_independent_of_limit() {
    let directory = events::home();
    let home = directory.path();
    let project = home.to_str().expect("temporary project path");
    for index in 1_u8..=21 {
        let path = format!(".pi/agent/sessions/local/{index}.jsonl");
        let local = events::PI
            .1
            .replace("/synthetic/unified", project)
            .replace("2026-03-01", &format!("2026-02-{index:02}"));
        fixtures::fixture(home, &[(&path, &local)]);
    }
    let recent = fixtures::run(home, &["list", "--jsonl"]);
    let recent = events::rows(&recent);
    let explicit = fixtures::run(home, &["list", "--project", ".", "--jsonl"]);
    assert_eq!(recent, events::rows(&explicit));
    assert_eq!(recent.len(), 20);
    assert!(
        recent
            .iter()
            .all(|row| events::text(row, "project") == project)
    );
    let local = fixtures::run(home, &["list", "--limit", "0", "--jsonl"]);
    let local = events::rows(&local);
    assert_eq!(local.len(), 21);
    assert!(local.starts_with(&recent));
    let global = fixtures::run(home, &["list", "--all", "--jsonl"]);
    let global = events::rows(&global);
    assert_eq!(global.len(), 20);
    assert_ne!(global, recent);
    let unlimited = fixtures::run(home, &["list", "--all", "--limit", "0", "--jsonl"]);
    let unlimited = events::rows(&unlimited);
    assert_eq!(unlimited.len(), 24);
    assert!(unlimited.starts_with(&global));
}

#[test]
fn rejects_conflicting_project_scopes() {
    let directory = events::home();
    let home = directory.path();
    let output = fixtures::run(home, &["list", "--all", "--project", "."]);
    assert!(!output.status.success());
    assert_eq!(binary::stdout(&output), "");
    let diagnostic = binary::stderr(&output);
    assert!(diagnostic.contains("--all"));
    assert!(diagnostic.contains("--project"));
}

#[test]
fn lists_and_reads_agy_sessions_with_project_from_history_and_ignores_chunks() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let id = "55555555-5555-4555-8555-555555555555";
    let transcript = include_str!("../fixtures/conversation/agy.jsonl");
    let history = format!(
        r#"{{"display":"Inspect the logs.","timestamp":1798233196977,"workspace":"/synthetic/agy","conversationId":"{id}"}}"#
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
            (
                &format!(
                    ".gemini/antigravity-cli/brain/{id}/.system_generated/logs/transcript.jsonl"
                ),
                transcript,
            ),
            (
                &format!(
                    ".gemini/antigravity-cli/brain/{id}/.system_generated/logs/chunks/transcript_full/chunk-0.jsonl"
                ),
                transcript,
            ),
            (".gemini/antigravity-cli/history.jsonl", &history),
        ],
    );
    let listed = fixtures::run(
        home,
        &[
            "list",
            "--agent",
            "agy",
            "--project",
            "/synthetic/agy",
            "--jsonl",
        ],
    );
    assert_eq!(binary::stderr(&listed), "");
    let rows = events::rows(&listed);
    let row = events::one(&rows);
    assert_eq!(events::text(row, "agent"), "agy");
    assert_eq!(events::text(row, "project"), "/synthetic/agy");
    assert_eq!(events::text(row, "time"), "2026-12-07T13:11:16Z");
    assert_eq!(events::text(row, "first_message"), "Inspect the logs.");
    let short = events::text(row, "id");
    let full = events::text(row, "session");
    for selector in [short, full, id] {
        let read = fixtures::run(
            home,
            &["read", selector, "--agent", "agy", "--full", "--jsonl"],
        );
        let messages = events::jsonl(&read);
        assert_eq!(messages.len(), 4);
        assert_eq!(
            events::text(messages.first().expect("first"), "text"),
            "Inspect the logs."
        );
        assert_eq!(
            events::text(messages.last().expect("last"), "text"),
            "All clear."
        );
    }
}
