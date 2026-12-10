use crate::utils::binary::{stderr, stdout};
use crate::utils::fixtures::{ALPHA, BETA, fixture, run};

#[test]
fn shows_recorded_source_for_first_failure_then_retry() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixture(home, &[ALPHA, BETA]);
    let output = run(
        home,
        &[
            "tools",
            "--command",
            "chrome-cli",
            "--project",
            "/synthetic/alpha",
        ],
    );
    assert!(output.status.success());
    assert_eq!(stderr(&output), "");
    let rows = stdout(&output);
    assert!(!rows.contains("beta"));
    let reference = rows
        .lines()
        .find(|line| line.contains("\terror\t"))
        .and_then(|line| line.rsplit('\t').next())
        .expect("failure reference");
    let shown = run(home, &["event", reference]);
    assert!(shown.status.success());
    assert_eq!(stderr(&shown), "");
    let details = stdout(&shown);
    let arguments: Vec<_> = details
        .lines()
        .skip(1)
        .filter_map(|line| line.rsplit_once('\t'))
        .map(|(_, arguments)| arguments)
        .collect();
    assert_eq!(
        arguments,
        [
            "FLAG=fixture-secret sandbox /usr/bin/chrome-cli navigate 'https://example.invalid/?token=fixture-secret' --session fixture-session-secret",
            "chrome-cli navigate 'https://example.invalid/?token=fixture-secret' --port 19222"
        ]
    );
    assert!(!details.contains("fixture-output-secret"));
    assert!(!details.contains("[redacted]"));
    assert!(!details.contains("[executable]"));
}

#[test]
fn preserves_option_values_and_arguments_after_terminator() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let contents = include_str!("../fixtures/redaction.jsonl");
    fixture(
        home,
        &[(".pi/agent/sessions/redaction/demo.jsonl", contents)],
    );
    let listing = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(listing.status.success());
    let rows = stdout(&listing);
    let reference = rows
        .lines()
        .nth(1)
        .and_then(|line| line.rsplit('\t').next())
        .expect("first attempt reference");
    let shown = run(home, &["event", reference]);
    assert!(shown.status.success());
    let details = stdout(&shown);
    let arguments: Vec<_> = details
        .lines()
        .skip(1)
        .filter_map(|line| line.rsplit_once('\t'))
        .map(|(_, arguments)| arguments)
        .collect();
    assert_eq!(
        arguments,
        [
            "chrome-cli navigate https://example.invalid --init-script '--port' --session 'fixture-session' -- --port 'fixture-port'",
            "chrome-cli navigate https://example.invalid --session '--' --timeout 5s",
            "chrome-cli navigate https://example.invalid --fixture-private --port 'fixture-port'",
        ]
    );
}

#[test]
fn preserves_dynamic_source_and_nearby_selection_without_running_commands() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let contents = include_str!("../fixtures/inspection.jsonl");
    fixture(
        home,
        &[(".pi/agent/sessions/inspection/demo.jsonl", contents)],
    );
    let listing = run(home, &["tools", "--command", "curl"]);
    assert!(listing.status.success());
    assert_eq!(stderr(&listing), "");
    let rows = stdout(&listing);
    let reference = rows
        .lines()
        .nth(4)
        .and_then(|line| line.rsplit('\t').next())
        .expect("dynamic request reference");
    let shown = run(home, &["event", reference]);
    assert!(shown.status.success());
    assert_eq!(stderr(&shown), "");
    let details = stdout(&shown);
    let sources: Vec<_> = details
        .lines()
        .skip(1)
        .filter_map(|line| line.rsplit_once('\t'))
        .map(|(_, source)| source)
        .collect();
    assert_eq!(
        sources,
        [
            "curl 'https://example.invalid/?value=fixture-value'",
            "/usr/bin/curl --header 'X-Fixture: visible value' https://example.invalid",
            "FIXTURE=literal sandbox /usr/bin/curl \"$FIXTURE\" \"$(touch fixture-must-not-exist)\" `printf fixture-backticks` $((1 + 2)) ~/fixture *.fixture {one,two} <(printf fixture-input) > fixture-output",
            "bash -lc 'curl \"$FIXTURE_URL\" --data=fixture-data'",
            "curl -- fixture-terminator",
        ]
    );
    let focused = details
        .lines()
        .find(|line| line.starts_with('>'))
        .expect("focused request");
    assert!(focused.contains(reference));
    assert!(focused.ends_with(sources.get(2).expect("dynamic source")));
    assert!(!details.contains("[redacted]"));
    assert!(!details.contains("[executable]"));
    assert!(!home.join("fixture-must-not-exist").exists());
    assert!(!home.join("fixture-output").exists());
}

#[test]
fn preserves_multiline_source_and_tabs() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    let contents = include_str!("../fixtures/multiline.jsonl");
    fixture(
        home,
        &[(".pi/agent/sessions/multiline/demo.jsonl", contents)],
    );
    let listing = run(home, &["tools", "--command", "curl"]);
    assert!(listing.status.success());
    assert_eq!(stderr(&listing), "");
    let rows = stdout(&listing);
    let reference = rows
        .lines()
        .nth(1)
        .and_then(|line| line.rsplit('\t').next())
        .expect("multiline request reference");
    let shown = run(home, &["event", reference]);
    assert!(shown.status.success());
    assert_eq!(stderr(&shown), "");
    let details = stdout(&shown);
    let source = concat!(
        "curl \\\n",
        "\t'https://example.invalid/?value=fixture-value' \\\n",
        "\t--header \"X-Fixture: $FIXTURE\""
    );
    assert!(details.contains(&format!("\t{reference}\t{source}\n")));
    assert_eq!(
        details.lines().filter(|line| line.starts_with('>')).count(),
        1
    );
}

#[test]
fn rejects_old_reference_after_same_line_request_replacement() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixture(home, &[ALPHA]);
    let listing = run(home, &["tools", "--command", "chrome-cli"]);
    let rows = stdout(&listing);
    let reference = rows
        .lines()
        .find(|line| line.contains("\terror\t"))
        .and_then(|line| line.rsplit('\t').next())
        .expect("failure reference");
    let (path, contents) = ALPHA;
    let changed = contents.replace("fixture-session-secret", "replacement-session-secret");
    fixture(home, &[(path, &changed)]);
    let stale = run(home, &["event", reference]);
    assert!(!stale.status.success());
    let warnings = stderr(&stale);
    assert!(warnings.contains("attempt reference not found"));
    let refreshed = run(home, &["tools", "--command", "chrome-cli"]);
    let rows_after = stdout(&refreshed);
    assert!(!rows_after.contains(reference));
}

#[test]
fn rejects_new_only_options_for_legacy_references() {
    let directory = tempfile::tempdir().expect("synthetic HOME");
    let home = directory.path();
    fixture(home, &[ALPHA]);
    let listing = run(home, &["tools", "--command", "chrome-cli"]);
    assert!(listing.status.success());
    let rows = stdout(&listing);
    let reference = rows
        .lines()
        .find(|line| line.contains("\terror\t"))
        .and_then(|line| line.rsplit('\t').next())
        .expect("legacy failure reference");
    for arguments in [
        vec!["event", reference, "--jsonl"],
        vec!["event", reference, "--context", "0"],
    ] {
        let output = run(home, &arguments);
        assert!(!output.status.success());
        assert_eq!(stdout(&output), "");
        assert_ne!(stderr(&output), "");
    }
}
