mod rust '.just/rust.just'
mod just '.just/just.just'
mod oxfmt '.just/oxfmt.just'
mod git '.just/git.just'
mod tools '.just/tools.just'

check:
    just just::fmt-check
    just oxfmt::fmt-check
    just rust::check

fix:
    just just::fmt-fix
    just oxfmt::fmt-fix
    just rust::fix

[positional-arguments]
agent-usage *ARGS:
    nu scripts/agent-usage.nu "$@"

[positional-arguments]
logs-read *ARGS:
    nu scripts/logs.nu read "$@"

logs-clear:
    nu scripts/logs.nu clear

setup:
    direnv allow
    just git::hooks-setup

install:
    just rust::install

test:
    just rust::test
    just nushell::test

run *ARGS='':
    just rust::run {{ ARGS }}

[positional-arguments]
release +ARGS:
    nu scripts/release.nu "$@"

mod nushell '.just/nushell.just'
