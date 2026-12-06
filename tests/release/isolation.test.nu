use std/assert

const RUNNER = path self | path dirname | path join run.nu

def test-runner-ignores-inherited-git-selectors []: nothing -> nothing {
    let root = (mktemp --directory)
    let template = ($root | path join template)
    let marker = ($template | path join inherited-template-marker)
    mkdir $template
    'inert template marker' | save $marker
    let sentinel = ($root | path join sentinel)
    ^git init --quiet --initial-branch=main --template $template $sentinel
    assert ($sentinel | path join .git inherited-template-marker | path exists)
    ^git -C $sentinel config sentinel.identity untouched
    let object = ('sentinel' | ^git -C $sentinel hash-object -w --stdin | str trim)
    ^git -C $sentinel update-ref refs/tags/sentinel $object
    let git_dir = ($sentinel | path join .git)
    let config_file = ($git_dir | path join config)
    let config = (open --raw $config_file)
    let refs = (^git -C $sentinel show-ref)
    with-env {GIT_DIR: $git_dir, GIT_WORK_TREE: $sentinel, GIT_TEMPLATE_DIR: $template} {
        ^nu $RUNNER
    }
    assert equal (open --raw $config_file) $config
    assert equal (^git -C $sentinel show-ref) $refs
    rm --permanent --recursive $root
    print 'Sentinel Git config and refs unchanged; fixture repositories excluded the template marker'
}
