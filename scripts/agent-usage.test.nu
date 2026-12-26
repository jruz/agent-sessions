use std/assert

const REPORT = path self agent-usage.nu

def report [calls: list<record>, --failures-only]: nothing -> string {
    let root = (mktemp --directory | path expand)
    let binary = ($root | path join agent-sessions)
    let flags = if $failures_only { [--failures-only] } else { [] }
    let stub = [
        $'#!($nu.current-exe)'
        'use std/assert'
        'def main [action: string, --command: string, --jsonl, --status: string] {'
        '    assert equal $action search'
        '    assert equal $command agent-sessions'
        '    assert $jsonl'
        '    for call in ($env.CALLS | from json) {'
        '        if $status == null or $call.status == $status { print ($call | to json --raw) }'
        '    }'
        '}'
    ]
    $stub | str join (char newline) | save $binary
    ^chmod 700 $binary
    let result = with-env {PATH: [$root], CALLS: ($calls | to json --raw)} {
        ^$nu.current-exe $REPORT ...$flags | complete
    }
    rm --recursive $root
    assert equal $result.exit_code 0 $result.stderr
    $result.stdout | ansi strip | str trim
}

def test-usage-counts-unknown-calls-without-skewing-success-rate []: nothing -> nothing {
    let output = report [
        {input: '{"command":"agent-sessions list"}', status: success}
        {input: '{"cmd":"agent-sessions list --all"}', status: error}
        {input: '{"CommandLine":"\"agent-sessions list --limit 3\""}', status: unknown}
    ]
    let row = ($output | lines | where $it =~ 'list' | first)
    assert ($row =~ 'list\D+3\D+1\D+1\D+1\D+50\b') $output
}

def test-usage-failures-preserve-references-without-private-text []: nothing -> nothing {
    let output = report [
        {agent: pi, input: '{"command":"agent-sessions list"}', status: success, reference: passed}
        {agent: pank, input: '{"command":"agent-sessions search private"}', status: error, output: 'invalid session reference: secret', reference: failed}
    ] --failures-only
    assert equal ($output | from json) {agent: pank, command: search, reason: 'invalid session ID', reference: failed}
}

def test-usage-handles-no-calls []: nothing -> nothing {
    assert equal (report []) 'No matching calls.'
}
