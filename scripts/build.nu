use lib/log.nu
use lib/targets.nu [TARGETS]

const BUILD_IMAGE = 'docker.io/messense/cargo-zigbuild:0.24.1'
const DIST_DIR = 'target/dist'


def select-targets [target: string]: nothing -> list<record> {
    $TARGETS | where $target == all or $"($it.arch)-($it.os)" == $target
}


def build-command [build: record]: nothing -> string {
    let triples = $build.targets | each {|target| $"($target.arch)-($target.os)" }
    let build_targets = $triples | each {|triple| $"--target ($triple)" } | str join ' '
    let copies = $build.targets | each {|target|
        let source = $"/build-cache/($target.arch)-($target.os)/($build.profile)/($build.name)"
        let destination = $"($DIST_DIR)/($build.name)-($target.os)-($target.arch)"
        $"install --mode=755 ($source) ($destination)"
    }
    [
        'set -euo pipefail'
        $"mkdir --parents ($DIST_DIR)"
        'exec 9>/build-cache/build.lock'
        'flock 9'
        $"cargo zigbuild --locked --profile ($build.profile) ($build_targets)"
        ...$copies
    ] | str join (char newline)
}


def toolchain-recipe []: nothing -> string {
    let targets = $TARGETS | each {|target| $"($target.arch)-($target.os)" } | str join ','
    [
        $"FROM ($BUILD_IMAGE)"
        'ARG TOOLCHAIN'
        'ENV RUSTUP_HOME=/opt/rustup RUSTUP_TOOLCHAIN=$TOOLCHAIN'
        $'RUN rustup toolchain install "$TOOLCHAIN" --profile minimal --no-self-update --target ($targets)'
    ] | str join (char newline)
}


def prepare-image [image: string, toolchain: string]: string -> nothing {
    let recipe = $in
    let existing = ^podman images --quiet $image
    if ($existing | str trim | is-not-empty) {
        return
    }
    log info $"preparing ($image)"
    let lock = $env.HOME | path join '.release-toolchain.lock'
    let prepare = '
        podman image exists "$1" && exit 0
        status=$?
        if [ "$status" != 1 ]; then exit "$status"; fi
        exec podman build --pull=missing --file - --tag "$1" --build-arg "TOOLCHAIN=$2"
    '
    $recipe | ^flock $lock sh -c $prepare prepare-image $image $toolchain
}


def run-build [build: record]: nothing -> nothing {
    log info $"building ($build.name) for ($build.targets | length) targets with profile ($build.profile)"
    let cache_prefix = $"($build.name)-release"
    let image_key = $BUILD_IMAGE | hash sha256 | str substring 0..11
    let target_volume = $"($cache_prefix)-target-($build.toolchain)-($image_key)"
    let recipe = toolchain-recipe
    let key = $recipe | hash sha256 | str substring 0..15
    let image = $"localhost/release-rust:($build.toolchain)-($key)"
    $recipe | prepare-image $image $build.toolchain
    $env.SANDBOX_RELEASE_IMAGE = $image
    (^sandbox
        --volume $"($cache_prefix)-registry:/usr/local/cargo/registry:nocopy"
        --volume $"($cache_prefix)-git:/usr/local/cargo/git:nocopy"
        --volume $"($target_volume):/build-cache:nocopy"
        --env CARGO_TARGET_DIR=/build-cache
        --env XDG_CACHE_HOME=/build-cache/cache
        -- release
        bash -c (build-command $build))
}


# Cross-compile binaries in a container
def main [
    target: string # target triple such as x86_64-unknown-linux-musl, or all
    profile: string # cargo profile such as release or fast
]: nothing -> nothing {
    let build = {
        name: (open Cargo.toml | get package.name)
        toolchain: (open rust-toolchain.toml | get toolchain.channel)
        profile: $profile
        targets: (select-targets $target)
    }
    if ($build.targets | is-empty) {
        let expected = $TARGETS
            | each {|item| $"($item.arch)-($item.os)" }
            | prepend all
            | str join ', '
        log error $"unknown target: ($target)\nexpected: ($expected)"
        exit 1
    }
    run-build $build
    for target in $build.targets {
        log ok $"($DIST_DIR)/($build.name)-($target.os)-($target.arch)"
    }
}
