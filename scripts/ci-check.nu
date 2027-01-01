use std/log

def main []: nothing -> nothing {
    hide-env --ignore-errors SANDBOX_CARGO_TARGET SANDBOX_CARGO_VOLUME
    let cache = ($env.CI_CARGO_CACHE | path join $env.CI_REPO cargo-target)
    log info $"($env.CI_PIPELINE_EVENT) Cargo target: ($cache)"
    if $env.CI_PIPELINE_EVENT == 'push' and $env.CI_COMMIT_BRANCH == 'main' {
        mkdir $cache target/docker
        $env.SANDBOX_CARGO_TARGET = $cache
        ^flock $cache just check test
        return
    }
    if $env.CI_PIPELINE_EVENT == 'pull_request' and ($cache | path exists) {
        ^flock --shared $cache nu scripts/ci-check.nu overlay $cache
        return
    }
    log info 'Building without a shared target'
    ^just check test
}

def 'main overlay' [cache: path]: nothing -> nothing {
    let volume = $"cargo-pr-(random uuid)"
    let upper = ($env.PWD | path join target $volume)
    mkdir target/docker $upper
    let scratch = (^docker volume create | str trim)
    let work = (^docker volume inspect --format '{{.Mountpoint}}' $scratch | str trim)
    let options = $"lowerdir=($cache),upperdir=($upper),workdir=($work)"
    ^docker volume create --opt type=overlay --opt device=overlay --opt $"o=($options)" $volume
    $env.SANDBOX_CARGO_VOLUME = $volume
    let status = try {
        ^sandbox cargo clean --package (open Cargo.toml | get package.name)
        ^just check test
        0
    } catch {|err|
        log error $err.msg
        1
    }
    ^docker volume rm $volume $scratch
    rm --recursive $upper
    exit $status
}
