# MCP Sync walkthrough

These seven definitions are fixtures. The URLs use example domains and the commands are fictional. Use this directory with the checker, without starting any of the servers.

From the repository root, install the CLI with stable Rust. No desktop or Node build is needed.

```sh
cargo install --locked --path crates/hc-mcp
hc-mcp examples/mcp-drift
```

| Status | Servers | What to do |
|---|---|---|
| Aligned | `design`, `issues` | All three definitions match after conversion. |
| Missing | `api-docs`, `search`, `tickets` | Choose the clients that should receive a copy. |
| Conflict | `metrics` | Review the two argument lists. Choose the intended behavior in the source files. |
| Review | `warehouse` | Configure environment variables separately in each client. |

## Try a reversible change

Run this on a scratch copy. Inspect the first preview before using the write command. The second comparison shows three aligned servers.

```sh
project="$(mktemp -d)"
cp -R examples/mcp-drift/. "$project"
hc-mcp "$project" --to codex --server api-docs
hc-mcp "$project" --to codex --server api-docs --write
hc-mcp "$project"
```

To undo, open the same scratch directory in Studio and choose **Snapshots → Restore Snapshot**. Restoration replaces the complete affected files, including later edits. Save later work elsewhere first. Snapshot backups live under the local application data directory, or under `HC_SNAPSHOT_DIR` if set.

## Use in your repository

Install directly from GitHub with `cargo install --locked --git https://github.com/karamage/cc-harness-studio.git hc-mcp`. The source build of Studio also exposes the same options with `cc-harness-studio mcp`.

- Run `hc-mcp` in your project root or pass a directory. It reads only the selected project files. It does not discover parent directories or calculate effective user settings.
- `--clients claude,codex` compares a pair. The default compares all three. Scope controls both comparison and eligibility for additions.
- `--check --json` produces a report with names, presence and issue types. A valid check exits 0 for agreement (including an empty project), 2 for drift or entries needing review, and 1 for a read or parse failure.
- `--to gemini --server api-docs --server search` selects two additions to a single target, if missing there. The CLI previews by default. Each invocation reads current files. Use `--write` only after checking the project and commands. Studio additionally checks the original preview revision on apply.

## Supported project settings

| Client | File | Server map | HTTP field |
|---|---|---|---|
| [Claude Code](https://code.claude.com/docs/en/mcp) | `.mcp.json` | `mcpServers` | `type: "http"` with `url` |
| [Codex](https://developers.openai.com/codex/config-reference/) | `.codex/config.toml` | `mcp_servers` | `url` |
| [Gemini CLI](https://geminicli.com/docs/tools/mcp-server/) | `.gemini/settings.json` | `mcpServers` | `httpUrl` |

Portable stdio entries have a command and optional ordered string arguments. Missing arguments compare equal to an empty array. HTTP URLs compare literally. Client approval, project trust and actual connectivity are outside the comparison.

MCP Sync only adds missing definitions. It leaves existing entries intact. It skips client-specific options, SSE, environment settings, headers, credential-like arguments, URL queries and fragments. The checks are conservative heuristics. **Inspect every proposed command, argument and URL** before sharing or applying. A client may run the command when it loads your project. Avoid embedding credentials anywhere, including positional arguments and paths.

Use plain JSON and standard TOML tables. Files must be regular UTF-8 files up to 2 MiB each. Use letters, digits, underscores and hyphens for portable server names. Inline TOML maps that prevent appending a new section need manual conversion. A failed validation stops the preview. Each file is replaced separately, so use the saved snapshot if a disk failure interrupts a multi-file change.
