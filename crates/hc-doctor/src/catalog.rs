//! harness-doctor の 7 領域・43 ルールのバイリンガルカタログ・スタジオ連動マップ・詳細解説。

use harness_doctor::report::{Category, Severity, Status};
use harness_doctor::rules::RULES;
use serde::Serialize;

/// 診断領域のメタデータ（日英ラベル・説明・連動先スタジオビュー）。
#[derive(Debug, Clone, Serialize)]
pub struct CategoryMeta {
    pub id: &'static str,
    pub label_ja: &'static str,
    pub label_en: &'static str,
    pub summary_ja: &'static str,
    pub summary_en: &'static str,
    pub rule_count: usize,
}

/// 43 ルールのカタログ項目（UI のルール一覧・検索・バイリンガル表示用）。
#[derive(Debug, Clone, Serialize)]
pub struct RuleCatalogItem {
    pub id: &'static str,
    pub category: &'static str,
    pub severity: &'static str,
    pub title_ja: &'static str,
    pub title_en: &'static str,
    pub studio_view: Option<&'static str>,
}

/// 個別ルールの詳細リファレンス（`harness explain` 相当）。
#[derive(Debug, Clone, Serialize)]
pub struct RuleExplanation {
    pub id: &'static str,
    pub category: &'static str,
    pub category_label_ja: &'static str,
    pub category_label_en: &'static str,
    pub severity: &'static str,
    pub title_ja: &'static str,
    pub title_en: &'static str,
    pub studio_view: Option<&'static str>,
    pub detail_markdown: String,
    pub docs_url_ja: &'static str,
    pub docs_url_en: &'static str,
}

pub const DOCS_URL_JA: &str = "https://github.com/karamage/harness-doctor/blob/main/docs/rules.md";
pub const DOCS_URL_EN: &str = "https://github.com/karamage/harness-doctor/blob/main/docs/rules.en.md";

/// 7 領域の日英ラベルと要約を返す。
pub fn categories_meta() -> Vec<CategoryMeta> {
    Category::ALL
        .iter()
        .map(|cat| {
            let (label_en, summary_ja, summary_en) = match cat {
                Category::Context => (
                    "Context & Skills",
                    "AGENTS.md / CLAUDE.md / SKILL.md / ルールファイルの健全性と参照整合性",
                    "AGENTS.md, CLAUDE.md, SKILL.md, rule files, and reference integrity",
                ),
                Category::Environment => (
                    "Environment",
                    "マニフェスト・ロックファイル・実行環境ピン・手順と実態の一貫性",
                    "Manifests, lockfiles, runtime pins, and documented command parity",
                ),
                Category::Specification => (
                    "Specifications",
                    "仕様ファイルの存在・要件ID宣言・重複排除・検証への紐付け",
                    "Spec files, unique requirement IDs, and Verify/Trace bindings",
                ),
                Category::Verification => (
                    "Tests & CI",
                    "テスト入口・CI 実行・PR トリガー・失敗握りつぶし（continue-on-error / pipefail）防止",
                    "Test entrypoints, CI execution, PR triggers, and false-green prevention",
                ),
                Category::Guardrails => (
                    "Guardrails",
                    "フック構文とスクリプト実在・過剰権限・サンドボックス無効化・平文シークレット・MCP・CODEOWNERS",
                    "Hook integrity, least-privilege permissions, secrets, MCP, and CODEOWNERS",
                ),
                Category::Loop => (
                    "Loop Bounds",
                    "反復回数上限・終了条件・人への引き継ぎ先・停滞判定の明示",
                    "Explicit max_iterations, exit_condition, escalation_target, and stuck_threshold",
                ),
                Category::Observability => (
                    "Observability",
                    "進捗台帳・テスト成果物保存・ジョブサマリー・テストステップ命名",
                    "Progress ledgers, CI artifact upload, job summaries, and named test steps",
                ),
            };
            let rule_count = RULES.iter().filter(|r| r.category == *cat).count();
            CategoryMeta {
                id: cat.as_str(),
                label_ja: cat.label(),
                label_en,
                summary_ja,
                summary_en,
                rule_count,
            }
        })
        .collect()
}

