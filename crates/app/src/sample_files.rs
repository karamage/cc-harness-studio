//! 試用のためのサンプルリポジトリ。バイナリに埋め込み、初回に展開する。
// scripts/gen_sample.sh で生成する。手で書き換えない。
pub const FILES: &[(&str, &str)] = &[
    (".claude/agents/reviewer.md", include_str!("../../../examples/pocket-ledger/.claude/agents/reviewer.md")),
    (".claude/agents/test-runner.md", include_str!("../../../examples/pocket-ledger/.claude/agents/test-runner.md")),
    (".claude/commands/ship.md", include_str!("../../../examples/pocket-ledger/.claude/commands/ship.md")),
    (".claude/commands/triage.md", include_str!("../../../examples/pocket-ledger/.claude/commands/triage.md")),
    (".claude/settings.json", include_str!("../../../examples/pocket-ledger/.claude/settings.json")),
    (".claude/skills/db-migration/SKILL.md", include_str!("../../../examples/pocket-ledger/.claude/skills/db-migration/SKILL.md")),
    (".claude/skills/release/SKILL.md", include_str!("../../../examples/pocket-ledger/.claude/skills/release/SKILL.md")),
    (".claude/skills/write-tests/SKILL.md", include_str!("../../../examples/pocket-ledger/.claude/skills/write-tests/SKILL.md")),
    (".harness/workflows/feature-loop.md", include_str!("../../../examples/pocket-ledger/.harness/workflows/feature-loop.md")),
    (".harness/workflows/incident.md", include_str!("../../../examples/pocket-ledger/.harness/workflows/incident.md")),
    (".harness/workflows/release-train.md", include_str!("../../../examples/pocket-ledger/.harness/workflows/release-train.md")),
    (".mcp.json", include_str!("../../../examples/pocket-ledger/.mcp.json")),
    ("AGENTS.md", include_str!("../../../examples/pocket-ledger/AGENTS.md")),
    ("CLAUDE.md", include_str!("../../../examples/pocket-ledger/CLAUDE.md")),
    ("docs/architecture.md", include_str!("../../../examples/pocket-ledger/docs/architecture.md")),
    ("package.json", include_str!("../../../examples/pocket-ledger/package.json")),
    ("packages/api/AGENTS.md", include_str!("../../../examples/pocket-ledger/packages/api/AGENTS.md")),
    ("packages/api/src/index.ts", include_str!("../../../examples/pocket-ledger/packages/api/src/index.ts")),
    ("packages/web/src/App.tsx", include_str!("../../../examples/pocket-ledger/packages/web/src/App.tsx")),
    ("README.md", include_str!("../../../examples/pocket-ledger/README.md")),
];
