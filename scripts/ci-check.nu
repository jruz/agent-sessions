# Run Woodpecker checks with a persistent target directory for main pushes
def main []: nothing -> nothing {
    hide-env --ignore-errors SANDBOX_CARGO_TARGET
    if $env.CI_PIPELINE_EVENT != 'push' or $env.CI_COMMIT_BRANCH != 'main' {
        ^just check test
        return
    }

    let cache = ($env.HOME | path join .cache woodpecker $env.CI_REPO_ID cargo-target)
    mkdir $cache target/docker
    $env.SANDBOX_CARGO_TARGET = $cache
    ^flock $cache just check test
}
