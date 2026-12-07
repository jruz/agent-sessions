# agent-sessions

Read local coding-agent conversations and audit tool use across projects.

## Read a conversation

```sh
agent-sessions conversation --agent pi --session "$SESSION_UUID"
```

Choose `pi`, `claude`, or `codex`. The output contains user and assistant text in recorded order. It omits tool calls, tool results, reasoning, and non-text attachments.

Text is not redacted.

Run `just skill-sync` to copy the [agent-sessions skill](skills/agent-sessions/SKILL.md) into your local `agent-config` checkout.

## Audit tool use

```sh
agent-sessions tools --command chrome-cli
agent-sessions tools --command chrome-cli --project /path/to/project
agent-sessions show REF
```

Copy `REF` from a `tools` row. `show` marks that request with `>` and shows up to two requests before and after it for the same executable and project in that transcript. A subsequent request is not necessarily a retry.

See the [synthetic trial](tests/fixtures/audit-trial.md) to try the workflow without reading your own sessions.

## Licence

Licensed under the [EUPL 1.2](LICENSE).
