<h1 align="center">
  <a href="https://karamage.github.io/cc-harness-studio/">
    <img src="docs/images/eyecatch.png" alt="CC Harness Studio" width="1200">
  </a>
</h1>

<div align="center">
  <p><strong>Map agent instructions, connect skills, and test guardrails locally.</strong></p>
  <p>
    <a href="https://github.com/karamage/cc-harness-studio/releases/latest"><img src="docs/images/download.svg" alt="Get for macOS" width="148"></a>
    <a href="https://karamage.github.io/cc-harness-studio/#playground"><img src="docs/images/simulator.svg" alt="Try simulator" width="132"></a>
  </p>
  <p>
    <a href="https://karamage.github.io/cc-harness-studio/">Website</a> &nbsp;·&nbsp;
    <a href="https://karamage.github.io/cc-harness-studio/#studio">Studio tour</a> &nbsp;·&nbsp;
    <a href="README.ja.md">日本語</a>
  </p>
  <p>
    <a href="https://github.com/karamage/cc-harness-studio/actions/workflows/ci.yml"><img src="https://github.com/karamage/cc-harness-studio/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
    <img src="https://img.shields.io/badge/macOS-13%2B-154BFF?logo=apple&logoColor=white" alt="macOS 13+">
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-154BFF.svg" alt="MIT License"></a>
  </p>
</div>

## 🌟 Overview

**CC Harness Studio** reads `AGENTS.md`, `CLAUDE.md`, skills, hooks and MCP settings into one graph. Select a file to see which instructions would load and how many tokens they would use.

