module log {
    export def error [msg: string]: nothing -> nothing {
        print --stderr $"[(ansi red)ERROR(ansi reset)] ($msg)"
    }

    export def ok [msg: string]: nothing -> nothing {
        print --stderr $"[(ansi green)OK(ansi reset)] ($msg)"
    }
}

use log

const CONFIG_TYPES = {
    readonlyHomeDirectories: list<string>
    agerManifest: string
}

const RUNTIME_COMMANDS = {
    bun: [bun]
    node: [node pnpm]
    release: [release]
    rust: [cargo cargo-* rustc rustup rustfmt rust-analyzer sqlx]
}

const BUILT_RUNTIMES = [node rust]

def known-commands []: nothing -> list<string> {
    $RUNTIME_COMMANDS | values | flatten
}

def help-text []: nothing -> string {
    let runtimes = ($RUNTIME_COMMANDS
        | items {|runtime, commands| $"  ($runtime): ($commands | str join ', ')" }
        | str join "\n")
    [
        "Run a command inside its runtime container."
        ""
        "Usage:"
        "  sandbox <command> [...args]  run a command in its runtime container"
        "  sandbox <docker options> -- <command> [...args]  pass explicit Docker run options"
        "  sandbox build [--force]      build missing images for existing Dockerfiles, --force rebuilds all"
        "  sandbox [podman options --] release <command> [...args]  use the local release builder"
        "  sandbox --help               show this help"
        ""
        "Commands:"
        $runtimes
    ] | str join "\n"
}

def matches-pattern [pattern: string]: string -> bool {
    $in =~ $"^($pattern | str replace --all '*' '.*')$"
}

def runtimes-of [command: string]: nothing -> list<string> {
    ($RUNTIME_COMMANDS
        | transpose runtime commands
        | where ($it.commands | any {|pattern| $command | matches-pattern $pattern })
        | get runtime)
}

def is-known [command: string]: nothing -> bool {
    runtimes-of $command | is-not-empty
}

def runtime-of [command: string]: nothing -> string {
    runtimes-of $command | first
}

def unknown-command-text [command: string]: nothing -> string {
    $"sandbox: unknown command: ($command)\nknown commands: (known-commands | str join ', ')"
}

def repo-root []: nothing -> path {
    ^git rev-parse --show-toplevel | str trim
}

def dockerfile-path [root: path, name: string]: nothing -> path {
    $root | path join $"Dockerfile.($name)"
}

def image-tag [dockerfile: string, config: record]: nothing -> string {
    let key = ([$dockerfile $config.build_args]
        | to json --raw
        | hash sha256
        | str substring 0..15)
    $"sandbox-($config.name):($key)"
}

def image-exists [image: string]: nothing -> bool {
    let lookup = (^docker image ls --quiet --filter $"reference=($image)")
    $lookup | str trim | is-not-empty
}

def build-image []: record -> nothing {
    let spec = $in
    let args = ($spec.build_args
        | items {|name, value| [--build-arg $"($name)=($value)"] }
        | flatten)
    $spec.dockerfile | ^docker build --tag $spec.image ...$args -
}

def image-spec [root: path]: record -> record {
    let config = $in
    let dockerfile = (open --raw (dockerfile-path $root $config.name))
    {
        image: (image-tag $dockerfile $config)
        dockerfile: $dockerfile
        build_args: $config.build_args
    }
}

def ensure-image []: record -> nothing {
    let spec = $in
    if not (image-exists $spec.image) {
        $spec | build-image
    }
}

def image-config [root: path, runtime: string]: nothing -> record {
    match $runtime {
        node => {
            let engines = (open ($root | path join package.json) | get engines)
            {
                name: node
                build_args: {
                    NODE_VERSION: $engines.node
                    PNPM_VERSION: $engines.pnpm
                }
            }
        }
        rust => {
            let version = (open ($root | path join rust-toolchain.toml) | get toolchain.channel)
            {
                name: rust
                build_args: {RUST_VERSION: $version}
            }
        }
    }
}

