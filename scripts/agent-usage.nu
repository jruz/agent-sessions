use lib/log.nu

def subcommand [input: string]: nothing -> string {
    let args = ($input | from json)
    let source = if $args.CommandLine? != null {
        if ($args.CommandLine | str starts-with '"') {
            $args.CommandLine | from json
        } else {
            $args.CommandLine
        }
    } else if $args.cmd? != null {
        $args.cmd
    } else {
        $args.command
    }
    let commands = ($source
        | parse --regex '\bagent-sessions\s+(?<name>list|read|search|conversation|tools|event|version|--help|--version)\b'
        | each {|match| $match.name }
        | uniq)
    match ($commands | length) {
        0 => 'other'
        1 => ($commands | first)
        _ => 'multiple'
    }
}

def reason [output: any]: nothing -> string {
    match $output {
        null => 'no recorded output'
        $s if $s =~ '(?i)output exceeds' => 'output too large'
        $s if $s =~ 'session not found' => 'session not found'
        $s if $s =~ 'invalid session reference|expected a session UUID' => 'invalid session ID'
        $s if $s =~ 'unrecognized subcommand' => 'unrecognized subcommand'
        $s if $s =~ 'unexpected argument' => 'unexpected argument'
        $s if $s =~ 'a value is required|arguments were not provided' => 'missing argument'
        $s if $s =~ 'invalid value' => 'invalid value'
        _ => 'inspect event'
    }
}

def summary [calls: list<record>]: nothing -> record {
    let successes = ($calls | where status == success | length)
    let errors = ($calls | where status == error | length)
    let known = $successes + $errors
    let rate = if $known > 0 { 100 * $successes / $known | math round --precision 1 }
    {
        command: ($calls | first | get command)
        calls: ($calls | length)
        success: $successes
        errors: $errors
        unknown: (($calls | length) - $known)
        success_pct: $rate
    }
}

def main [--failures-only]: nothing -> nothing {
    log info 'Scanning recorded agent-sessions calls'
    let flags = if $failures_only { [--status error] } else { [] }
    let output = (^agent-sessions search --command agent-sessions --jsonl ...$flags)
    let calls = ($output
        | lines
        | each {|line| $line | from json }
        | insert command {|call| subcommand $call.input })
    if ($calls | is-empty) {
        print 'No matching calls.'
        return
    }
    if $failures_only {
        for call in $calls {
            let failure = {agent: $call.agent, command: $call.command, reason: (reason $call.output), reference: $call.reference}
            print ($failure | to json --raw)
        }
        return
    }
    ($calls
        | group-by command
        | values
        | each {|group| summary $group }
        | sort-by --reverse calls
        | table --index false
        | print)
}
