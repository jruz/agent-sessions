# agent-sessions

agent-sessions helps you revisit locally saved Pi, Claude Code, and Codex sessions:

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

## Search

Find text in conversations and tool inputs and outputs:

```sh
agent-sessions search 'authentication bug'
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

Read a known session UUID:

```sh
agent-sessions read SESSION-UUID
```

Recorded text may contain sensitive information. Review it before sharing.

## Help

Use `agent-sessions --help` to list commands.
Use `agent-sessions search --help` for search filters and examples.

## Licence

Licensed under the [EUPL 1.2](LICENSE).
