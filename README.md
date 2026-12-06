# agent-sessions

Search local coding-agent sessions and audit tool use across projects.

```sh
agent-sessions tools --command chrome-cli
agent-sessions tools --command chrome-cli --project /path/to/project
agent-sessions show REF
```

Copy `REF` from a `tools` row. `show` marks that request with `>` and shows up to two requests before and after it for the same executable and project in that transcript. A subsequent request is not necessarily a retry.

See the [synthetic trial](tests/fixtures/audit-trial.md) to try the workflow without reading your own sessions.

## Licence

Licensed under the [EUPL 1.2](LICENSE).