def runtime-image [root: path, runtime: string]: nothing -> string {
    match $runtime {
        release if 'SANDBOX_RELEASE_IMAGE' in $env => $env.SANDBOX_RELEASE_IMAGE
        release => 'docker.io/messense/cargo-zigbuild:0.24.1'
        bun => {
            let version = (open ($root | path join package.json) | get engines.bun)
            $"oven/bun:($version)"
        }
        _ => {
            let spec = (image-config $root $runtime | image-spec $root)
            $spec | ensure-image
            $spec.image
        }
    }
}

def data-home []: nothing -> path {
    $env.XDG_DATA_HOME? | default ($env.HOME | path join .local share)
}

def cache-home []: nothing -> path {
    $env.XDG_CACHE_HOME? | default ($env.HOME | path join .cache)
}

def cargo-home []: nothing -> path {
    $env.CARGO_HOME? | default ($env.HOME | path join .cargo)
}

def pnpm-store []: nothing -> path {
    data-home | path join pnpm
}

def pnpm-cache []: nothing -> path {
    cache-home | path join pnpm
}

def cache-dirs [runtime: string]: nothing -> list<path> {
    match $runtime {
        bun | release => []
        node => [(pnpm-store) (pnpm-cache)]
        rust => [(cargo-home | path join registry) (cargo-home | path join git)]
    }
}

def cargo-target-mount []: nothing -> list<string> {
    if 'SANDBOX_CARGO_VOLUME' in $env {
        return [--volume $"($env.SANDBOX_CARGO_VOLUME):/app/target/docker:nocopy"]
    }
    if 'SANDBOX_CARGO_TARGET' not-in $env {
        return []
    }
    [--mount $"type=bind,src=($env.SANDBOX_CARGO_TARGET),dst=/app/target/docker"]
}

def runtime-env [runtime: string]: nothing -> list<string> {
    match $runtime {
        bun | release => []
        node => [
            --env $"pnpm_config_store_dir=(pnpm-store)/store"
            --env $"pnpm_config_cache_dir=(pnpm-cache)"
        ]
        rust => [
            --env $"CARGO_HOME=(cargo-home)"
            --env CARGO_TARGET_DIR=/app/target/docker
            ...(cargo-target-mount)
        ]
    }
}

def create-dirs []: list<path> -> list<path> {
    let directories = $in
    for directory in $directories {
        mkdir $directory
    }
    $directories
}

def bind-mounts [--readonly]: list<path> -> list<string> {
    let suffix = if $readonly { ",readonly" } else { "" }
    ($in
        | each {|directory|
            [--mount $"type=bind,src=($directory),dst=($directory)($suffix)"]
        }
        | flatten)
}

def readonly-home-mounts []: list<string> -> list<string> {
    ($in
        | each {|directory| $env.HOME | path join $directory }
        | where ($it | path exists)
        | bind-mounts --readonly)
}

def ager-mounts [root: path, manifest: path]: nothing -> list<string> {
    (open ($root | path join $manifest)
        | get entries
        | where ($root | path join $it | path exists)
        | each {|entry|
            [--mount $"type=bind,src=/dev/null,dst=/app/($entry),readonly"]
        }
        | flatten)
}

def config-errors []: record -> list<string> {
    let config = $in
    let unknown = ($config | columns | where $CONFIG_TYPES not-has $it)
    if ($unknown | is-not-empty) {
        return [$"sandbox.json: unsupported keys: ($unknown | str join ', ')"]
    }
    $config
        | items {|key, value|
            let actual = ($value | describe)
            let expected = ($CONFIG_TYPES | get --optional $key)
            let empty_list = ($expected == "list<string>" and $actual == "list<any>" and ($value | is-empty))
            if $actual != $expected and not $empty_list {
                [$"sandbox.json: ($key) must be ($expected), got ($actual)"]
            } else {
                []
            }
        }
        | flatten
}

def configured-mounts [root: path]: record -> list<string> {
    let config = $in
    let home = if $config has readonlyHomeDirectories {
        $config.readonlyHomeDirectories | readonly-home-mounts
    } else {
        []
    }
    let secrets = if $config has agerManifest {
        ager-mounts $root $config.agerManifest
    } else {
        []
    }
    $home | append $secrets
}

