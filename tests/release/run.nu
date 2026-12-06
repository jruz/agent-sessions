use release.test.nu *

# Run release workflow regressions using fixture repositories and mocked release tools.
def main []: nothing -> nothing {
    let local_vars = (^git rev-parse --local-env-vars | lines)
    hide-env --ignore-errors ...$local_vars GIT_NAMESPACE GIT_QUARANTINE_PATH GIT_CEILING_DIRECTORIES
    with-env {
        GIT_ALLOW_PROTOCOL: file
        GIT_CONFIG_NOSYSTEM: '1'
        GIT_CONFIG_GLOBAL: /dev/null
        GIT_CONFIG_COUNT: '0'
        GIT_TEMPLATE_DIR: ''
    } {
        test-bump-triggers-manual-pipeline
        test-bump-rejects-invalid-kind
        test-manifest-generate
        test-release-rebuilds-once-if-main-advances
        test-release-stops-if-main-advances-twice
        test-release-does-not-retry-unrelated-push-errors
        test-release-does-not-push-if-upload-fails
        test-release-resumes-after-push-without-rebuilding
    }
    print '8 release regression tests passed'
}
