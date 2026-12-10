use crate::utils::binary::{run, stderr, stdout};

#[test]
fn describes_audit_commands() {
    let output = run(&["--help"]);
    assert!(output.status.success());
    let help = stdout(&output);
    assert!(help.contains("agent-sessions"));
    assert!(help.contains("--help"));
    assert!(help.contains("--version"));
    assert!(help.contains("Find command usage"));
    assert!(help.contains("search"));
    assert!(help.contains("read"));
    assert!(help.contains("show"));
    assert!(help.contains("Read a conversation by session UUID, optionally filtered by agent"));
    assert!(help.contains("Read a conversation by session UUID or reference"));
    assert!(help.contains("Show version and build metadata"));
}

#[test]
fn search_help_explains_filters_and_examples() {
    let output = run(&["search", "--help"]);
    assert!(output.status.success());
    let help = stdout(&output);
    for description in [
        "Literal, case-sensitive text to find",
        "Find calls invoking this executable",
        "Filter tool calls by outcome",
        "Choose which text to search",
        "Search only this project directory",
        "Include events at or after this time",
        "agent-sessions search --command chrome-cli --status error",
        "Copy an event reference into show",
    ] {
        assert!(help.contains(description), "Missing help: {description}");
    }
}

#[test]
fn inspection_help_explains_references_and_output() {
    for (command, descriptions) in [
        (
            "show",
            [
                "Event reference copied from search",
                "Nearby events on each side",
            ],
        ),
        (
            "read",
            [
                "Session UUID or reference copied from search",
                "Include tool inputs, outputs, and outcomes",
            ],
        ),
    ] {
        let output = run(&[command, "--help"]);
        assert!(output.status.success());
        let help = stdout(&output);
        for description in descriptions {
            assert!(help.contains(description), "Missing help: {description}");
        }
        assert!(help.contains("Output JSON Lines for scripts and agents"));
    }
}

#[test]
fn no_arguments_succeeds() {
    let output = run(&[]);
    assert!(output.status.success());
    assert_eq!(stdout(&output), "");
    assert_eq!(stderr(&output), "");
}

#[test]
fn nonexistent_command_is_rejected() {
    let output = run(&["nonexistent-command"]);
    let exit_code: i32 = 2;
    assert_eq!(output.status.code(), Some(exit_code));
    assert_eq!(stdout(&output), "");
    assert!(stderr(&output).contains("unrecognized subcommand 'nonexistent-command'"));
}