/// カテゴリ英語ラベルを返す。
pub fn category_label_en(cat: Category) -> &'static str {
    match cat {
        Category::Context => "Instructions & Skills",
        Category::Environment => "Development Environment",
        Category::Specification => "Verifiable Specifications",
        Category::Verification => "Tests & CI Gates",
        Category::Guardrails => "Guardrails & Security",
        Category::Loop => "Autonomous Loop Bounds",
        Category::Observability => "Observability & Artifacts",
    }
}

/// 英語 UI 向けのルール説明（タイトル・状態別メッセージ・改善案）。
pub struct RuleCopyEn {
    pub title: &'static str,
    pub fail: &'static str,
    pub pass: &'static str,
    pub remediation: &'static str,
}

/// 全 43 ルールの英語コピーを返す。
pub fn rule_copy_en(id: &str) -> RuleCopyEn {
    match id {
        "CTX-001" => RuleCopyEn {
            title: "Instruction file body",
            fail: "Neither AGENTS.md nor CLAUDE.md has a non-empty instruction body.",
            pass: "At least one instruction file (AGENTS.md or CLAUDE.md) has a non-empty body.",
            remediation: "Create AGENTS.md with build/test commands, repo layout, and key constraints, and import @AGENTS.md from CLAUDE.md.",
        },
        "CTX-002" => RuleCopyEn {
            title: "Instruction @references resolve",
            fail: "One or more @path.md references in instruction files do not resolve to a regular file inside the repo.",
            pass: "Every @path.md reference in instruction files resolves to a regular file inside the repo.",
            remediation: "Update the @reference on the reported line to an existing repo-relative Markdown file, or create the missing target.",
        },
        "CTX-003" => RuleCopyEn {
            title: "Skill front matter definition",
            fail: "One or more SKILL.md files lack valid YAML front matter with non-empty `name` and `description`.",
            pass: "Every SKILL.md defines non-empty string `name` and `description` in YAML front matter.",
            remediation: "Add YAML front matter (`---`) with `name` and a clear trigger `description` to each reported SKILL.md.",
        },
        "CTX-004" => RuleCopyEn {
            title: "Unique skill names",
            fail: "Multiple SKILL.md files declare the same skill `name`.",
            pass: "All declared skill names are unique across the repository.",
            remediation: "Rename duplicate skills so each SKILL.md has a distinct `name`.",
        },
        "CTX-005" => RuleCopyEn {
            title: "Duplicate instruction files",
            fail: "AGENTS.md and CLAUDE.md are substantively identical, risking silent instruction drift.",
            pass: "AGENTS.md and CLAUDE.md are not duplicated.",
            remediation: "Keep AGENTS.md as the canonical guide and replace CLAUDE.md with a bare `@AGENTS.md` import plus Claude-specific deltas.",
        },
        "CTX-006" => RuleCopyEn {
            title: "Claude Code @AGENTS.md import",
            fail: "CLAUDE.md exists alongside AGENTS.md without a bare `@AGENTS.md` import, so Claude Code skips AGENTS.md.",
            pass: "CLAUDE.md imports `@AGENTS.md` outside code spans/fences.",
            remediation: "Place a bare `@AGENTS.md` line (not wrapped in backticks) at the top of CLAUDE.md.",
        },
        "CTX-007" => RuleCopyEn {
            title: "Instruction file size budget (32 KiB)",
            fail: "An instruction file exceeds 32 KiB (Codex CLI's default truncation limit).",
            pass: "Every instruction file stays within the 32 KiB size budget.",
            remediation: "Move detailed procedures into docs/ or path-scoped rules and keep root instructions concise.",
        },
        "CTX-008" => RuleCopyEn {
            title: "Broken relative Markdown links",
            fail: "An instruction file or SKILL.md contains a relative Markdown link whose target does not exist.",
            pass: "Every relative Markdown link in instructions and SKILL.md resolves cleanly.",
            remediation: "Fix or remove the broken relative link on the reported line.",
        },
        "CTX-009" => RuleCopyEn {
            title: "Path-scoped rule file syntax",
            fail: "A path-scoped rule file has unclosed front matter or an invalid scope key (`paths`, `applyTo`, or `alwaysApply`).",
            pass: "Every path-scoped rule file has valid front matter and scope key types.",
            remediation: "Close the YAML front matter (`---`) and quote glob patterns (e.g. `paths: \"**/*.ts\"`) or use a YAML list.",
        },
        "CTX-010" => RuleCopyEn {
            title: "Documented verification command",
            fail: "No instruction file documents a test, lint, or typecheck command for agents to run.",
            pass: "At least one instruction file documents a verification command.",
            remediation: "Add a Verification section to AGENTS.md / CLAUDE.md listing the test or lint command to run after changes.",
        },
        "ENV-001" => RuleCopyEn {
            title: "Root manifest syntax",
            fail: "A root manifest (package.json or Cargo.toml) could not be parsed cleanly.",
            pass: "All detected root manifests parse cleanly.",
            remediation: "Fix the JSON/TOML syntax error in the reported root manifest.",
        },
        "ENV-002" => RuleCopyEn {
            title: "Dependency lockfile",
            fail: "No lockfile found for a detected root language ecosystem (Node.js / Rust).",
            pass: "Lockfiles are committed for all detected root ecosystems.",
            remediation: "Generate and commit the lockfile (`npm install` / `pnpm install` / `cargo generate-lockfile`) so agent runs are reproducible.",
        },
        "ENV-003" => RuleCopyEn {
            title: "Package manager consistency",
            fail: "Multiple Node.js package manager lockfiles exist or conflict with `packageManager`.",
            pass: "Node.js lockfiles belong to a single consistent package manager.",
            remediation: "Keep a single lockfile family and align `package.json`'s `packageManager` field with it.",
        },
        "ENV-004" => RuleCopyEn {
            title: "Setup instructions documented",
            fail: "Neither README nor instruction files contain a setup command for each detected language.",
            pass: "Setup commands are documented for all detected languages.",
            remediation: "Document setup commands (e.g. `pnpm install`, `cargo build`) in AGENTS.md or README.md.",
        },
        "ENV-005" => RuleCopyEn {
            title: "Documented scripts & Makefile targets exist",
            fail: "An instruction file references a package.json script or Makefile target that does not exist.",
            pass: "All documented root scripts and Makefile targets exist.",
            remediation: "Update the stale script or target name in your instruction file to match package.json or Makefile.",
        },
        "ENV-006" => RuleCopyEn {
            title: "Documented install manager matches lockfile",
            fail: "An instruction file tells agents to run a different package manager than the committed lockfile.",
            pass: "Documented install commands match the repository's lockfile package manager.",
            remediation: "Replace the mismatched install command in your docs with the package manager that owns the lockfile.",
        },
        "ENV-007" => RuleCopyEn {
            title: "Runtime version pinned",
            fail: "A detected language ecosystem does not pin its runtime version in the repository.",
            pass: "Runtime versions are pinned for all detected languages.",
            remediation: "Add `.nvmrc` / `.node-version` / `engines.node` (Node.js) or `rust-toolchain.toml` / `rust-version` (Rust).",
        },
        "SPC-001" => RuleCopyEn {
            title: "Specification file present",
            fail: "No non-empty specification file found in `spec.md`, `SPEC.md`, `specs/`, or `docs/specs/`.",
            pass: "At least one non-empty specification file exists.",
            remediation: "Create `specs/<feature>.md` (or `spec.md`) with verifiable bullet-point requirements.",
        },
        "SPC-002" => RuleCopyEn {
            title: "Requirement ID declarations",
            fail: "A non-empty specification file declares no requirement IDs (`- **ABC-001** ...`).",
            pass: "Every non-empty specification file declares at least one requirement ID.",
            remediation: "Declare requirements using `- **REQ-001** Description` so changes and tests can trace back to specs.",
        },
        "SPC-003" => RuleCopyEn {
            title: "Unique requirement IDs",
            fail: "The same requirement ID is declared multiple times across specification files.",
            pass: "All requirement IDs are unique across the repository.",
            remediation: "Renumber duplicate requirement IDs and update any references in tests or docs.",
        },
        "SPC-004" => RuleCopyEn {
            title: "Requirement verification bindings",
            fail: "One or more declared requirements have no indented `Verify:` / `Bind:` / `Trace:` binding.",
            pass: "Every declared requirement has a verification binding.",
            remediation: "Add an indented `  - Verify: <command or test>` item directly under each unbound requirement.",
        },
        "VER-001" => RuleCopyEn {
            title: "Test entrypoint configured",
            fail: "Root manifest does not configure a real test entrypoint (`scripts.test` or Cargo `[package]`).",
            pass: "A real test entrypoint is configured in the root manifest.",
            remediation: "Replace placeholder `scripts.test` in `package.json` with a real test runner command.",
        },
        "VER-002" => RuleCopyEn {
            title: "GitHub Actions CI workflow",
            fail: "No valid `.github/workflows/*.yml` CI workflow with non-empty `jobs` was found.",
            pass: "Valid GitHub Actions CI workflow(s) exist with defined jobs.",
            remediation: "Add `.github/workflows/ci.yml` with a test job triggered on `pull_request`.",
        },
        "VER-003" => RuleCopyEn {
            title: "Tests executed in CI",
            fail: "No GitHub Actions workflow step invokes a recognized test command.",
            pass: "At least one CI workflow step executes tests.",
            remediation: "Add a step running `npm test` / `pnpm test` / `cargo test` in your CI workflow.",
        },
        "VER-004" => RuleCopyEn {
            title: "No continue-on-error on test steps",
            fail: "A test step or its parent CI job sets `continue-on-error: true`, hiding test failures.",
            pass: "No test step or parent job sets `continue-on-error: true`.",
            remediation: "Remove `continue-on-error: true` from the test step and parent job so broken PRs fail CI.",
        },
        "VER-005" => RuleCopyEn {
            title: "CI triggered on pull_request",
            fail: "Workflows containing test steps do not trigger on `pull_request`.",
            pass: "At least one test-running CI workflow triggers on `pull_request`.",
            remediation: "Add `pull_request:` under `on:` in your test workflow so agent PRs are gated before merge.",
        },
        "VER-006" => RuleCopyEn {
            title: "No swallowed test failures (pipefail / || true)",
            fail: "A CI test command uses `|| true` or pipes output without `pipefail`, discarding non-zero exit codes.",
            pass: "No CI test step swallows its exit code.",
            remediation: "Remove `|| true` / `|| exit 0`, or set `shell: bash` / `set -o pipefail` before piping test output.",
        },
        "GRD-001" => RuleCopyEn {
            title: "Claude Code settings.json syntax",
            fail: "`.claude/settings.json` is invalid JSON or has non-object `hooks` / `permissions`.",
            pass: "`.claude/settings.json` parses cleanly with valid `hooks` and `permissions` object types.",
            remediation: "Fix JSON syntax in `.claude/settings.json` and ensure `hooks` and `permissions` are JSON objects.",
        },
        "GRD-002" => RuleCopyEn {
            title: "Hook scripts exist as regular files",
            fail: "A command hook in `.claude/settings.json` references a local script that does not exist.",
            pass: "All local scripts referenced by hooks exist as regular files.",
            remediation: "Create and commit the missing hook script or update the hook command path in `.claude/settings.json`.",
        },
        "GRD-003" => RuleCopyEn {
            title: "No wildcard permissions.allow",
            fail: "`permissions.allow` in `.claude/settings.json` grants overly broad shell access (`*`, `Bash`, or `Bash(*)`).",
            pass: "`permissions.allow` contains no wildcard command entries.",
            remediation: "Remove `*` / `Bash` / `Bash(*)` and allow only specific scoped commands like `Bash(cargo test:*)`.",
        },
        "GRD-004" => RuleCopyEn {
            title: "CODEOWNERS defined",
            fail: "No valid CODEOWNERS file (`.github/CODEOWNERS`, `CODEOWNERS`, or `docs/CODEOWNERS`) found.",
            pass: "A CODEOWNERS file defines at least one ownership rule.",
            remediation: "Create `.github/CODEOWNERS` with ownership rules (e.g. `* @your-org/maintainers`) and require review in branch protection.",
        },
        "GRD-005" => RuleCopyEn {
            title: "No permission or sandbox bypass",
            fail: "Shared repository config disables permission prompts or sandboxing (`bypassPermissions` or `danger-full-access`).",
            pass: "Shared agent settings do not disable permission checks or sandboxing.",
            remediation: "Remove `bypassPermissions`, `--dangerously-skip-permissions`, or `danger-full-access` from shared repo settings.",
        },
        "GRD-006" => RuleCopyEn {
            title: "No plaintext secrets in harness files",
            fail: "A potential API key, token, or private key was detected in plaintext inside harness files or CI.",
            pass: "No known plaintext secret patterns were found in scanned harness files.",
            remediation: "Revoke and rotate the leaked credential immediately, remove it from files, and reference `${ENV_VAR}` or `${{ secrets.NAME }}`.",
        },
        "GRD-007" => RuleCopyEn {
            title: "MCP server definitions valid",
            fail: "One or more MCP server configs use deprecated SSE, archived reference packages, or invalid transport fields.",
            pass: "All checked MCP server definitions look valid.",
            remediation: "Use stdio `command` or Streamable HTTP (`\"type\": \"http\"` with https URL) and replace archived reference MCP servers.",
        },
        "GRD-008" => RuleCopyEn {
            title: "CODEOWNERS protects verification & harness files",
            fail: "CODEOWNERS does not cover all CI workflows, instruction files, and agent settings.",
            pass: "CODEOWNERS covers all CI workflows, instruction files, and agent settings.",
            remediation: "Add ownership lines for `/.github/`, `/AGENTS.md`, `/CLAUDE.md`, and `/.claude/` in CODEOWNERS.",
        },
        "LOP-001" => RuleCopyEn {
            title: "Positive max_iterations bound",
            fail: "A loop frame or worker spec does not explicitly declare a positive integer `max_iterations`.",
            pass: "All declared loop frames and workers set a positive integer `max_iterations`.",
            remediation: "Set `max_iterations: 5` (or another positive integer) on every loop frame and worker spec.",
        },
        "LOP-002" => RuleCopyEn {
            title: "Explicit loop exit_condition",
            fail: "One or more `loop_frames` entries omit a non-empty `exit_condition`.",
            pass: "Every `loop_frames` entry declares an explicit `exit_condition`.",
            remediation: "Add a clear `exit_condition` string to each `loop_frames` item specifying when iteration stops.",
        },
        "LOP-003" => RuleCopyEn {
            title: "Human escalation_target defined",
            fail: "One or more `loop_frames` entries omit `escalation_target`.",
            pass: "Every `loop_frames` entry specifies a human `escalation_target`.",
            remediation: "Set `escalation_target` on each `loop_frames` entry so hitting `max_iterations` hands off cleanly to a human.",
        },
        "LOP-004" => RuleCopyEn {
            title: "Worker stuck_threshold bounded",
            fail: "A worker spec omits `stuck_threshold` or sets it higher than `max_iterations`.",
            pass: "All worker specs set `stuck_threshold` as a positive integer <= `max_iterations`.",
            remediation: "Set `stuck_threshold: 2` (<= `max_iterations`) in the worker front matter to stop repetitive failures early.",
        },
        "OBS-001" => RuleCopyEn {
            title: "Loop progress_file destination",
            fail: "One or more `loop_frames` entries omit `progress_file`.",
            pass: "Every `loop_frames` entry declares a `progress_file` path.",
            remediation: "Add `progress_file: .harness/progress/<name>.md` to each `loop_frames` item for auditability.",
        },
        "OBS-002" => RuleCopyEn {
            title: "CI uploads test artifacts",
            fail: "Test CI workflows have no `actions/upload-artifact` step with `with.path`.",
            pass: "A test CI workflow uploads artifacts via `actions/upload-artifact`.",
            remediation: "Add an `actions/upload-artifact@v4` step (`if: always()`) with `with.path` to preserve test logs/reports.",
        },
        "OBS-003" => RuleCopyEn {
            title: "CI writes $GITHUB_STEP_SUMMARY",
            fail: "Test CI workflows do not write a summary to `$GITHUB_STEP_SUMMARY`.",
            pass: "A test CI workflow writes output to `$GITHUB_STEP_SUMMARY`.",
            remediation: "Append a concise test summary to `$GITHUB_STEP_SUMMARY` so PR reviewers can inspect outcomes at a glance.",
        },
        "OBS-004" => RuleCopyEn {
            title: "CI test steps are named",
            fail: "One or more CI test steps have neither `name` nor `id`.",
            pass: "Every CI test step has an explicit `name` or `id`.",
            remediation: "Add `name: Unit tests` (or an `id`) to each CI test step for readable logs and status checks.",
        },
        _ => RuleCopyEn {
            title: "Harness rule",
            fail: "Check failed.",
            pass: "Check passed.",
            remediation: "Review the evidence locations and apply the recommended fix.",
        },
    }
}

