# Synthetic tool-audit trial

Run from the `agent-sessions` checkout after the reviewed CLI is installed. Use a shell with `agent-sessions` on `PATH`.

```sh
fixture_home=$(mktemp -d)
cp -R tests/fixtures/audit/. "$fixture_home/"
(cd "$fixture_home" && HOME="$fixture_home" agent-sessions tools --command chrome-cli)
(cd "$fixture_home" && HOME="$fixture_home" agent-sessions tools --command chrome-cli --project /synthetic/alpha)
```

The first command lists requests across Pi, Claude and Codex. The project filter leaves two Pi requests. Copy the `REF` from the row with outcome `error` and replace `REF` below:

```sh
(cd "$fixture_home" && HOME="$fixture_home" agent-sessions event REF)
```

The focused row shows `FLAG=fixture-secret sandbox /usr/bin/chrome-cli navigate 'https://example.invalid/?token=fixture-secret' --session fixture-session-secret`.
The next row shows `chrome-cli navigate 'https://example.invalid/?token=fixture-secret' --port 19222`.

Both rows retain the recorded shell source.

## How to interpret the audit

Scans use the standard provider roots under `HOME`. Missing roots are skipped. Scans warn and skip JSONL lines over 1 MiB.

The project is the recorded session or turn working directory. Relative `--project` paths are resolved lexically from the CLI's current directory. Unrecorded project or time metadata is shown as `unknown`.

Matching uses literal executable basenames in shell command positions. The audit inspects command substitutions, control-flow blocks, pipelines and shell groups. It also recognizes launchers such as `sandbox`, `command`, `env` with literal assignments and `bash -lc`.

The audit does not resolve variables, aliases, shell functions or commands constructed at runtime.

An outcome applies to the provider tool call rather than an individual pipeline stage. Codex tool output is never outcome evidence. Missing or contradictory evidence stays `unknown`.

`event` displays the original recorded shell source without redaction or execution. Reports expose recorded project paths. Filesystem diagnostics can expose full provider directory and transcript paths.

References include a fingerprint of the request record and its transcript coordinates. Replacing the record or moving the transcript invalidates its reference.

## Codex formats

Codex shell requests use `response_item` / `function_call` with JSON-string `arguments`.
The [tool specs] define `exec_command` with `cmd` and `shell_command` with `command`.
Other tool namespaces are not treated as shell commands.

The [response model] also defines `custom_tool_call` with opaque string `input`.
The audit tracks these call IDs but does not parse custom input as shell source.
Legacy `local_shell_call` actions are not searched.

[tool specs]: https://github.com/openai/codex/blob/rust-v0.70.0/codex-rs/core/src/tools/spec.rs
[response model]: https://github.com/openai/codex/blob/main/codex-rs/protocol/src/models.rs
