# CC Harness Studio

**An integrated design, wiring, simulation, and verification studio for autonomous AI harnesses.**

CC Harness Studio reads scattered Markdown, JSON, and script assets across a repository (`AGENTS.md`, `CLAUDE.md`, `.claude/{rules,skills,agents,commands,settings.json}`, `.mcp.json`, `.harness/**`) into a single **Unified Harness Graph IR** and lets you design, wire, simulate, compile, and verify autonomous AI control loops from one studio.

## 5 Studio Workspaces

1. **System Topology Canvas** — 5-lane visual architecture (`Context Hierarchy` → `Entrypoints` → `Agents & Loops` → `Skill Bundles` → `Guardrails & MCP`) with direct drag-to-wire (`@import`, Skill assignment, MCP permissions) and live diagnostic overlays.
2. **Autonomous Loop & Workflow Studio** — Visual DAG + explicit `LoopFrame` builder (`max_iterations`, `exit_condition`, `context_isolation`, `progress_file`, `HumanGate`) with 4 built-in templates and a **Harness Compiler** that emits executable `/run-<name>` slash commands, `.harness/scripts/run-<name>-gate.sh`, and optional `Stop` hooks.
3. **Context & Bundle Workbench** — Target-path **Context Stack Simulator** + Token Budget Waterfall, `AGENTS.md`/`CLAUDE.md` duplication consolidator, unified **Skill + `scripts/` + `references/` CodeMirror 6 editor**, and **Subagent Permission Matrix**.
4. **Guardrails & Hook Pipeline** — 6-stage lifecycle pipeline (`SessionStart` → `Stop`), sandboxed **Hook Testbench** with simulated JSON payloads (`exit 0` vs `exit 2`), `.claude/settings.json` structured editor, and **Soft-to-Hard Rule Compiler** converting natural-language rules into deterministic hook scripts.
5. **Execution Lab & Diagnostics** — Actionable `Blocker` / `Warning` / `Optimization` diagnostics with 1-click Quick Fix diffs, real-time WebSocket execution trace streaming, read-only isolated `claude -p --output-format stream-json` co-design, and multi-file Hunk Diff review with automatic snapshot rollback.

## Quick Start

```bash
# 1. Build UI & run Rust tests
cd ui && npm install && npm run build && cd ..
cargo test --workspace

# 2. Launch native macOS desktop app
cargo run -p cc-harness-studio

# 3. Or launch local Web Studio server
cargo run -p cc-harness-studio -- studio --port 4173 --open

# 4. Headless CLI (CI / scripts)
cargo run -p cc-harness-studio -- check examples/pocket-ledger
cargo run -p cc-harness-studio -- compile examples/pocket-ledger --workflow feature-loop

# 5. Build self-contained macOS .app bundle
scripts/bundle.sh
```

See [README.ja.md](README.ja.md) for Japanese documentation and [PLAN.md](PLAN.md) for the full architecture specification.