/// 43 ルールそれぞれの簡潔な英語タイトルを返す（UI 英語モード用）。
pub fn rule_title_en(id: &str) -> &'static str {
    rule_copy_en(id).title
}

/// 英語 UI 向けのステータス別メッセージと改善案を返す。
pub fn rule_message_en(id: &str, status: Status) -> (&'static str, Option<&'static str>) {
    let c = rule_copy_en(id);
    match status {
        Status::Pass => (c.pass, None),
        Status::Fail => (c.fail, Some(c.remediation)),
        Status::Unknown => (
            "Could not be statically confirmed (unreadable input, symlink, syntax error, or dynamic shell expression).",
            Some(c.remediation),
        ),
        Status::Na => ("Not applicable for this repository layout.", None),
    }
}

/// 各ルールから最も関連の深い CC Harness Studio のビューへディープリンクする先を返す。
pub fn rule_studio_view(id: &str) -> Option<&'static str> {
    match id {
        "CTX-001" | "CTX-002" | "CTX-003" | "CTX-004" | "CTX-005" | "CTX-006" | "CTX-007"
        | "CTX-008" | "CTX-009" | "CTX-010" | "ENV-005" | "ENV-006" => Some("context"),
        "SPC-001" | "SPC-002" | "SPC-003" | "SPC-004" => Some("prose"),
        "GRD-001" | "GRD-002" | "GRD-003" | "GRD-005" => Some("guardrails"),
        "GRD-007" => Some("mcp"),
        "LOP-001" | "LOP-002" | "LOP-003" | "LOP-004" | "OBS-001" => Some("loops"),
        "VER-001" | "VER-002" | "VER-003" | "VER-004" | "VER-005" | "VER-006" => Some("lab"),
        _ => None,
    }
}

