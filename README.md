# agent-sessions

agent-sessions helps you revisit locally saved Agy, Pi, Claude Code, Codex, and Pank sessions:

- Read past conversations to resume work with context.
- Search conversations and tool calls across projects.
- Investigate tool calls and failures to find opportunities for improvement.

## Install

- Download a binary from [GitHub Releases](https://github.com/jruz/agent-sessions/releases) and place it on your `PATH`.
- Install with Homebrew on macOS or Linux:

  ```sh
  brew tap jruz/tap
  brew trust --cask jruz/tap/agent-sessions
  brew install --cask jruz/tap/agent-sessions
  ```

- Install with Nix:

  ```sh
  nix profile install github:jruz/agent-sessions
  ```

- Install with Cargo:

  ```sh
  cargo install --git https://github.com/jruz/agent-sessions.git
  ```

## Recent conversations

List the latest 20 conversations in the current directory and copy an ID into `read`:

```sh
agent-sessions list
agent-sessions read SHORT_ID
```

Use `--project PATH` for another directory or `--all` for every project.
Set `--limit 0` to remove the result limit.

```sh
agent-sessions list --project ../another-project --limit 5
agent-sessions list --all --agent pank --jsonl
agent-sessions list --all --limit 0
```

Conversations without recorded timestamps appear last.
Use the full `session` reference from JSON Lines for saved links.

## Search

Search all projects or use `--session` with any ID accepted by `read`:

```sh
agent-sessions search 'authentication bug'
agent-sessions search --session SHORT_ID --status error
```

Find command usage or failed tool calls:

```sh
agent-sessions search --command chrome-cli
agent-sessions search --status error
agent-sessions search --command chrome-cli --status error
```

## Inspect and read

Copy references from search results to inspect a match or read its conversation:

```sh
agent-sessions event 'EVENT_REF'
agent-sessions read 'SESSION_REF'
agent-sessions read 'SESSION_REF' --include-tools
```

Read a known session ID:

```sh
agent-sessions read SESSION-UUID
agent-sessions read PANK-NUMERIC-ID --agent pank
```

Pank stores sessions in `~/.config/pank/sessions` or `$PANK_CONFIG_DIR/sessions`.
Use the session UUID for JSONL journals or the original ID for older JSON files.
Search and read follow the active branch at the last saved checkpoint.

Recorded text may contain sensitive information. Review it before sharing.

## Help

Use `agent-sessions --help` to list commands.
Use `agent-sessions search --help` for search filters and examples.

## Licence

Licensed under the [EUPL 1.2](LICENSE).
