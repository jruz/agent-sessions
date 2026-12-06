use crate::utils::binary::{stderr, stdout};
use crate::utils::fixtures::{ALPHA, BETA, fixture, run};

#[test]
fn shows_redacted_url_first_failure_then_retry() {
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
    let shown = run(home, &["show", reference]);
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
            "chrome-cli navigate [redacted] --session [redacted]",
            "chrome-cli navigate [redacted] --port [redacted]"
        ]
    );
    assert!(!details.contains("fixture-secret"));
    assert!(!details.contains("fixture-output-secret"));
    assert!(!details.contains("fixture-session-secret"));
    assert!(!details.contains("19222"));
}

#[test]
fn keeps_option_values_and_arguments_after_terminator_private() {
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
    let shown = run(home, &["show", reference]);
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
            "chrome-cli navigate [redacted] --init-script [redacted] --session [redacted] -- [redacted] [redacted]",
            "chrome-cli navigate [redacted] --session [redacted] --timeout [redacted]",
            "chrome-cli navigate [redacted] [redacted] [redacted] [redacted]",
        ]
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
    let stale = run(home, &["show", reference]);
    assert!(!stale.status.success());
    let warnings = stderr(&stale);
    assert!(warnings.contains("attempt reference not found"));
    let refreshed = run(home, &["tools", "--command", "chrome-cli"]);
    let rows_after = stdout(&refreshed);
    assert!(!rows_after.contains(reference));
}
