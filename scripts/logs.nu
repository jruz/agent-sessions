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

def "main read" []: nothing -> string {
    let file = log-path
    if ($file | path exists) {
        open --raw $file
    } else {
        'No errors logged.'
    }
}

def "main clear" []: nothing -> nothing {
    rm --force (log-path)
}