Try the [browser simulator](https://karamage.github.io/cc-harness-studio/#playground) with `0001.sql`. Switch the hook off and back on to see how a written rule and a `PreToolUse` hook handle the same edit.

Set a retry limit for a workflow or restrict the tools a subagent can use. Run Studio as a native macOS app, a local web server or a CLI in CI. All three use the same Rust engine (`hc-core`).

> [!NOTE]
> This is an independent project, not affiliated with, endorsed by, or sponsored by Anthropic. Claude is a trademark of Anthropic, PBC.

## 🆚 How it differs

| | CC Harness Studio | Hand-editing `.md` & `.json` | Cloud agent builders (Dify / LangGraph Cloud) |
|---|---|---|---|
| Source of truth | Git-native standard files (`AGENTS.md`, `.claude/**`, `.harness/**`) | Git-native files, scattered across folders | Vendor database / proprietary YAML |
| Wiring & overview | Interactive 5-lane Topology Canvas with drag-to-wire & live diagnostics | Mental model only; broken `@import` and orphan skills go unnoticed | Visual graph, but disconnected from Claude Code / Codex repos |
| Natural-language rules vs Hooks | **Soft-to-Hard Compiler** + sandboxed **Hook Testbench** (`exit 0` vs `exit 2`) | Easy to ship broken hooks (e.g. unset `$CLAUDE_FILE_PATHS`) | No Claude Code lifecycle hook simulation |
| Context window visibility | **Context Stack Simulator** + Token Budget Waterfall per target file | Guessing what loads and how many tokens it costs | Prompt templates only |
| Safe editing | **Scoped Harness Sandbox** + multi-file Hunk Diff + 1-click snapshot rollback | Direct writes, easy to break JSON/shell syntax | Remote save |

<sub>The other columns describe typical workflows; individual setups differ.</sub>

## 📋 Table of Contents

- [🌟 Overview](#-overview)
- [🆚 How it differs](#-how-it-differs)
- [✨ Features](#-features)
  - [1. Harness Editor and AI panel](#1-harness-editor-and-ai-panel)
  - [2. System Topology Canvas](#2-system-topology-canvas)
  - [3. Autonomous Loop & Workflow Studio](#3-autonomous-loop--workflow-studio)
  - [4. Context & Bundle Workbench](#4-context--bundle-workbench)
  - [5. Guardrails & Hook Pipeline](#5-guardrails--hook-pipeline)
  - [6. Execution Lab & Diagnostics](#6-execution-lab--diagnostics)
  - [7. Multi-File Diff, Snapshots & Hybrid Runtime](#7-multi-file-diff-snapshots--hybrid-runtime)
  - [8. Spec Studio — a live editor for meta-lang specifications](#8-spec-studio--a-live-editor-for-meta-lang-specifications)
  - [9. Prose Studio — a logic checker for the Markdown specs you already write](#9-prose-studio--a-logic-checker-for-the-markdown-specs-you-already-write)
  - [10. MCP Sync](#10-mcp-sync)
  - [11. Harness Doctor IDE — 7-area, 43-rule static readiness check](#11-harness-doctor-ide--7-area-43-rule-static-readiness-check)
  - [12. PR Review Diagnosis — turn repeated review comments into checks](#12-pr-review-diagnosis--turn-repeated-review-comments-into-checks)
- [🚀 Installation](#-installation)
- [📖 Usage](#-usage)
  - [Studio workflow](#studio-workflow)
  - [Diagnose recent PR reviews](#diagnose-recent-pr-reviews)
  - [Headless CLI (CI & scripting)](#headless-cli-ci--scripting)
  - [Supported harness assets](#supported-harness-assets)
  - [Built-in loop templates](#built-in-loop-templates)
  - [Diagnostics severity](#diagnostics-severity)
- [🏗 How it works](#-how-it-works)
- [🔒 Security](#-security)
- [🛠 Development](#-development)
- [🤝 Contributing](#-contributing)
- [📄 License](#-license)
- [🙏 Acknowledgments](#-acknowledgments)

## ✨ Features

### 1. Harness Editor and AI panel
- **File-first editing**: instructions, rules, skills, subagents, commands, hooks, MCP, workflows and specs are listed by role and open in tabs. `⌘P` finds files, `⌘⇧P` runs commands, and `⌘⇧F` searches and replaces across the harness.
- **Feedback while you type**: completes references to `@path`, skills, commands and MCP servers, and opens the target with `F12` or `⌘click`. Broken links and frontmatter mistakes show inline, along with the change in token count.
- **Ask AI (`⌘L` / `⌘K`)**: request a change in chat, or rewrite only the selected lines. Suggestions arrive as a diff in the editor, and you accept or reject each one. The AI is read-only, and no file changes until you apply. Requires a logged-in `claude` CLI.
- **Refactor (`⌘.`)**: move instructions to a skill, subagent, path rule or hook, and update references along with them.
- **Try skill triggers**: edit a `description` and compare which requests choose that skill before and after the change.
- **Review, then write**: `⌘S` shows the diff, and `⌘S` again (or `⌘↵`) applies it. You can undo from the notification. Drafts, tabs and chats survive a restart.

<p align="center">
  <img src="docs/images/editor.png" alt="Harness Editor with the file list, an AI suggestion shown as a diff, and the AI panel" width="880">
  <br>
  <sub>Harness Editor — review AI suggestions as a diff in the editor and accept or reject each one</sub>
</p>

### 2. System Topology Canvas
- **5 logical swimlanes**: `Context Hierarchy` → `Entrypoints (Commands)` → `Agents & Loops` → `Skill Bundles` → `Guardrails & MCP` — auto-aligned on an interactive pan/zoom canvas with MiniMap and problem-only filter.
- **Direct wiring**: drag a wire from `Context → Context` to insert `@path` imports, `Agent → Skill` to attach skill procedures, `Agent → MCP` to grant `mcp__<server>__*` tool permissions, or `Command → Workflow/Agent/Skill` to connect entrypoints.
- **Live diagnostic overlays**: broken `@import` links, orphan skills, over-privileged agents, and buggy hooks light up directly on the graph.
- **Quick create (`⌘⇧P`)**: generate new Skill Bundles (with `scripts/` & `references/`), Subagents, Loop Graphs, Guardrail Hooks, Context Rules, Commands, or MCP Servers from templates in seconds.

<p align="center">
  <img src="docs/images/topology.png" alt="CC Harness Studio System Topology Canvas: 5 swimlanes showing Context Hierarchy, Entrypoints, Agents & Loops, Skill Bundles, and Guardrails & MCP with live diagnostics" width="880">
  <br>
  <sub>System Topology Canvas — inspect all 5 harness gears, drag to wire dependencies, and spot broken imports or unrestricted agents at a glance. (Sample: <code>examples/pocket-ledger</code>)</sub>
</p>

### 3. Autonomous Loop & Workflow Studio
- **Executable loop graphs, not dead diagrams**: visually compose `Trigger`, `ContextPrime`, `ActionStep`, `SkillInvoke`, `AgentDelegate`, `ScriptGate`, `CriticGate`, `HumanGate`, and `End` nodes with animated feedback edges.
- **First-class `LoopFrame` semantics**: configure `max_iterations`, `exit_condition`, `context_isolation` (`fresh_subagent` / `progress_ledger` / `shared_window`), `progress_file`, and `escalation_target` so autonomous loops never spin forever.
- **Auto-detected project scripts**: automatically discovers scripts from `package.json` and `Cargo.toml` for 1-click `ScriptGate` insertion.
- **One-click Harness Compiler**: compiles any loop graph into:
  - lossless `.harness/workflows/<name>.md` (extended Mermaid + `loop_frames` frontmatter + step bodies),
  - an executable Claude Code slash command `.claude/commands/run-<name>.md`,
  - a deterministic verification gate script `.harness/scripts/run-<name>-gate.sh` (`exit 0` / `exit 2`),
  - and optional `Stop` hook wiring in `.claude/settings.json`.

<p align="center">
  <img src="docs/images/loops.png" alt="Autonomous Loop & Workflow Studio with LoopFrame controls, auto-detected scripts, and one-click Harness Compiler" width="880">
  <br>
  <sub>Autonomous Loop Studio — define bounded <code>LoopFrame</code> iterations, <code>ScriptGate</code> / <code>CriticGate</code> / <code>HumanGate</code> nodes, and compile into executable slash commands and gate scripts.</sub>
</p>

### 4. Context & Bundle Workbench
- **Context Stack Simulator & Token Budget Waterfall**: enter any repository file path (e.g. `packages/api/src/index.ts`) and a sample task prompt to see the exact load order and token breakdown — Root `AGENTS.md`/`CLAUDE.md`, Skill frontmatter index, MCP schema overhead, ancestor directory `AGENTS.md`, matching `.claude/rules/*.md` globs, recursive `@import` expansions, and triggered `SKILL.md` bodies.
- **Duplication detector & 1-click consolidation**: detects overlap between `AGENTS.md` and `CLAUDE.md` and proposes consolidating `CLAUDE.md` into `@AGENTS.md` plus Claude-specific deltas.
- **Capability Bundle Editor**: edit `SKILL.md` together with bundled `scripts/*.sh`, `scripts/*.py`, `references/*`, and `examples/*` inside a tabbed **CodeMirror 6** editor (Markdown / Shell / Python / JSON / YAML + native macOS IME).
- **Subagent Role Matrix**: compare every subagent's model (`inherit` / `opus` / `sonnet` / `haiku`) and tool permissions (`Read`, `Grep`, `Glob`, `Edit`, `Write`, scoped `Bash(...)`, MCP tools) side by side and tighten unrestricted agents with one click.

<p align="center">
  <img src="docs/images/context.png" alt="Context Stack Simulator showing Token Budget Waterfall, AGENTS.md/CLAUDE.md duplication banner, and layered context resolution" width="880">
  <br>
  <sub>Context Stack Simulator — inspect exact token budgets, glob rules, recursive <code>@import</code> expansions, triggered skills, and 1-click <code>@AGENTS.md</code> deduplication.</sub>
</p>

### 5. Guardrails & Hook Pipeline
- **6-stage lifecycle pipeline**: visually inspect and edit `SessionStart` → `UserPromptSubmit` → `PreToolUse` → `PostToolUse` → `SubagentStop` → `Stop` hooks alongside `permissions.allow` / `permissions.deny`.
- **Sandboxed Hook Testbench**: feed simulated Claude Code JSON stdin payloads (e.g. `Edit` targeting `packages/api/drizzle/0001.sql`) to any hook command or `.harness/hooks/*.sh` script and immediately inspect the verdict (`ALLOWED exit 0`, `BLOCKED exit 2` + stderr feedback injected to AI, or error hints such as unset `$CLAUDE_FILE_PATHS`).
- **Soft-to-Hard Rule Compiler**: scans `AGENTS.md` / `CLAUDE.md` for natural-language prohibitions and mandatory checks ("Never edit `packages/api/drizzle/` by hand", "Never commit `.env`", "Must pass `pnpm test`"), checks actual hook script contents to see whether they are enforced, and compiles unprotected Soft Rules into executable shell hooks + `.claude/settings.json` entries.

<p align="center">
  <img src="docs/images/guardrails.png" alt="Guardrails & Hook Pipeline with 6 lifecycle stages, Hook Testbench, Permissions Boundary, and Soft-to-Hard Rule Compiler" width="880">
  <br>
  <sub>Guardrails & Hook Pipeline — manage all 6 Claude Code hook stages, dry-run hooks against simulated JSON payloads, and compile natural-language rules into deterministic guardrails.</sub>
</p>

### 6. Execution Lab & Diagnostics
- **Actionable Harness Diagnostics**: replaces vague scores with concrete `Blocker` / `Warning` / `Optimization` items, each linked directly to the target view/node and a 1-click **Quick Fix** transaction when auto-fixable.
- **Read-Only Isolated AI Co-Design (`claude -p --output-format stream-json`)**: run AI Harness Audit, AI Improvement Proposals, or AI Autonomous Loop Design while observing every read-only tool call in real time in the bottom Live Trace drawer. Proposed edits always route through the Hunk Diff reviewer.

<p align="center">
  <img src="docs/images/lab.png" alt="Execution Lab & Diagnostics showing Blocker/Warning/Optimization findings with 1-click Quick Fix buttons and Read-Only AI Co-Design Lab" width="880">
  <br>
  <sub>Execution Lab & Diagnostics — jump straight to broken nodes, generate 1-click Quick Fix diffs, or run read-only isolated AI audits with live stream-json tracing.</sub>
</p>

### 7. Multi-File Diff, Snapshots & Hybrid Runtime
- **Unified Hunk Diff Drawer**: every mutation — wiring, compiling, form editing, Quick Fix, or AI proposal — stages a multi-file `TransactionPlan` with per-file checkboxes before touching disk.
- **Automatic Snapshots & 1-Click Rollback**: every apply snapshots the prior state outside your Git tree so you can roll back any generation cleanly.
- **3 Ways to Run**: native macOS `.app` (~6.7 MB via `tao`/`wry` WKWebView), local Web Studio (`studio`), or headless CI CLI (`check` / `compile` / `run`).

### 8. Spec Studio — a live editor for meta-lang specifications
Write the *intent* of your system as structured data in [meta-lang](https://github.com/karamage/meta-lang) (`*.meta`) — types, decision tables, state machines, temporal laws, components, ADRs — and watch it get **proved while you type**.

- **Proof on every keystroke**: the real meta-lang compiler runs in-process (~1–5 ms for typical specs). Decision tables are proved exhaustive & disjoint, state machines are model-checked over their full state space, and temporal properties (`always` / `leads_to` / `reachable`) are verified. Errors land inline with the counterexample, e.g. `uncovered input: (category: Travel, used: 0)`.
- **Decision tables as a spreadsheet**: edit cells in a grid that writes back canonical `meta fmt` source. A missing case becomes a **one-click fix** — the counterexample is widened into the smallest range that closes the gap (`120..=129`, not 10 separate rows). 60 test vectors are synthesized from the proof.
- **State-space explorer**: the checked state graph rendered with dagre; step through actions, random-walk, and replay the synthesized conformance traces. Changed fields are highlighted per step.
- **Architecture & ADR view**: `component` boundaries, `forbids … per ADR` edges, rejected alternatives, protected files and waivers in one place.
- **Quality Gate & agent contracts**: run the static gate against the repo (import boundaries, locks, file rules — command-spawning checks are deliberately skipped), see the exact *edit contract* a coding agent receives for any file, and wire `meta hook claude-guard` / `claude-stop` into `.claude/settings.json` through the usual diff review.
- **Export**: Markdown, TLA+, SMT-LIB2, agent prompt, GitHub Actions, Graphviz, scaffolds (TS/Python/Rust/Go), Gate IR JSON, and a self-contained interactive HTML explorer.
- **Editor niceties**: syntax highlighting, snippets for every block, keyword hover docs (EN/JA), folding, outline + breadcrumbs, proof gutter (✓ / ✗ per declaration), external-change detection, starter templates.

Saving goes through the same `TransactionPlan` → Hunk Diff → snapshot pipeline as every other edit; the sandbox allowlist accepts `*.meta` and nothing new besides.

<p align="center">
  <img src="docs/images/spec-tables.png" alt="Spec Studio: a meta-lang decision table edited as a grid, proved complete and consistent, with 60 synthesized test vectors" width="880">
  <br>
  <sub>Spec Studio — the decision table is proved complete &amp; conflict-free on every keystroke, and doubles as a spreadsheet.</sub>
</p>

<p align="center">
  <img src="docs/images/spec-machines.png" alt="Spec Studio: the model-checked state graph of a ledger entry state machine with an interactive stepper" width="880">
  <br>
  <sub>The ledger-entry state machine, model-checked over all 13 reachable states — click through transitions or replay synthesized traces.</sub>
</p>

> [!TIP]
> Open `examples/pocket-ledger` and go to **Spec**. While writing that sample, the verifier caught a real bug: `approve_void` was not declared `fair`, so "every pending entry eventually settles" could fail forever. One keyword fixed it — that is the kind of mistake Spec Studio surfaces before code exists.

### 9. Prose Studio — a logic checker for the Markdown specs you already write
Most teams will never write a formal spec, but they do write `spec.md`. Prose Studio runs [rubicon](https://github.com/karamage/rubicon) in-process and treats ordinary Markdown (Japanese or English) as a program: requirement IDs, RFC 2119 modals, glossary terms, decision tables, state-transition tables and Gherkin scenarios are lifted into a typed IR, and the tables are **proved** with meta-lang — on every keystroke, with no LLM and no network.

- **57 deterministic rules, inline**: duplicate or dangling requirement IDs, vague words (`appropriately`, `適切に`, `速やかに`), open-ended lists (`etc.`, `など`), placeholders (`TBD`, `未定`), undefined terms, contradictory numeric constraints (`at least 12` vs `at most 8`), requirements with two modals, and more. Each finding carries a code, a "why", and a quick fix where one is safe (insert the policy line, unify a term everywhere, uppercase a modal, silence one line).
- **Decision tables, enumerated exactly**: the input space is split at every row boundary and evaluated partition by partition, so a gap is reported as a merged interval (`(Team, -)`, `10..=19`) and closed with **one click** — the missing rows are inserted as `TBD` so the spec stays honest until someone decides. Overlapping rows are shown with the exact inputs they fight over, and an evaluator answers "what does the table say for (Pro, 12)?".
- **State machines, model-checked**: unreachable states, dead ends and nondeterministic events are drawn on the diagram; step through transitions with a simulator.
- **Coverage you can act on**: every MUST is classified as *proved*, *gate-checked*, *test-traced* or *unchecked*; the coverage ring, a per-line gutter, a traceability matrix and a logic graph (red `?` nodes for dangling references) all point at the same lines.
- **From prose to Quality Gate**: compile the spec to a meta-lang gate (with a line-by-line source map back to the Markdown), run it statically against the repo (command-spawning checks are skipped), wire `rubicon check` into a Claude Code `Stop` hook, or generate a GitHub Actions workflow.
- **"Who does this change break?"**: compare the buffer with the saved file, `HEAD`, or any revision; rubicon evaluates every input the old table handled and reports behavior changes, removed enum values and narrowed ranges as breaking.
- **Exports**: meta-lang, IR JSON, Gherkin (`.feature`, with tag expressions), synthesized boundary + negative scenarios, test vectors, pickles, trace matrix, an agent-ready fix list, SARIF.
- **Editor niceties**: semantic highlighting of IDs and modals, hover cards for requirements and terms, Mod-click / F12 to jump to a definition, `/` slash commands and block snippets (EN/JA), completion for the next free ID, terms and enum values, outline + breadcrumbs, a problems panel, and external-change detection.

Analysis takes a few milliseconds for a typical spec. Saving uses the same `TransactionPlan` → Hunk Diff → snapshot pipeline; the sandbox allowlist accepts only rubicon's spec conventions (`spec.md`, `*.spec.md`, `*.feature(.md)`, and `.md` files under a `specs/` directory). Markdown files elsewhere that declare `spec:` in their front matter are opened read-only.

<p align="center">
  <img src="docs/images/prose-health.png" alt="Prose Studio: a Japanese Markdown spec with vague words and ungated MUSTs flagged inline, and a health panel showing 14% formalization coverage" width="880">
  <br>
  <sub>Prose Studio — plain Japanese Markdown, linted for logic: vague words, unverified MUSTs and failed proofs, each pointing at its line.</sub>
</p>

<p align="center">
  <img src="docs/images/prose-models.png" alt="Prose Studio: a Markdown decision table with one missing case and one overlap, an Add rows button and an evaluator" width="880">
  <br>
  <sub>The discount table misses <code>(Team, -)</code> and has two rows that disagree on <code>(Pro, 12)</code> — both found by exhaustive evaluation, the gap closed with one click.</sub>
</p>

> [!TIP]
> Open any repository, choose **Prose**, and pick the *Broken spec* template. It is a realistic billing spec with twelve logic errors hidden in ordinary prose.

### 10. MCP Sync

Compare the project settings for Claude Code, Codex and Gemini CLI. Select missing definitions in the **MCP** view, review the additions and save a snapshot when applying. Conflicts and client-specific settings stay untouched.

[![MCP Sync comparison matrix](docs/images/mcp.png)](https://karamage.github.io/cc-harness-studio/#mcp)

From the repository root, use stable Rust to compare the sample files and preview the missing Codex entry.

```sh
cargo run --locked -p hc-mcp -- examples/mcp-drift
cargo run --locked -p hc-mcp -- examples/mcp-drift --to codex --server api-docs
```

For CI, install the CLI with `cargo install --locked --path crates/hc-mcp`. Run `hc-mcp --check --json` in the target project. It exits with code `2` for missing, conflicting or unverified entries. It is included in the v0.3.0 downloads and later.

[Try the demo](https://karamage.github.io/cc-harness-studio/#mcp) · [CLI guide and safeguards](examples/mcp-drift/README.md) · [Design notes (Japanese)](docs/mcp-design.ja.md)

### 11. Harness Doctor IDE — 7-area, 43-rule static readiness check

Audit how ready your repository is for autonomous coding agents before handing over the keyboard. Built directly on **[harness-doctor](https://github.com/karamage/harness-doctor)** (`v0.2.0`), the **Doctor** view runs **43 deterministic, read-only rules across 7 areas** (`Context & Skills`, `Environment`, `Specifications`, `Tests & CI`, `Guardrails`, `Loop Bounds`, and `Observability`) with zero network calls and zero subprocess execution — and turns every finding into an interactive IDE workflow:

- **Live Readiness Score & 7-Area Scorecard**: A persistent header health badge (`Doctor 71%`) and 7 clickable category cards track pass/fail/unknown/coverage live as you edit files or switch repositories.
- **Line-Jump CodeMirror 6 Evidence Inspector**: Click any evidence location (including structured JSON/YAML fields like `mcpServers.postgres.args[1]` or `permissions.allow[0]`) to jump directly to the exact line in an embedded CodeMirror 6 editor. Files inside the Harness Sandbox (`AGENTS.md`, `CLAUDE.md`, `.claude/settings.json`, `.mcp.json`, `SKILL.md`, `.harness/**`, `specs/**`) are editable inline with `Cmd+S` Diff Preview; non-harness files open in safe Read-Only Inspector mode.
- **1-Click Sandboxed Quick Fixes & Batch "Fix All"**: Automatically generate unified multi-file `TransactionPlan` diffs for fixable harness rules (`CTX-001/003/005/006/010`, `SPC-001/002/004`, `GRD-003/005`, `LOP-001/002/003`, `OBS-001`) — review every hunk, apply with automatic snapshot, and watch your score rise in real time.
- **Baseline Diffing (New / Known / Resolved)**: Save `.harness/doctor-baseline.json` via Diff Preview to accept legacy findings, surface regressions with `NEW` badges, and track `Resolved` rules and score delta (`+14% vs baseline`).
- **AI Fix Prompts, SARIF & CI Export**: Copy a copy-paste **AI Fix Prompt** (full report or single rule) straight into Claude Code or Codex, or export deterministic `harness-doctor/v1` JSON, **SARIF 2.1.0**, Markdown, GitHub Annotations, and ready-to-paste GitHub Actions YAML matching your active `--scope` and `--skip` settings.

<p align="center">
  <img src="docs/images/doctor.png" alt="CC Harness Studio Harness Doctor IDE: 7-area readiness scorecard, 43 static rules, Fix All quick fixes, and line-jump CodeMirror 6 evidence editor" width="880">
  <br>
  <sub>Harness Doctor IDE — inspect 7 areas / 43 static rules on <code>examples/pocket-ledger</code>, jump directly to highlighted line 22 of <code>AGENTS.md</code>, or apply sandboxed 1-click Quick Fixes with snapshot rollback.</sub>
</p>

### 12. PR Review Diagnosis — turn repeated review comments into checks

Find the feedback your team gives again and again, and replace it with a linter rule, CI check, hook or test. The **PR Review** view and the `review` command read recent pull requests through the GitHub CLI (`gh`), group similar findings and build an improvement backlog.

- **What it reads**: inline review comments, review summaries, PR conversation comments and manual checklist items that appear in two or more PRs. The default is up to 80 PRs updated in the last 30 days. Bot comments are left out unless you include them.
- **Past bugs and incidents**: bug-fix, hotfix and revert PRs are grouped by cause, with a static check suggested where one fits. A single fix is enough to be listed. If the PR text does not explain the cause, the item is left for a person to investigate.
- **What each finding tells you**: whether it can be fully automated, partly automated or should stay with a person, along with the evidence PRs, the gap in your existing checks and a suggested check.
- **From finding to change**: preview a `.claude/rules/` rule, a check script with a `Stop` hook, or a `specs/*.spec.md` decision table in Diff Review before applying it. You can also copy a fix prompt for Claude Code or Codex. Linter settings, CI workflows and application code are never edited for you.
- **Did it work?** Mark an item as implemented and scan again later. Studio flags the item if the same feedback comes back after that date, and marks it ready to verify if it does not.
- **Optional AI mode**: the default classifier uses fixed rules and does not need Claude Code. AI mode passes the collected comments to a read-only `claude -p` run. Counts, PR numbers and priorities are still calculated by Studio.

> [!NOTE]
> **English results require v0.6.5 or later.** Up to v0.6.4, results are in Japanese even when Studio is set to English. Quoted review comments are never translated, and AI-written text stays in the language used when the scan ran.

<p align="center">
  <img src="docs/images/pr-review.png" alt="PR Review Diagnosis: summary cards, an improvement backlog, evidence comments from past PRs and a suggested ESLint rule" width="880">
  <br>
  <sub>PR Review Diagnosis with the built-in demo data. The top item appeared in four PRs and can be replaced with an ESLint rule.</sub>
</p>

See [Diagnose recent PR reviews](#diagnose-recent-pr-reviews) for the steps.

## 🚀 Installation

### Download (macOS, Apple Silicon / Intel)

Grab the latest build from **[GitHub Releases](https://github.com/karamage/cc-harness-studio/releases/latest)**:

| File | Contents |
|---|---|
| `CC-Harness-Studio-<ver>-macos-arm64.dmg` | Native `.app` (drag into Applications) |
| `CC-Harness-Studio-<ver>-macos-arm64.zip` | Same `.app`, zipped |
| `cc-harness-studio-<ver>-macos-arm64.tar.gz` | Standalone CLI binary (`studio` / `check` / `doctor` / `review` / `compile` / `run`) |

For Intel Macs, use the same files with `x86_64` in place of `arm64`.

Release builds are signed with a Developer ID and notarized by Apple, so they open without Gatekeeper warnings.

### Prerequisites

<img src="https://img.shields.io/badge/Claude_Code-optional-154BFF" alt="Claude Code optional">

- **macOS 13+** (Apple Silicon or Intel) for the native `.app` bundle
- **Rust** (`stable`, pinned via [rust-toolchain.toml](rust-toolchain.toml)) and **Node.js 20+**
- **[Claude Code](https://claude.com/claude-code)** (`claude`) 2.1.248 or later — *optional*; only required for AI features (AI Co-Design Lab, AI fixes and the AI options in PR Review Diagnosis)
- **[GitHub CLI](https://cli.github.com/)** (`gh`) — *optional*; required to scan real pull requests in PR Review Diagnosis

### Build from source

```bash
git clone https://github.com/karamage/cc-harness-studio.git
cd cc-harness-studio

# 1. Install frontend dependencies and build the embedded Studio UI
cd ui && npm install && npm run build && cd ..

# 2. Run Rust core & runtime test suite
cargo test --workspace

# 3. Build self-contained macOS .app bundle (~6.7 MB)
scripts/bundle.sh
```

Launch the built native app:

```bash
open "target/CC Harness Studio.app"
```

> [!IMPORTANT]
> Locally built `.app` bundles are ad-hoc signed. If macOS prompts on first launch, allow it in **System Settings → Privacy & Security → Open Anyway**, or run directly via `cargo run -p cc-harness-studio`.

## 📖 Usage

### Studio workflow

```
Open a repository → Review the top finding → Inspect evidence or preview a fix → Apply → Rescan
```

1. **Start with one finding.** Run `cargo run -p cc-harness-studio -- desktop examples/pocket-ledger`. The main console combines Studio and Doctor results. Open the first finding to inspect the missing reference on line 22 of `AGENTS.md`.
2. **Choose what to do next.** Use **Defer** to set an item aside for this session, or **View all** to filter by priority, source, impact or action. **All tools**, the icons on the left and **⌘⇧P** open every view. Existing links such as `?view=topology` still work.
3. **Review changes.** Previewing a fix leaves the files untouched. Check the proposed changes in the **Review** panel before choosing **Apply**. The console refreshes after application.

### Diagnose recent PR reviews

In Studio, open **PR Review**, check the repository and period, then choose **Scan last 30 days**. To look around first, choose **Try demo data**, which does not contact GitHub.

From the terminal:

```bash
# Try the built-in sample PRs (no GitHub access)
cc-harness-studio review examples/pocket-ledger --demo

# Scan the last 30 days (needs a signed-in GitHub CLI)
gh auth login
cc-harness-studio review path/to/repo

# Change the period (1–180 days), PR limit (1–200) or repository
cc-harness-studio review path/to/repo --days 90 --max-prs 200 --include-bots
cc-harness-studio review path/to/repo --repo-slug owner/repo

# Save a Markdown report, or print JSON
cc-harness-studio review path/to/repo --markdown > pr-review.md
cc-harness-studio review path/to/repo --json

# Check the setup, then classify the comments with claude -p (needs Claude Code)
cc-harness-studio review path/to/repo --ai --ai-preflight --model sonnet
```

- The output follows the language chosen in Studio (**EN** / **JA** at the top right). If you have never chosen one, it is in Japanese. The `--help` text is in Japanese only.
- The exit code is `0` even when there are findings, so this command does not work as a CI gate.
- The latest result and backlog are saved per repository in your local Studio settings folder, outside the Git tree. They include review comments and reviewer names. Demo runs are saved too. **Reset** in the PR Review view deletes them.

### Headless CLI (CI & scripting)

Every core capability also runs headlessly from the terminal or CI:

```bash
# Launch native macOS desktop window (default)
cc-harness-studio [repo-path]

# Launch local Web Studio server (with live file watcher & WebSocket)
cc-harness-studio studio [repo-path] --port 4173 --open

# Run static harness diagnostics (exits with code 2 on Blocker findings)
cc-harness-studio check examples/pocket-ledger
cc-harness-studio check examples/pocket-ledger --json

# Run saved harness tests (exits 1 unless every test passes)
cc-harness-studio test examples/pocket-ledger
cc-harness-studio test examples/pocket-ledger --no-exec   # check settings only, without running hooks
cc-harness-studio test examples/pocket-ledger --json

# Run 7-area / 43-rule Harness Doctor readiness checks (human / json / sarif / markdown / github / prompt)
cc-harness-studio doctor examples/pocket-ledger
cc-harness-studio doctor examples/pocket-ledger --format sarif --fail-on critical
cc-harness-studio doctor examples/pocket-ledger --format prompt --scope context,guardrails
cc-harness-studio doctor --explain VER-004

# Find repeated review comments in recent PRs
cc-harness-studio review examples/pocket-ledger --demo

# Compile loop graphs into /run-<name> commands & gate scripts
cc-harness-studio compile examples/pocket-ledger --workflow feature-loop          # dry-run
cc-harness-studio compile examples/pocket-ledger --workflow feature-loop --write  # apply with snapshot

# Dry-run or execute deterministic ScriptGates in a workflow
cc-harness-studio run examples/pocket-ledger --workflow feature-loop
cc-harness-studio run examples/pocket-ledger --workflow feature-loop --execute-gates
```

### Harness unit tests

Save the conditions you want to protect in `.harness/tests/*.yaml`, then run the same cases from the Tests tab in the bottom panel and from CI. Each test starts from **whether the event calls the hook at all**, so it also catches `Write` going missing from a `matcher`.

```yaml
name: Block writes to generated SQL
given:
  stage: PreToolUse
  tool: Write
  target: packages/api/drizzle/0001.sql   # only passed to the mock event, never written
expect:
  hook: .harness/hooks/block-drizzle-edit.sh
  result: blocked
```

- `result` is `blocked`, `allowed` (the hook ran and let it through), `ask`, or `not_matched` (the hook is not called). On `PostToolUse`, `blocked` means the hook reported a problem after the tool ran.
- `given` takes `tool`, `target`, `command` and `input` (extra fields such as `content`) on tool events, `prompt` on `UserPromptSubmit`, `source` on `SessionStart`, and `agent` on `SubagentStop`.
- Leave out `expect.hook` to run every hook the event calls. A file can also hold a list of cases.
- Studio only checks settings automatically. Hook commands really run in the repository when you press Run, or from the CLI unless you pass `--no-exec`. Do not run tests in a repository you do not trust.
- Tests cover `.claude/settings.json`. `settings.local.json`, user settings and `permissions` are not included. Hooks with an `if` condition and non-command hooks are reported as undetermined and never count as passed.
- To add a case from the Guardrails testbench, try an action and choose "Save as test".

#### Behavior diff

Before you write a change, Studio applies the same tests to the saved files and to the changed files, and lists the actions whose result changes first. Open it with "Behavior" in the bar below an editor diff, or from the Behavior tab in Review. Select only part of a change and it compares that selection.

- Settings are checked automatically. "Run hooks and compare" starts the commands in temporary copies of the repository, one for each side, so you can also try scripts you have not written yet.
- The copies contain files that `.gitignore` does not exclude. `.git`, `node_modules` and similar still point to the originals, so hooks that write there have a lasting effect. If you opened only a subfolder of a repository, the copies are not under Git, and hooks that use `git` may behave differently.
- It also shows changes to `permissions`, subagent tools, skill descriptions and automatic invocation, and the estimated tokens of loaded instructions.

#### Harness refactoring

Put the cursor in a section of an instruction file, or select lines, and press `⌘.` to see what you can do there. Check which files change and how the estimated always-on tokens move, then apply from Review.

| Action | What changes |
| --- | --- |
| Extract to a skill / subagent | Creates the new file and leaves a short pointer in its place. AI can suggest the name and description |
| Move to a path rule | Moves the text to `.claude/rules/*.md` with `paths`. `AGENTS.md` keeps a pointer for other agents |
| Convert to a hook | Turns edit bans, secret-file read bans and commands required before finishing into hooks or `permissions`. Edit bans also get regression tests |
| Create regression tests | Adds tests for an edit-blocking hook: actions to block and actions to allow |
| Copy as a CI check | Copies a GitHub Actions step. Studio does not write to `.github/workflows` |
| Rename skill | Moves the bundled files and updates references in instructions, subagents, settings and more |

- Relative links in the moved text, and links to moved headings, are updated. For skills and subagents, `@` imports become paths to read when needed.
- References in files Studio cannot write, and mentions that may mean something else, are left as is and listed.
- It is not available while the file has unsaved changes. Apply or discard them first.

#### Skill trigger lab

Open a `SKILL.md` and choose **Try triggers** to open the **Skill triggers** tab in the bottom panel. List the requests that should choose the skill and the ones that should not, then compare the results as you edit the `description`. Requests are saved in `.harness/skill-tests/*.yaml`.

```yaml
# .harness/skill-tests/db-migration.yaml
skill: db-migration
should_trigger:
  - DBにカラムを追加して
  - Add a database column
should_not_trigger:
  - マイグレーションをレビューして
```

- **Keyword guess** is a rough hint based on words that a request shares with the skill's name or description. It updates as you type and uses no model.
- **Ask the model** is the only action that calls `claude`. It asks 1 to 10 times per request and shows precision, recall, and the skills chosen instead. If you changed the description, it tries both the saved and the edited version. The button shows how many calls it will make.
- The model gets no tools, and skills are not run. Calls without an answer are counted separately from "not chosen".
- The model sees only the names and descriptions of the skills and commands in this repository. Conversation context and personal or plugin skills are not included, so real sessions can differ.
- Results are not saved. They are gone after you close or reload Studio.

### Supported harness assets

| Category | Standard Paths |
|---|---|
| Context & Rules | `AGENTS.md`, `CLAUDE.md`, `GEMINI.md` (any depth), `.claude/rules/**/*.md`, `.cursor/rules/**/*`, `.github/copilot-instructions.md` |
| Skill Bundles | `**/SKILL.md` + bundled `scripts/**`, `references/**`, `examples/**` |
| Subagents & Commands | `.claude/agents/**/*.md`, `.claude/commands/**/*.md` |
| Guardrails & MCP | `.claude/settings.json` (`hooks`, `permissions`), `.harness/hooks/**`, `.mcp.json` |
| MCP Sync | `.mcp.json`, `.codex/config.toml`, `.gemini/settings.json` |
| Autonomous Loops | `.harness/workflows/*.md`, `.harness/scripts/*-gate.sh`, `.harness/progress/*.md` |
| Specifications (meta-lang) | `**/*.meta` (e.g. `gate.meta`, `specs/**/*.meta`) — `.gitignore`-aware, symlinks skipped |
| Specifications (Markdown) | `spec.md`, `*.spec.md`, `*.feature.md`, `*.feature`, `specs/**/*.md`; other `.md` with `spec:` front matter (read-only) |

### Built-in loop templates

| Template | Flow |
|---|---|
| `feature-tdd-loop` | Plan → Small-step impl → `write-tests` skill → `ScriptGate` → Read-only `CriticGate` → `HumanGate` |
| `ci-auto-repair` | CI failure log → Minimal repro test → Root-cause fix → Regression `ScriptGate` → `CriticGate` → `HumanGate` |
| `safe-db-migration` | Schema edit → `db-migration` skill & script → Migration & test `ScriptGate` → Destructive-change `HumanGate` |
| `multi-agent-spec-to-pr` | Architect → Worker × `test-runner` Verifier isolated loop → Security/Code `CriticGate` → `HumanGate` |

### Diagnostics severity

| Severity | Meaning | Examples |
|---|---|---|
| `Blocker` | Broken or unsafe harness wiring that fails at runtime | Broken `@import`, unset `$CLAUDE_FILE_PATHS` in hook, missing hook script, unbounded feedback loop |
| `Warning` | High-risk drift or missing deterministic enforcement | Unrestricted subagent tools, unprotected Soft Rule, `AGENTS.md`/`CLAUDE.md` duplication, context budget exceeded |
| `Optimization` | Hygiene and discoverability improvements | Uncompiled workflow, orphan skill (auto-invocation disabled and unreferenced), weak skill `description` trigger, missing `Stop` hook |

## 🏗 How it works

```
CC Harness Studio.app (~6.7 MB single Rust binary + embedded UI)
├── Native Desktop Shell (tao + wry WKWebView)   opens loopback URL with native file dialog (rfd)
├── Local Studio Host (axum + WebSocket + notify)
│   ├── Embedded React 19 UI (rust-embed ← ui/dist)
│   ├── File watcher broadcasts live graph updates over /ws
│   └── REST API + real-time TraceEvent stream over /ws
├── hc-spec (meta-lang integration: live analysis, UTF-16 offsets, outline, static gate, exports)
├── hc-prose (rubicon integration: Markdown spec analysis, exact decision-table gaps, compat, gate, scenes)
├── hc-doctor (harness-doctor integration: 7-area/43-rule static readiness check, baseline diff, evidence inspector, sandboxed Quick Fixes, SARIF/Prompt exports)
├── hc-core (pure Rust domain engine)
│   ├── Unified Harness Graph IR & .gitignore-aware scanner
│   ├── Context Stack Simulator & AGENTS/CLAUDE deduplicator
│   ├── Soft-to-Hard Rule Extractor & Guardrail Compiler
│   ├── Lossless LoopGraph parser/serializer & Harness Compiler
│   └── Scoped Harness Sandbox (allowlist, sh -n/JSON validation, Hunk Diff, snapshots)
└── hc-runtime (tokio async execution engine)
    ├── Hook Testbench (simulated JSON stdin → exit 0 / exit 2 verdict)
    ├── Autonomous Loop & ScriptGate Verification Runner
    └── Read-Only Isolated `claude -p --output-format stream-json` Runner
```

## 🔒 Security

1. **Local loopback only**: the studio server binds strictly to `127.0.0.1` (random ephemeral port in desktop mode).
2. **Scoped Harness Sandbox**: general edits use `hc_core::sandbox::is_allowed_path`. MCP Sync also permits reviewed additions to project `.codex/config.toml` and `.gemini/settings.json` and restoration from local snapshots. Snapshots contain the complete previous files, so keep them private. Application source code (`src/**`, `packages/*/src/**`), `.git/**`, `.env*`, `CLAUDE.local.md`, private keys (`*.pem`, `*.key`, `id_rsa*`, `id_ed25519*`), and symlink escapes outside the repository are unconditionally rejected. Outside the harness files, the only writable paths are specifications: `*.meta` and rubicon-style Markdown specs (`spec.md`, `*.spec.md`, `*.feature(.md)`, `specs/**/*.md`). No code file is ever writable.
3. **Pre-write syntax & schema validation**: `.json` files are parsed and schema-checked (`.claude/settings.json` merges only `hooks` and `permissions`, preserving unknown keys); `.sh` scripts are validated with `sh -n` before any byte is written.
4. **Strict Read-Only AI isolation**: when invoking `claude -p`, `hc-runtime` runs in an empty temporary working directory with `--restricted --strict-mcp-config --tools Read,Grep,Glob --permission-mode dontAsk --no-session-persistence` and `LOCKDOWN_SETTINGS` denying `.env*`, `.ssh`, `.aws`, keys, and `CLAUDE.local.md`. `Write`, `Edit`, and `Bash` are never granted.
5. **No telemetry**: zero analytics or background network calls. Two features use the network through your own CLIs. PR Review Diagnosis uses `gh` to check your sign-in when you open the view and to fetch PRs when you start a scan. AI features use `claude` when you start them, and the AI options in PR Review Diagnosis send review comments to Anthropic. Creating a PR from Studio also uses `git` and `gh`.

## 🛠 Development

<a href="PLAN.md">Architecture (JA)</a>

<img src="https://img.shields.io/badge/Rust-Edition_2024-154BFF?logo=rust&logoColor=white" alt="Rust">
<img src="https://img.shields.io/badge/React-19-154BFF?logo=react&logoColor=white" alt="React 19">
<img src="https://img.shields.io/badge/XYFlow-v12-154BFF" alt="XYFlow v12">

### Tech stack

- **Core & Runtime**: Rust (Edition 2024), `tokio`, `ignore`, `globset`, `similar`, `serde_yaml`
- **Desktop & Server**: `axum` 0.8 (REST + WebSocket), `notify` 8, `rust-embed`, `tao` + `wry` (WKWebView), `rfd`
- **Frontend**: React 19 + TypeScript + Vite 6 + Tailwind CSS v4 + `@xyflow/react` v12 + `@dagrejs/dagre` + CodeMirror 6 + `lucide-react`

### Project structure

```
cc-harness-studio/
├── crates/
│   ├── hc-mcp/                # MCP Sync CLI
│   ├── hc-core/               # Unified Harness IR, scanner, simulator, Soft-to-Hard rules, compiler, lint, sandbox
│   ├── hc-runtime/            # Hook Testbench, Loop Runner, Read-Only claude -p stream-json runner
│   ├── hc-spec/               # meta-lang Spec Studio engine (analysis, proof views, gate, exports, templates)
│   ├── hc-prose/              # rubicon Prose Studio engine (Markdown analysis, table/machine insight, compat, gate, scenes)
│   ├── hc-doctor/             # harness-doctor IDE engine (43-rule audit, baseline diff, evidence inspector, Quick Fixes, CLI)
│   └── hc-studio/             # Hybrid CLI, Axum REST/WS server, file watcher, tao/wry native desktop host
├── ui/
│   ├── public/                # App icon & favicon
│   └── src/
│       ├── views/             # TopologyView, DoctorView, LoopsView, ContextWorkbenchView, McpView, GuardrailsView, ExecutionLabView, SpecStudioView, ProseStudioView
│       ├── workbench/         # Harness Editor, AI panel, bottom panel, status bar
│       ├── doctor/            # Harness Doctor API client, line-highlighting CodeMirror 6 editor, SARIF/Prompt/CI export modal
│       ├── spec/              # meta-lang CodeMirror language, table model, proof/machine/table/gate/export panels
│       ├── prose/             # Markdown spec language extensions, quick fixes, health/requirements/models/gate/compat panels
│       └── components/        # CodeEditor (CM6), DraftEditor, NodeInspector, CommandPalette
├── examples/pocket-ledger/    # Realistic monorepo sample harness (rules, bundled scripts, hooks, workflows)
└── scripts/                   # bundle.sh (.app packaging), gen_icon.py (2x supersampled icon generator)
```

### Commands

```bash
# Run all Rust unit & integration tests
cargo test --workspace

# Typecheck and build production UI
cd ui && npm run build

# Frontend hot-reload dev mode (run in two terminals)
cargo run -p cc-harness-studio -- studio examples/pocket-ledger --port 4173
cd ui && npm run dev

# Regenerate AppIcon.png / AppIcon.icns / favicon
python3 scripts/gen_icon.py

# Render the README banner from the GitHub Pages design (requires Chrome)
python3 scripts/gen_eyecatch.py --only readme

# Build production macOS .app bundle (ad-hoc signed unless SIGN_IDENTITY is set)
scripts/bundle.sh

# Build signed + notarized release artifacts into target/dist
SIGN_IDENTITY="Developer ID Application: ..." NOTARY_PROFILE=<notarytool profile> scripts/release.sh
```

## 🤝 Contributing

Issues and pull requests are welcome. Before opening a PR, please make sure both `cargo test --workspace` and `cd ui && npm run build` pass cleanly.

Areas where help is especially welcome:
- 🐛 Bug reports and edge-case harness fixtures
- 🧭 Additional built-in autonomous loop templates and diagnostic rules
- 🌐 Support for additional agent harness formats (Codex, Cursor, Windsurf, Copilot)
- 🐧 Linux & 🪟 Windows desktop packaging

## 📄 License

This project is licensed under the MIT License. See [LICENSE](LICENSE) for details.

## 🙏 Acknowledgments

- [Claude Code](https://claude.com/claude-code) by Anthropic
- [meta-lang](https://github.com/karamage/meta-lang) — the specification language and verifier behind Spec Studio
- [rubicon](https://github.com/karamage/rubicon) — the Markdown specification linter behind Prose Studio
- [harness-doctor](https://github.com/karamage/harness-doctor) — the 7-area, 43-rule static readiness linter behind Harness Doctor IDE
- [React Flow / XYFlow](https://reactflow.dev) and [CodeMirror 6](https://codemirror.net) for world-class graph & code editing
- [wry](https://github.com/tauri-apps/wry), [tao](https://github.com/tauri-apps/tao), and [Axum](https://github.com/tokio-rs/axum) for the lightweight Rust native desktop & server stack
- [cc-auto-review](https://github.com/karamage/cc-auto-review) and [opcode](https://github.com/winfunc/opcode) for README structure inspiration

---

<div align="center">
  <p>If you use CC Harness Studio, a GitHub star helps other developers find it. Follow <a href="https://x.com/kara_mage">@kara_mage</a> on X for early access.</p>
  <a href="https://github.com/karamage/cc-harness-studio/issues">Report Bug</a>
  ·
  <a href="https://github.com/karamage/cc-harness-studio/issues">Request Feature</a>
</div>
