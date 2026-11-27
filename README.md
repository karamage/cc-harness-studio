<div align="center">
  <img src="crates/app/assets/AppIcon.png" alt="CC Harness Code logo" width="120" height="120">

  <h1>CC Harness Code</h1>

  <p><strong>Your AI harness — AGENTS.md, skills, workflows — in one place.</strong></p>

  <p>A macOS app (Rust + gpui) to map, edit and continuously improve the harness that lets coding agents work on their own: context files, skills, subagents, commands, workflows and hooks. AI features run on your local <code>claude -p</code>.</p>

  <p><a href="README.ja.md">日本語の README</a></p>
</div>

<p align="center"><img src="docs/images/atlas.png" alt="Harness atlas" width="880"></p>

> [!NOTE]
> Independent project, not affiliated with Anthropic. Claude is a trademark of Anthropic, PBC.

## Features

- **Atlas** — scans the repository (no AI, respects `.gitignore`) and lays out context files, agents, commands, skills, workflows, hooks and MCP servers in columns, connected by `@imports`, links, name mentions and workflow calls.
- **Flow editor** — workflows are plain Markdown with a mermaid `flowchart`, so GitHub renders them and agents read them as-is. Node shapes carry meaning (`[[skill: x]]`, `((agent))`, `[(context)]`, `{decision}`, `{{loop}}`, `>human]`). Drag, connect, auto-layout; positions round-trip through `%% @layout` comments and per-node instructions through `## id · label` sections.
- **Markdown editor** — soft wrap, IME, undo/redo, list continuation, split preview that renders mermaid flowcharts as graphs, outline, findings and references per file.
- **Insights** — deterministic lint (missing/oversized context, broken refs, duplicated AGENTS.md/CLAUDE.md, weak skill descriptions, dangling workflow nodes, missing exits, no verification commands…) plus a Claude audit scoring five axes with proposals you review as diffs.
- **Self-evolving loop** — evaluate → propose → apply → re-evaluate until a target score or round limit. Auto-apply or approve per round; every round is backed up and can be rolled back. On the bundled sample, three rounds took the score from 58 to 72.
- **Generate workflows** from a one-line goal, **refine any file** with Claude, **⌘K palette**, and a **bundled sample** to try it out.

## Safety

Claude runs read-only (`--restricted`, `--tools Read,Grep,Glob`, `dontAsk`, reads/writes outside the working dirs blocked, secrets denied) and only returns JSON proposals. The app writes, and only to harness Markdown (`AGENTS.md`/`CLAUDE.md`, `SKILL.md`, `.claude/{skills,agents,commands,rules,workflows}/`, `.harness/`), after backing up the original.

## Build

```bash
scripts/bundle.sh             # target/CC Harness Code.app (~7 MB, ad-hoc signed)
cargo test --workspace
cargo run -p cc-harness-code -- <repo>
```

Requires stable Rust and Xcode command line tools. Install [Claude Code](https://claude.com/claude-code) for the AI features; everything else works without it.

## License

MIT. Bundled JetBrains Mono is under the SIL Open Font License; the single-line input is based on a gpui example (Apache-2.0, see `LICENSES/`).