def project-config [root: path]: nothing -> record {
    let config = ($root | path join sandbox.json)
    if not ($config | path exists) {
        return {}
    }
    open $config
}

def tty-flags []: nothing -> list<string> {
    if (is-terminal --stdin) and (is-terminal --stdout) { [--tty] } else { [] }
}

def repository-mounts [root: path]: nothing -> list<string> {
    let repository = (^git rev-parse --path-format=absolute --git-common-dir | str trim)
    if ($repository | str starts-with $"($root)/") {
        return []
    }
    [$repository] | bind-mounts --readonly
}

def run-sandbox [request: record]: record -> nothing {
    let project = $in
    let root = $project.root
    let config = $project.config
    let relative = ($env.PWD | path relative-to $root)
    let runtime = (runtime-of $request.command)
    let release = $runtime == release
    let engine = if $release { 'podman' } else { 'docker' }
    let options = if $release {
        [--pull never --userns keep-id]
    } else {
        [--interactive ...(tty-flags)]
    }
    let image = (runtime-image $root $runtime)
    let caches = (cache-dirs $runtime | create-dirs)
    let command = if $release { $request.args } else { [$request.command ...$request.args] }
    let uid = (^id --user | str trim)
    let gid = (^id --group | str trim)
    (exec $engine run
        ...$options
        --rm
        --user $"($uid):($gid)"
        --read-only
        --cap-drop ALL
        --security-opt no-new-privileges
        --tmpfs /tmp:exec
        --tmpfs $env.HOME
        --env $"HOME=($env.HOME)"
        --env TMPDIR=/tmp
        --env REVISION
        --mount $"type=bind,src=($root),dst=/app"
        --workdir $"/app/($relative)"
        ...(repository-mounts $root)
        ...($caches | bind-mounts)
        ...(runtime-env $runtime)
        ...($config | configured-mounts $root)
        ...$request.docker_options
        $image
        ...$command)
}

# Build missing runtime images
def "main build" [
    --force # rebuild images even when they already exist
]: nothing -> nothing {
    let root = (repo-root)
    let runtimes = ($BUILT_RUNTIMES | where (dockerfile-path $root $it | path exists))
    if ($runtimes | is-empty) {
        log error $"sandbox: no Dockerfile found for: ($BUILT_RUNTIMES | str join ', ')"
        exit 1
    }
    for runtime in $runtimes {
        let spec = (image-config $root $runtime | image-spec $root)
        let status = if $force or not (image-exists $spec.image) {
            $spec | build-image
            "built"
        } else {
            "is up to date"
        }
        print $spec.image
        log ok $"sandbox: image ($runtime) ($status)"
    }
}

def invocation [arguments: list<string>]: nothing -> record {
    let command = ($arguments | first)
    let boundaries = ($arguments | enumerate | where item == '--')
    if (is-known $command) or ($boundaries | is-empty) {
        return {
            command: $command
            args: ($arguments | skip 1)
            docker_options: []
        }
    }
    let boundary = ($boundaries | first | get index)
    let runtime = ($arguments | skip ($boundary + 1))
    {
        command: ($runtime | first)
        args: ($runtime | skip 1)
        docker_options: ($arguments | take $boundary)
    }
}

# Run a command inside its runtime container
def --wrapped main [
    ...arguments: string # Docker options before --, followed by the runtime command and its arguments
]: nothing -> nothing {
    let request = (invocation $arguments)
    let command = $request.command
    match $command {
        "--help" | "-h" => { print (help-text) }
        _ if (is-known $command) => {
            let root = (repo-root)
            let config = (project-config $root)
            let errors = ($config | config-errors)
            if ($errors | is-not-empty) {
                for message in $errors {
                    log error $message
                }
                exit 1
            }
            {root: $root, config: $config} | run-sandbox $request
        }
        _ => {
            log error (unknown-command-text $command)
            exit 1
        }
    }
}