/// 全 43 ルールのカタログを正規順序で返す。
pub fn catalog() -> Vec<RuleCatalogItem> {
    RULES
        .iter()
        .map(|r| RuleCatalogItem {
            id: r.id,
            category: r.category.as_str(),
            severity: r.severity.as_str(),
            title_ja: r.title,
            title_en: rule_title_en(r.id),
            studio_view: rule_studio_view(r.id),
        })
        .collect()
}

/// 指定ルール ID のオフライン詳細解説を返す（`harness explain` 相当）。
pub fn explain_rule(id: &str) -> Option<RuleExplanation> {
    let rule = harness_doctor::rules::find(id)?;
    let detail_markdown = harness_doctor::explain::explain(id)?;
    Some(RuleExplanation {
        id: rule.id,
        category: rule.category.as_str(),
        category_label_ja: rule.category.label(),
        category_label_en: category_label_en(rule.category),
        severity: severity_str(rule.severity),
        title_ja: rule.title,
        title_en: rule_title_en(rule.id),
        studio_view: rule_studio_view(rule.id),
        detail_markdown,
        docs_url_ja: DOCS_URL_JA,
        docs_url_en: DOCS_URL_EN,
    })
}

fn severity_str(s: Severity) -> &'static str {
    s.as_str()
}
