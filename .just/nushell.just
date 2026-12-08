set working-directory := '..'

test *ARGS:
    nu scripts/nushell-test.nu . {{ ARGS }}
