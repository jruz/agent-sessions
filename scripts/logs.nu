use lib/log.nu

def log-path []: nothing -> path {
    let state = match $env.XDG_STATE_HOME? {
        $xdg if $xdg != null and ($xdg | str starts-with '/') => $xdg
        _ => {
            let home = $env.HOME
            if not ($home | str starts-with '/') {
                log error 'Neither XDG_STATE_HOME nor HOME is an absolute path'
                exit 1
            }
            $home | path join .local state
        }
    }
    $state | path join agent-sessions errors.jsonl
}

def main []: nothing -> string {
    help main
}

def "main read" [--raw]: nothing -> nothing {
    let file = log-path
    if not ($file | path exists) {
        print 'No errors logged.'
        return
    }
    if $raw {
        print --no-newline (open --raw $file)
        return
    }

    print (open --raw $file
        | from json --objects
        | uniq-by --count agent session line message cause
        | sort-by --reverse count
        | flatten value
        | select count agent session line message cause
        | update session { str substring 0..<8 }
        | table --index false)
}

def "main clear" []: nothing -> nothing {
    rm --force (log-path)
}
