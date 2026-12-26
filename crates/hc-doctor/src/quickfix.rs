//! harness-doctor の診断結果に対する安全な Quick Fix（TransactionPlan 生成）。
//!
//! すべての修正案は `hc_core::sandbox` の Allowlist（ハーネス資産のみ）と
//! 事前バリデーションを通した `TransactionPlan` として返し、直接書き込みは一切行わない。

use anyhow::{Context, Result, anyhow, bail};
use harness_doctor::report::{Report, RuleResult, Status};
use hc_core::i18n::tr;
use hc_core::ir::TransactionPlan;
use hc_core::consolidate::consolidated_claude_md;
use hc_core::sandbox::{build_single_file_plan, build_transaction_plan, is_allowed_path, sha256_hex};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// ベースラインファイルの標準保存先（`.harness/**` なので安全境界 Allowlist 内）。
pub const BASELINE_REL_PATH: &str = ".harness/doctor-baseline.json";

/// ルール項目に付与する Quick Fix メタデータ。
#[derive(Debug, Clone, Serialize)]
pub struct QuickFixMeta {
    pub id: String,
    pub label_ja: &'static str,
    pub label_en: &'static str,
    pub target_hint: String,
}

/// 診断結果から適用可能な Quick Fix があるか判定する。
pub fn quickfix_for(result: &RuleResult) -> Option<QuickFixMeta> {
    if result.status != Status::Fail {
        return None;
    }
    let has_allowed_evidence = |path: &str| {
        result.evidence.iter().any(|e| e.path == path) && is_allowed_path(path)
    };
    let any_allowed_evidence = || {
        result
            .evidence
            .iter()
            .any(|e| !e.path.is_empty() && is_allowed_path(&e.path))
    };

    match result.id {
        "CTX-001" => Some(QuickFixMeta {
            id: "doctor:CTX-001".into(),
            label_ja: "AGENTS.md と CLAUDE.md を雛形生成",
            label_en: "Scaffold AGENTS.md & CLAUDE.md",
            target_hint: "AGENTS.md, CLAUDE.md".into(),
        }),
        "CTX-003" if any_allowed_evidence() => Some(QuickFixMeta {
            id: "doctor:CTX-003".into(),
            label_ja: "SKILL.md に name / description front matter を補完",
            label_en: "Add name & description front matter to SKILL.md",
            target_hint: first_allowed_path(result),
        }),
        "CTX-005" => Some(QuickFixMeta {
            id: "doctor:CTX-005".into(),
            label_ja: "CLAUDE.md を @AGENTS.md 参照へ統合",
            label_en: "Consolidate CLAUDE.md to @AGENTS.md",
            target_hint: "CLAUDE.md".into(),
        }),
        "CTX-006" => Some(QuickFixMeta {
            id: "doctor:CTX-006".into(),
            label_ja: "CLAUDE.md 先頭に @AGENTS.md を追記",
            label_en: "Prepend bare @AGENTS.md to CLAUDE.md",
            target_hint: "CLAUDE.md".into(),
        }),
        "CTX-010" => Some(QuickFixMeta {
            id: "doctor:CTX-010".into(),
            label_ja: "指示書に検証コマンド節を追記",
            label_en: "Add verification command section",
            target_hint: "AGENTS.md / CLAUDE.md".into(),
        }),
        "SPC-001" => Some(QuickFixMeta {
            id: "doctor:SPC-001".into(),
            label_ja: "specs/acceptance.md の雛形を生成",
            label_en: "Scaffold specs/acceptance.md",
            target_hint: "specs/acceptance.md".into(),
        }),
        "SPC-002" if any_allowed_evidence() => Some(QuickFixMeta {
            id: "doctor:SPC-002".into(),
            label_ja: "仕様ファイルに要件ID（REQ-001）と Verify を追記",
            label_en: "Append REQ-001 & Verify binding to spec",
            target_hint: first_allowed_path(result),
        }),
        "SPC-004" if any_allowed_evidence() => Some(QuickFixMeta {
            id: "doctor:SPC-004".into(),
            label_ja: "未紐付け要件に Verify 行を挿入",
            label_en: "Insert Verify: lines for unbound requirements",
            target_hint: first_allowed_path(result),
        }),
        "GRD-003" if has_allowed_evidence(".claude/settings.json") => Some(QuickFixMeta {
            id: "doctor:GRD-003".into(),
            label_ja: "permissions.allow から広すぎる許可を削除",
            label_en: "Remove wildcard entries from permissions.allow",
            target_hint: ".claude/settings.json".into(),
        }),
        "GRD-005" if has_allowed_evidence(".claude/settings.json") => Some(QuickFixMeta {
            id: "doctor:GRD-005".into(),
            label_ja: "settings.json の権限バイパス設定を削除",
            label_en: "Remove bypassPermissions from settings.json",
            target_hint: ".claude/settings.json".into(),
        }),
        "LOP-001" if any_allowed_workflow(result) => Some(QuickFixMeta {
            id: "doctor:LOP-001".into(),
            label_ja: "loop_frames に max_iterations: 5 を補完",
            label_en: "Set max_iterations: 5 on loop_frames",
            target_hint: first_allowed_workflow(result),
        }),
        "LOP-002" if any_allowed_workflow(result) => Some(QuickFixMeta {
            id: "doctor:LOP-002".into(),
            label_ja: "loop_frames に exit_condition を補完",
            label_en: "Add exit_condition to loop_frames",
            target_hint: first_allowed_workflow(result),
        }),
        "LOP-003" if any_allowed_workflow(result) => Some(QuickFixMeta {
            id: "doctor:LOP-003".into(),
            label_ja: "loop_frames に escalation_target を補完",
            label_en: "Add escalation_target to loop_frames",
            target_hint: first_allowed_workflow(result),
        }),
        "OBS-001" if any_allowed_workflow(result) => Some(QuickFixMeta {
            id: "doctor:OBS-001".into(),
            label_ja: "loop_frames に progress_file を補完",
            label_en: "Add progress_file to loop_frames",
            target_hint: first_allowed_workflow(result),
        }),
        _ => None,
    }
}

fn first_allowed_path(result: &RuleResult) -> String {
    result
        .evidence
        .iter()
        .find(|e| is_allowed_path(&e.path))
        .map(|e| e.path.clone())
        .unwrap_or_default()
}

fn any_allowed_workflow(result: &RuleResult) -> bool {
    result
        .evidence
        .iter()
        .any(|e| e.path.starts_with(".harness/workflows/") && is_allowed_path(&e.path))
}

fn first_allowed_workflow(result: &RuleResult) -> String {
    result
        .evidence
        .iter()
        .find(|e| e.path.starts_with(".harness/workflows/") && is_allowed_path(&e.path))
        .map(|e| e.path.clone())
        .unwrap_or_default()
}

/// ルール ID に対する `TransactionPlan` を生成する。
pub fn generate_quickfix(
    repo_root: &Path,
    report: &Report,
    rule_id: &str,
) -> Result<TransactionPlan> {
    let clean_id = rule_id.strip_prefix("doctor:").unwrap_or(rule_id);
    let result = report
        .results
        .iter()
        .find(|r| r.id == clean_id)
        .ok_or_else(|| anyhow!("ルール '{clean_id}' が診断結果に見つかりません"))?;

    if result.status != Status::Fail {
        bail!("ルール '{clean_id}' は現在 fail ではないため Quick Fix は不要です");
    }

    match clean_id {
        "CTX-001" => fix_ctx001(repo_root),
        "CTX-003" => fix_ctx003(repo_root, result),
        "CTX-005" => fix_ctx005(repo_root),
        "CTX-006" => fix_ctx006(repo_root),
        "CTX-010" => fix_ctx010(repo_root),
        "SPC-001" => fix_spc001(repo_root),
        "SPC-002" => fix_spc002(repo_root, result),
        "SPC-004" => fix_spc004(repo_root, result),
        "GRD-003" => fix_grd003(repo_root),
        "GRD-005" => fix_grd005(repo_root),
        "LOP-001" => fix_loop_frame_field(repo_root, result, "max_iterations", serde_yaml::Value::Number(5.into())),
        "LOP-002" => fix_loop_frame_field(
            repo_root,
            result,
            "exit_condition",
            serde_yaml::Value::String("All tests and verification gates pass".into()),
        ),
        "LOP-003" => fix_loop_frame_field(
            repo_root,
            result,
            "escalation_target",
            serde_yaml::Value::String("Human reviewer (attach failing logs and diff)".into()),
        ),
        "OBS-001" => fix_loop_frame_field(
            repo_root,
            result,
            "progress_file",
            serde_yaml::Value::String(".harness/progress/workflow.md".into()),
        ),
        other => bail!("ルール '{other}' の自動 Quick Fix は提供されていません。修正プロンプトまたはインライン編集を利用してください。"),
    }
}

/// 現在の診断結果で自動修正可能なすべてのルールを 1 つの横断 `TransactionPlan` に統合する。
///
/// 同一ファイルに複数ルールが当たる場合（例: `GRD-003` + `GRD-005` の `.claude/settings.json` や
/// `LOP-001..003` + `OBS-001` の `.harness/workflows/*.md`）は、インメモリの一時オーバーレイ上で
/// 順次合成し、欠落なく最終差分を構築する。
pub fn generate_fix_all_plan(repo_root: &Path, report: &Report) -> Result<TransactionPlan> {
    let fixable: Vec<&RuleResult> = report
        .results
        .iter()
        .filter(|r| quickfix_for(r).is_some())
        .collect();
    if fixable.is_empty() {
        bail!("自動 Quick Fix 対象のルールはありません");
    }

    // 同一ファイルへの連続修正を合成するため、まず既存リポジトリのコピーなしに
    // 個別プランの変更を順次合成する（同一ファイルは前の出力を適用した仮想ディレクトリで再生成する）
    let mut overlay: BTreeMap<String, String> = BTreeMap::new();
    let mut applied_ids: Vec<&str> = Vec::new();

    for rule in &fixable {
        let single_plan = if let Ok(p) = generate_quickfix_with_overlay(repo_root, &overlay, report, rule.id) {
            p
        } else {
            continue;
        };
        for ch in single_plan.changes {
            overlay.insert(ch.rel_path, ch.new_content);
        }
        applied_ids.push(rule.id);
    }

    if overlay.is_empty() {
        bail!("自動修正可能な変更を生成できませんでした");
    }

    let writes: Vec<(String, String)> = overlay.into_iter().collect();
    let summary = applied_ids.join(", ");
    build_transaction_plan(
        repo_root,
        format!("Doctor Fix All ({} rules): {summary}", applied_ids.len()),
        format!("安全境界内の自動修正可能なルールを一括修正します: {summary}"),
        writes,
    )
}

fn read_with_overlay(repo_root: &Path, overlay: &BTreeMap<String, String>, rel: &str) -> Option<String> {
    if let Some(v) = overlay.get(rel) {
        return Some(v.clone());
    }
    fs::read_to_string(repo_root.join(rel)).ok()
}

fn generate_quickfix_with_overlay(
    repo_root: &Path,
    overlay: &BTreeMap<String, String>,
    report: &Report,
    rule_id: &str,
) -> Result<TransactionPlan> {
    // すでにオーバーレイに載っている対象ファイルがあれば、一時的にそこを読み込んで合成する
    let clean = rule_id.strip_prefix("doctor:").unwrap_or(rule_id);
    match clean {
        "GRD-003" => fix_grd003_from(repo_root, overlay),
        "GRD-005" => fix_grd005_from(repo_root, overlay),
        "LOP-001" => {
            let result = report.results.iter().find(|r| r.id == "LOP-001").ok_or_else(|| anyhow!("missing"))?;
            fix_loop_frame_field_from(repo_root, overlay, result, "max_iterations", serde_yaml::Value::Number(5.into()))
        }
        "LOP-002" => {
            let result = report.results.iter().find(|r| r.id == "LOP-002").ok_or_else(|| anyhow!("missing"))?;
            fix_loop_frame_field_from(
                repo_root,
                overlay,
                result,
                "exit_condition",
                serde_yaml::Value::String("All tests and verification gates pass".into()),
            )
        }
        "LOP-003" => {
            let result = report.results.iter().find(|r| r.id == "LOP-003").ok_or_else(|| anyhow!("missing"))?;
            fix_loop_frame_field_from(
                repo_root,
                overlay,
                result,
                "escalation_target",
                serde_yaml::Value::String("Human reviewer (attach failing logs and diff)".into()),
            )
        }
        "OBS-001" => {
            let result = report.results.iter().find(|r| r.id == "OBS-001").ok_or_else(|| anyhow!("missing"))?;
            fix_loop_frame_field_from(
                repo_root,
                overlay,
                result,
                "progress_file",
                serde_yaml::Value::String(".harness/progress/workflow.md".into()),
            )
        }
        "CTX-006" => {
            if let Some(existing) = overlay.get("CLAUDE.md")
                && existing.contains("@AGENTS.md")
            {
                bail!("already fixed in overlay");
            }
            generate_quickfix(repo_root, report, clean)
        }
        "CTX-010" => {
            if let Some(existing) = overlay.get("AGENTS.md")
                && existing.contains("## Verification")
            {
                bail!("already fixed in overlay");
            }
            generate_quickfix(repo_root, report, clean)
        }
        _ => generate_quickfix(repo_root, report, clean),
    }
}

/// 現在の診断レポートを `.harness/doctor-baseline.json` へ保存する `TransactionPlan` を作る。
pub fn build_save_baseline_plan(repo_root: &Path, report: &Report) -> Result<TransactionPlan> {
    let json = harness_doctor::render::json(report);
    build_single_file_plan(
        repo_root,
        BASELINE_REL_PATH,
        json,
        "Harness Doctor ベースラインを保存 (.harness/doctor-baseline.json)",
    )
}

/// リポジトリのルートマニフェストから代表的なテスト・ビルドコマンドを推定する。
fn detect_verify_commands(repo_root: &Path) -> (String, String) {
    let has_cargo = repo_root.join("Cargo.toml").is_file();
    let pkg_path = repo_root.join("package.json");
    let has_pkg = pkg_path.is_file();

    let mut setup_cmds = Vec::new();
    let mut verify_cmds = Vec::new();

    if has_cargo {
        setup_cmds.push("cargo build".to_string());
        verify_cmds.push("cargo test".to_string());
    }
    if has_pkg {
        let runner = if repo_root.join("pnpm-lock.yaml").is_file() {
            "pnpm"
        } else if repo_root.join("yarn.lock").is_file() {
            "yarn"
        } else if repo_root.join("bun.lock").is_file() || repo_root.join("bun.lockb").is_file() {
            "bun"
        } else {
            "npm"
        };
        setup_cmds.push(format!("{runner} install"));
        // package.json に scripts.test があればそれを使う
        let has_test_script = fs::read_to_string(&pkg_path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.get("scripts")?.get("test")?.as_str().map(str::to_string))
            .is_some_and(|t| !t.trim().is_empty() && !t.contains("no test specified"));
        if has_test_script || !has_cargo {
            verify_cmds.push(format!("{runner} test"));
        }
    }

    if setup_cmds.is_empty() {
        setup_cmds.push("# Add your install/setup command here".to_string());
    }
    if verify_cmds.is_empty() {
        verify_cmds.push("npm test".to_string());
    }

    (setup_cmds.join("\n"), verify_cmds.join("\n"))
}

fn fix_ctx001(repo_root: &Path) -> Result<TransactionPlan> {
    let repo_name = repo_root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repository");
    let (setup_cmds, verify_cmds) = detect_verify_commands(repo_root);
    let agents_md = format!(
        "# {repo_name} — Agent Instructions\n\n\
         ## Setup\n\n\
         ```sh\n\
         {setup_cmds}\n\
         ```\n\n\
         ## Verification\n\n\
         Run the verification suite after every change:\n\n\
         ```sh\n\
         {verify_cmds}\n\
         ```\n\n\
         ## Working Conventions\n\n\
         - Keep diffs focused and preserve existing interfaces unless a change is required.\n\
         - Never commit secrets, credentials, or `.env` files.\n"
    );
    let mut writes = vec![("AGENTS.md".to_string(), agents_md)];
    if !repo_root.join("CLAUDE.md").exists() {
        writes.push(("CLAUDE.md".to_string(), "@AGENTS.md\n".to_string()));
    }
    build_transaction_plan(
        repo_root,
        "Doctor Quick Fix [CTX-001]: AGENTS.md / CLAUDE.md を作成",
        "AI エージェント向け指示書の雛形と検証コマンドを作成します。",
        writes,
    )
}

fn fix_ctx003(repo_root: &Path, result: &RuleResult) -> Result<TransactionPlan> {
    let mut paths: Vec<String> = result
        .evidence
        .iter()
        .filter(|e| is_allowed_path(&e.path))
        .map(|e| e.path.clone())
        .collect();
    paths.sort();
    paths.dedup();

    let mut writes = Vec::new();
    for rel_path in paths {
        let full = repo_root.join(&rel_path);
        let existing = fs::read_to_string(&full)
            .with_context(|| format!("{rel_path} の読み込みに失敗"))?;
        let skill_dir = Path::new(&rel_path)
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("custom-skill");

        let next = if let Some(rest) = existing.strip_prefix("---\n") {
            if let Some(end_pos) = rest.find("\n---") {
                let yaml_str = &rest[..end_pos];
                let body = &rest[end_pos + "\n---".len()..];
                let mut map = serde_yaml::from_str::<serde_yaml::Mapping>(yaml_str).unwrap_or_default();
                let name_k = serde_yaml::Value::String("name".into());
                let desc_k = serde_yaml::Value::String("description".into());
                let missing_name = map
                    .get(&name_k)
                    .and_then(|v| v.as_str())
                    .is_none_or(|s| s.trim().is_empty());
                let missing_desc = map
                    .get(&desc_k)
                    .and_then(|v| v.as_str())
                    .is_none_or(|s| s.trim().is_empty());
                if missing_name {
                    map.insert(name_k, serde_yaml::Value::String(skill_dir.to_string()));
                }
                if missing_desc {
                    map.insert(
                        desc_k,
                        serde_yaml::Value::String(format!("Workflow skill for {skill_dir}")),
                    );
                }
                let yaml_out = serde_yaml::to_string(&map)?;
                let yaml_out = yaml_out.strip_prefix("---\n").unwrap_or(&yaml_out);
                format!("---\n{yaml_out}---{body}")
            } else {
                format!(
                    "---\nname: {skill_dir}\ndescription: Workflow skill for {skill_dir}\n---\n\n{}",
                    existing.trim_start_matches("---").trim_start()
                )
            }
        } else {
            format!("---\nname: {skill_dir}\ndescription: Workflow skill for {skill_dir}\n---\n\n{existing}")
        };
        writes.push((rel_path, next));
    }

    if writes.is_empty() {
        bail!("修正可能な SKILL.md が見つかりませんでした");
    }

    build_transaction_plan(
        repo_root,
        "Doctor Quick Fix [CTX-003]: SKILL.md の front matter を補完",
        "各 SKILL.md に必須の name と description を補完します。",
        writes,
    )
}

fn fix_ctx005(repo_root: &Path) -> Result<TransactionPlan> {
    let agents_path = repo_root.join("AGENTS.md");
    if !agents_path.is_file() {
        bail!("AGENTS.md が存在しないため統合できません");
    }
    // AGENTS.md にない記述は、統合後の CLAUDE.md に残す
    let agents = fs::read_to_string(&agents_path).context("AGENTS.md の読み込みに失敗")?;
    let claude =
        fs::read_to_string(repo_root.join("CLAUDE.md")).context("CLAUDE.md の読み込みに失敗")?;
    let next = consolidated_claude_md(
        &agents,
        &claude,
        "<!-- Claude Code 固有の指示がある場合はここに差分のみ追記してください -->\n",
    );
    build_single_file_plan(
        repo_root,
        "CLAUDE.md",
        next,
        "Doctor Quick Fix [CTX-005]: CLAUDE.md を @AGENTS.md 参照へ統合",
    )
}

fn fix_ctx006(repo_root: &Path) -> Result<TransactionPlan> {
    let claude_path = repo_root.join("CLAUDE.md");
    let existing = fs::read_to_string(&claude_path).unwrap_or_default();
    let trimmed = existing.trim_start();
    let next = if trimmed.is_empty() {
        "@AGENTS.md\n".to_string()
    } else if let Some(after_open) = existing.strip_prefix("---\n") {
        // YAML front matter がある場合は閉じ `---` の直後に挿入する
        if let Some(end_idx) = after_open.find("\n---\n") {
            let split_at = 4 + end_idx + "\n---\n".len();
            format!("{}\n@AGENTS.md\n\n{}", &existing[..split_at], existing[split_at..].trim_start())
        } else {
            format!("@AGENTS.md\n\n{existing}")
        }
    } else {
        format!("@AGENTS.md\n\n{existing}")
    };
    build_single_file_plan(
        repo_root,
        "CLAUDE.md",
        next,
        "Doctor Quick Fix [CTX-006]: CLAUDE.md に @AGENTS.md 読み込みを追加",
    )
}

fn fix_ctx010(repo_root: &Path) -> Result<TransactionPlan> {
    let target = if repo_root.join("AGENTS.md").is_file() {
        "AGENTS.md"
    } else if repo_root.join("CLAUDE.md").is_file() {
        "CLAUDE.md"
    } else {
        "AGENTS.md"
    };
    let existing = fs::read_to_string(repo_root.join(target)).unwrap_or_default();
    let (_, verify_cmds) = detect_verify_commands(repo_root);
    let sep = if existing.is_empty() || existing.ends_with("\n\n") {
        ""
    } else if existing.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let next = format!(
        "{existing}{sep}## Verification\n\n\
         Run tests before finishing any task:\n\n\
         ```sh\n\
         {verify_cmds}\n\
         ```\n"
    );
    build_single_file_plan(
        repo_root,
        target,
        next,
        format!("Doctor Quick Fix [CTX-010]: {target} に検証コマンドを追記"),
    )
}

fn fix_spc001(repo_root: &Path) -> Result<TransactionPlan> {
    let (_, verify_cmds) = detect_verify_commands(repo_root);
    let first_cmd = verify_cmds.lines().next().unwrap_or("npm test");
    let content = [
        "# Acceptance Specification",
        "",
        "Verifiable requirements for autonomous implementation and review.",
        "",
        "## Requirements",
        "",
        "- **REQ-001** Core functionality builds and passes the automated test suite without regressions.",
        &format!("  - Verify: `{first_cmd}`"),
        "",
    ]
    .join("\n");
    build_single_file_plan(
        repo_root,
        "specs/acceptance.md",
        content,
        "Doctor Quick Fix [SPC-001]: specs/acceptance.md を作成",
    )
}

fn fix_spc002(repo_root: &Path, result: &RuleResult) -> Result<TransactionPlan> {
    let (_, verify_cmds) = detect_verify_commands(repo_root);
    let first_cmd = verify_cmds.lines().next().unwrap_or("npm test");
    let mut writes = Vec::new();
    let mut seq = 1usize;

    for ev in &result.evidence {
        if !is_allowed_path(&ev.path) {
            continue;
        }
        let full = repo_root.join(&ev.path);
        let existing = fs::read_to_string(&full)
            .with_context(|| format!("{} の読み込みに失敗", ev.path))?;
        let sep = if existing.ends_with("\n\n") {
            ""
        } else if existing.ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        };
        let next = format!(
            "{existing}{sep}## Requirements\n\n- **REQ-{seq:03}** Describe the verifiable requirement for this specification.\n  - Verify: `{first_cmd}`\n"
        );
        seq += 1;
        writes.push((ev.path.clone(), next));
    }

    if writes.is_empty() {
        bail!("安全境界内で修正可能な仕様ファイルが見つかりませんでした");
    }

    build_transaction_plan(
        repo_root,
        "Doctor Quick Fix [SPC-002]: 仕様ファイルに要件ID宣言を追加",
        "要件ID（- **REQ-001**）と Verify 紐付けを追記します。",
        writes,
    )
}

fn fix_spc004(repo_root: &Path, result: &RuleResult) -> Result<TransactionPlan> {
    let (_, verify_cmds) = detect_verify_commands(repo_root);
    let first_cmd = verify_cmds.lines().next().unwrap_or("npm test");

    // ファイルごとに未紐付け行番号（1-based）を集約する
    let mut by_file: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for ev in &result.evidence {
        if is_allowed_path(&ev.path)
            && let Some(line) = ev.line
        {
            by_file.entry(ev.path.clone()).or_default().push(line);
        }
    }

    let mut writes = Vec::new();
    for (rel_path, mut line_nums) in by_file {
        let full = repo_root.join(&rel_path);
        let existing = fs::read_to_string(&full)
            .with_context(|| format!("{rel_path} の読み込みに失敗"))?;
        let trailing_nl = existing.ends_with('\n');
        let mut lines: Vec<String> = existing.lines().map(String::from).collect();

        line_nums.sort_unstable();
        line_nums.dedup();
        // 下の行から挿入することで、上側の行番号がずれないようにする
        for line_no in line_nums.into_iter().rev() {
            if line_no >= 1 && line_no <= lines.len() {
                let indent: String = lines[line_no - 1]
                    .chars()
                    .take_while(|c| *c == ' ' || *c == '\t')
                    .collect();
                lines.insert(line_no, format!("{indent}  - Verify: `{first_cmd}`"));
            }
        }
        let mut next = lines.join("\n");
        if trailing_nl || !next.ends_with('\n') {
            next.push('\n');
        }
        writes.push((rel_path, next));
    }

    if writes.is_empty() {
        bail!("安全境界内で修正可能な要件宣言が見つかりませんでした");
    }

    build_transaction_plan(
        repo_root,
        "Doctor Quick Fix [SPC-004]: 要件に Verify 紐付けを挿入",
        "未紐付けの要件IDの直下に Verify 行を挿入します。",
        writes,
    )
}

fn fix_grd003(repo_root: &Path) -> Result<TransactionPlan> {
    fix_grd003_from(repo_root, &BTreeMap::new())
}

fn fix_grd003_from(repo_root: &Path, overlay: &BTreeMap<String, String>) -> Result<TransactionPlan> {
    let rel = ".claude/settings.json";
    let raw = read_with_overlay(repo_root, overlay, rel)
        .ok_or_else(|| anyhow!("{rel} の読み込みに失敗"))?;
    let mut root: serde_json::Value =
        serde_json::from_str(&raw).context(".claude/settings.json の JSON 解析に失敗")?;

    let allow = root
        .get_mut("permissions")
        .and_then(|p| p.get_mut("allow"))
        .and_then(|a| a.as_array_mut())
        .ok_or_else(|| anyhow!("permissions.allow 配列が見つかりません"))?;

    let before = allow.len();
    allow.retain(|item| {
        !item
            .as_str()
            .is_some_and(|s| matches!(s.trim(), "*" | "Bash" | "Bash(*)"))
    });
    if allow.len() == before {
        bail!("削除対象の広すぎる許可は見つかりませんでした");
    }

    let formatted = format!("{}\n", serde_json::to_string_pretty(&root)?);
    build_single_file_plan(
        repo_root,
        rel,
        formatted,
        "Doctor Quick Fix [GRD-003]: permissions.allow から広すぎる許可を削除",
    )
}

fn fix_grd005(repo_root: &Path) -> Result<TransactionPlan> {
    fix_grd005_from(repo_root, &BTreeMap::new())
}

fn fix_grd005_from(repo_root: &Path, overlay: &BTreeMap<String, String>) -> Result<TransactionPlan> {
    let rel = ".claude/settings.json";
    let raw = read_with_overlay(repo_root, overlay, rel)
        .ok_or_else(|| anyhow!("{rel} の読み込みに失敗"))?;
    let mut root: serde_json::Value =
        serde_json::from_str(&raw).context(".claude/settings.json の JSON 解析に失敗")?;

    let mut changed = false;
    if let Some(perms) = root.get_mut("permissions").and_then(|p| p.as_object_mut())
        && perms.get("defaultMode").and_then(|v| v.as_str()) == Some("bypassPermissions")
    {
        perms.remove("defaultMode");
        changed = true;
    }
    if let Some(hooks) = root.get_mut("hooks").and_then(|h| h.as_object_mut()) {
        for groups in hooks.values_mut() {
            if let Some(arr) = groups.as_array_mut() {
                for group in arr {
                    if let Some(list) = group.get_mut("hooks").and_then(|h| h.as_array_mut()) {
                        for hook in list {
                            if let Some(cmd) = hook.get("command").and_then(|c| c.as_str()) {
                                let cleaned: Vec<&str> = cmd
                                    .split_whitespace()
                                    .filter(|t| {
                                        !matches!(
                                            *t,
                                            "--dangerously-skip-permissions"
                                                | "--dangerously-bypass-approvals-and-sandbox"
                                        )
                                    })
                                    .collect();
                                let next_cmd = cleaned.join(" ");
                                if next_cmd != cmd {
                                    hook["command"] = serde_json::Value::String(next_cmd);
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !changed {
        bail!(".claude/settings.json 内に自動修正可能なバイパス設定が見つかりませんでした（.codex/config.toml は手動で確認してください）");
    }

    let formatted = format!("{}\n", serde_json::to_string_pretty(&root)?);
    build_single_file_plan(
        repo_root,
        rel,
        formatted,
        "Doctor Quick Fix [GRD-005]: 権限バイパス設定を削除",
    )
}

/// `.harness/workflows/*.md` の YAML front matter 内の `loop_frames` 要素に不足フィールドを補完する。
fn fix_loop_frame_field(
    repo_root: &Path,
    result: &RuleResult,
    key: &str,
    default_value: serde_yaml::Value,
) -> Result<TransactionPlan> {
    fix_loop_frame_field_from(repo_root, &BTreeMap::new(), result, key, default_value)
}

fn fix_loop_frame_field_from(
    repo_root: &Path,
    overlay: &BTreeMap<String, String>,
    result: &RuleResult,
    key: &str,
    default_value: serde_yaml::Value,
) -> Result<TransactionPlan> {
    let mut files: Vec<String> = result
        .evidence
        .iter()
        .filter(|e| e.path.starts_with(".harness/workflows/") && is_allowed_path(&e.path))
        .map(|e| e.path.clone())
        .collect();
    files.sort();
    files.dedup();

    let mut writes = Vec::new();
    for rel_path in files {
        let raw = read_with_overlay(repo_root, overlay, &rel_path)
            .ok_or_else(|| anyhow!("{rel_path} の読み込みに失敗"))?;

        let Some(rest) = raw.strip_prefix("---\n") else {
            continue;
        };
        let Some(end_pos) = rest.find("\n---") else {
            continue;
        };
        let yaml_str = &rest[..end_pos];
        let body = &rest[end_pos + "\n---".len()..];

        let mut doc: serde_yaml::Value =
            serde_yaml::from_str(yaml_str).with_context(|| format!("{rel_path} の front matter 解析に失敗"))?;

        let mut modified = false;
        if let Some(frames) = doc
            .as_mapping_mut()
            .and_then(|m| m.get_mut(serde_yaml::Value::String("loop_frames".into())))
            .and_then(|v| v.as_sequence_mut())
        {
            for frame in frames.iter_mut() {
                if let Some(map) = frame.as_mapping_mut() {
                    let k = serde_yaml::Value::String(key.into());
                    let needs_fill = match map.get(&k) {
                        None | Some(serde_yaml::Value::Null) => true,
                        Some(serde_yaml::Value::String(s)) => s.trim().is_empty(),
                        Some(serde_yaml::Value::Number(n)) if key == "max_iterations" => {
                            n.as_i64().is_none_or(|v| v <= 0)
                        }
                        _ => false,
                    };
                    if needs_fill {
                        map.insert(k, default_value.clone());
                        modified = true;
                    }
                }
            }
        }

        if modified {
            let new_yaml = serde_yaml::to_string(&doc)?;
            let new_yaml = new_yaml.strip_prefix("---\n").unwrap_or(&new_yaml);
            let next = format!("---\n{new_yaml}---{body}");
            writes.push((rel_path, next));
        }
    }

    if writes.is_empty() {
        bail!("補完対象の .harness/workflows/*.md が見つかりませんでした");
    }

    build_transaction_plan(
        repo_root,
        format!("Doctor Quick Fix [{}]: loop_frames に `{key}` を補完", result.id),
        format!("未設定の loop_frames 要素に `{key}` を設定します。"),
        writes,
    )
}

/// 初期 Auto 候補（`LOP-001` 単一フレーム局所補完）の除外理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Lop001AutoRejection {
    MultiFrameOrMissingFrame,
    ExistingValueChange,
    OtherFieldsMissing,
    LimitMismatch,
    UnpatchableFormat,
}

/// 適用なしで試算した単一ファイルの Auto 候補。
#[derive(Debug, Clone, Serialize)]
pub struct AutoDraft {
    pub path: String,
    pub before_sha256: String,
    pub after_sha256: String,
    pub plan: TransactionPlan,
}

/// `LOP-001` に対し、コメントや書式を保った単一ファイル局所補完プランを適用なしで試算する。
///
/// 以下の条件をすべて満たす場合のみ `Ok(Ok(draft))` を返す:
/// 1. `.harness/workflows/` 配下かつ安全境界 Allowlist 内の通常ファイルである
/// 2. YAML front matter の `loop_frames` が既存の単一フレーム（1件）である
/// 3. `max_iterations` キーが存在せず（既存値の変更ではない）、`exit_condition` と `escalation_target` が空でない
/// 4. 説明・引き継ぎ条件・本文に既定値 `5` と矛盾する反復上限の記載がない
/// 5. コメントや他行の書式を変えずに `max_iterations: 5` を局所挿入でき、再パースでも他キーが不変である
pub fn plan_lop001_auto_single_file(
    repo_root: &Path,
    rel_path: &str,
) -> Result<std::result::Result<AutoDraft, Lop001AutoRejection>> {
    if !rel_path.starts_with(".harness/workflows/") || !is_allowed_path(rel_path) {
        return Ok(Err(Lop001AutoRejection::UnpatchableFormat));
    }
    let full = repo_root.join(rel_path);
    let raw = fs::read_to_string(&full).with_context(|| format!("{rel_path} の読み込みに失敗"))?;

    let (eol, yaml_str, body) = match split_front_matter(&raw) {
        Some(parts) => parts,
        None => return Ok(Err(Lop001AutoRejection::UnpatchableFormat)),
    };

    let Ok(doc) = serde_yaml::from_str::<serde_yaml::Value>(yaml_str) else {
        return Ok(Err(Lop001AutoRejection::UnpatchableFormat));
    };

    let Some(frames) = doc
        .as_mapping()
        .and_then(|m| m.get(serde_yaml::Value::String("loop_frames".into())))
        .and_then(|v| v.as_sequence())
    else {
        return Ok(Err(Lop001AutoRejection::MultiFrameOrMissingFrame));
    };

    if frames.len() != 1 {
        return Ok(Err(Lop001AutoRejection::MultiFrameOrMissingFrame));
    }

    let Some(frame) = frames[0].as_mapping() else {
        return Ok(Err(Lop001AutoRejection::MultiFrameOrMissingFrame));
    };

    let max_key = serde_yaml::Value::String("max_iterations".into());
    if frame.contains_key(&max_key) {
        return Ok(Err(Lop001AutoRejection::ExistingValueChange));
    }

    let non_empty_str = |k: &str| {
        frame
            .get(serde_yaml::Value::String(k.into()))
            .and_then(|v| v.as_str())
            .map(str::trim)
            .is_some_and(|s| !s.is_empty())
    };
    if !non_empty_str("exit_condition") || !non_empty_str("escalation_target") {
        return Ok(Err(Lop001AutoRejection::OtherFieldsMissing));
    }

    // 説明・ラベル・引き継ぎ条件・終了条件・本文に記載された反復上限と既定値 5 の整合を確認する。
    let mut texts: Vec<&str> = Vec::new();
    if let Some(s) = doc
        .as_mapping()
        .and_then(|m| m.get(serde_yaml::Value::String("description".into())))
        .and_then(|v| v.as_str())
    {
        texts.push(s);
    }
    for k in ["label", "exit_condition", "escalation_target"] {
        if let Some(s) = frame
            .get(serde_yaml::Value::String(k.into()))
            .and_then(|v| v.as_str())
        {
            texts.push(s);
        }
    }
    texts.push(body);

    for text in texts {
        if extract_mentioned_limits(text).into_iter().any(|n| n != 5) {
            return Ok(Err(Lop001AutoRejection::LimitMismatch));
        }
    }

    let Some(patched_yaml) = insert_max_iterations_locally(yaml_str, eol) else {
        return Ok(Err(Lop001AutoRejection::UnpatchableFormat));
    };

    // 再パースし、`max_iterations: 5` 以外の YAML 構造が完全に一致することを検証する。
    let Ok(mut patched_doc) = serde_yaml::from_str::<serde_yaml::Value>(&patched_yaml) else {
        return Ok(Err(Lop001AutoRejection::UnpatchableFormat));
    };
    let inserted_ok = patched_doc
        .as_mapping_mut()
        .and_then(|m| m.get_mut(serde_yaml::Value::String("loop_frames".into())))
        .and_then(|v| v.as_sequence_mut())
        .and_then(|seq| (seq.len() == 1).then(|| seq[0].as_mapping_mut()).flatten())
        .and_then(|map| map.remove(&max_key))
        .and_then(|v| v.as_i64())
        == Some(5);

    if !inserted_ok || patched_doc != doc {
        return Ok(Err(Lop001AutoRejection::UnpatchableFormat));
    }

    let next = format!("---{eol}{patched_yaml}{eol}---{body}");
    let before_sha256 = sha256_hex(raw.as_bytes());
    let after_sha256 = sha256_hex(next.as_bytes());
    let title = format!(
        "Doctor Quick Fix [LOP-001]: {} {}",
        rel_path,
        tr("に max_iterations: 5 を補完", "add max_iterations: 5")
    );
    let plan = build_single_file_plan(repo_root, rel_path, next, title)?;

    Ok(Ok(AutoDraft {
        path: rel_path.to_string(),
        before_sha256,
        after_sha256,
        plan,
    }))
}

/// 適用後の単一フレームワークフローが `max_iterations == expected` を持つか検証する。
pub fn verify_lop001_single_frame_limit(
    repo_root: &Path,
    rel_path: &str,
    expected: i64,
) -> Result<bool> {
    let raw = fs::read_to_string(repo_root.join(rel_path))
        .with_context(|| format!("{rel_path} の読み込みに失敗"))?;
    let Some((_, yaml_str, _)) = split_front_matter(&raw) else {
        return Ok(false);
    };
    let Ok(doc) = serde_yaml::from_str::<serde_yaml::Value>(yaml_str) else {
        return Ok(false);
    };
    let max_iter = doc
        .as_mapping()
        .and_then(|m| m.get(serde_yaml::Value::String("loop_frames".into())))
        .and_then(|v| v.as_sequence())
        .filter(|seq| seq.len() == 1)
        .and_then(|seq| seq[0].as_mapping())
        .and_then(|map| map.get(serde_yaml::Value::String("max_iterations".into())))
        .and_then(|v| v.as_i64());
    Ok(max_iter == Some(expected))
}

/// Auto で統合した後の `CLAUDE.md`。元の指示以外を足さないよう、参照だけにする。
const CTX005_AUTO_CONTENT: &str = "@AGENTS.md\n";

/// Claude Code が展開する `@` 参照の最大段数（<https://code.claude.com/docs/en/memory> の "four hops"）。
const MAX_IMPORT_HOPS: usize = 4;

/// 参照の展開で読むファイル数の上限。超えたら検証できないものとして扱う。
const MAX_IMPORT_VISITS: usize = 200;

/// Auto 候補（`CTX-005` 完全一致のルート指示書の統合）の除外理由。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ctx005AutoRejection {
    /// 2 ファイルがバイト単位で一致しない（空白や front matter だけの違いも含む）
    ContentMismatch,
    /// 循環・段数超過・未解決などで、展開後の指示が保たれると確認できない
    ImportsNotPreserved,
    /// 通常ファイルではない、または本文がない
    UnsupportedFile,
}

/// `CTX-005` に対し、`CLAUDE.md` を `@AGENTS.md` だけにする統合プランを適用なしで試算する。
///
/// 以下の条件をすべて満たす場合のみ `Ok(Ok(draft))` を返す:
/// 1. ルートの `AGENTS.md` と `CLAUDE.md` がどちらも通常ファイルで、本文がある
/// 2. 2 ファイルの内容がバイト単位で完全に一致する
/// 3. 参照が 1 段深くなっても、循環や段数超過がなく同じ内容へ展開される
pub fn plan_ctx005_auto_exact_match(
    repo_root: &Path,
) -> Result<std::result::Result<AutoDraft, Ctx005AutoRejection>> {
    for rel in ["AGENTS.md", "CLAUDE.md"] {
        let meta = fs::symlink_metadata(repo_root.join(rel))
            .with_context(|| format!("{rel} の読み込みに失敗"))?;
        if !meta.is_file() {
            return Ok(Err(Ctx005AutoRejection::UnsupportedFile));
        }
    }
    let agents = fs::read(repo_root.join("AGENTS.md")).context("AGENTS.md の読み込みに失敗")?;
    let claude = fs::read(repo_root.join("CLAUDE.md")).context("CLAUDE.md の読み込みに失敗")?;
    if agents != claude {
        return Ok(Err(Ctx005AutoRejection::ContentMismatch));
    }
    if agents.trim_ascii().is_empty() {
        return Ok(Err(Ctx005AutoRejection::UnsupportedFile));
    }
    if !agents_import_preserves_instructions(repo_root) {
        return Ok(Err(Ctx005AutoRejection::ImportsNotPreserved));
    }

    let title = format!(
        "Doctor Quick Fix [CTX-005]: {}",
        tr(
            "AGENTS.md と完全一致する CLAUDE.md を @AGENTS.md 参照へ統合",
            "replace CLAUDE.md, identical to AGENTS.md, with an @AGENTS.md import"
        )
    );
    let plan = build_single_file_plan(repo_root, "CLAUDE.md", CTX005_AUTO_CONTENT.into(), title)?;
    Ok(Ok(AutoDraft {
        path: "CLAUDE.md".into(),
        before_sha256: sha256_hex(&claude),
        after_sha256: sha256_hex(CTX005_AUTO_CONTENT.as_bytes()),
        plan,
    }))
}

/// 適用後の `CLAUDE.md` が、統合前と同じ指示へ展開されるか検証する。
/// 統合前は 2 ファイルが一致していたので、`AGENTS.md` は統合前の `CLAUDE.md` と同じハッシュでなければならない。
pub fn verify_ctx005_consolidated(repo_root: &Path, original_sha256: &str) -> Result<bool> {
    let claude = fs::read(repo_root.join("CLAUDE.md")).context("CLAUDE.md の読み込みに失敗")?;
    let agents = fs::read(repo_root.join("AGENTS.md")).context("AGENTS.md の読み込みに失敗")?;
    Ok(claude == CTX005_AUTO_CONTENT.as_bytes()
        && sha256_hex(&agents) == original_sha256
        && agents_import_preserves_instructions(repo_root))
}

/// `CLAUDE.md` から `AGENTS.md` を参照しても、直接書いた場合と同じ内容が読み込まれるか。
fn agents_import_preserves_instructions(repo_root: &Path) -> bool {
    // 読み込みの除外設定があると、参照した AGENTS.md が読まれない可能性がある
    for rel in [".claude/settings.json", ".claude/settings.local.json"] {
        let path = repo_root.join(rel);
        if !path.exists() {
            continue;
        }
        let excludes_configured = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
            .is_none_or(|v| v.get("claudeMdExcludes").is_some());
        if excludes_configured {
            return false;
        }
    }
    let Ok(root) = repo_root.canonicalize() else {
        return false;
    };
    let mut stack = vec![root.join("CLAUDE.md")];
    let mut visits = 0;
    imports_are_safe(&root, &root.join("AGENTS.md"), &mut stack, &mut visits)
}

/// `file` 以下の `@` 参照が、循環・段数超過・未解決・リポジトリ外参照なしに展開できるか。
/// `stack` には `CLAUDE.md` から `file` の直前までの経路が入る。
fn imports_are_safe(
    root: &Path,
    file: &Path,
    stack: &mut Vec<PathBuf>,
    visits: &mut usize,
) -> bool {
    *visits += 1;
    // stack の長さは、CLAUDE.md から file までの参照段数に等しい
    if *visits > MAX_IMPORT_VISITS
        || stack.len() > MAX_IMPORT_HOPS
        || stack.iter().any(|p| p == file)
    {
        return false;
    }
    let Ok(text) = fs::read_to_string(file) else {
        return false;
    };
    let base = file.parent().unwrap_or(root);
    stack.push(file.to_path_buf());
    // コードフェンス内も参照とみなす。過剰に検出しても、統合を見送るだけで済む。
    let safe = text
        .split_whitespace()
        .filter_map(|token| token.trim_start_matches('(').strip_prefix('@'))
        .all(|token| match resolve_import(root, base, token) {
            ImportTarget::File(path) => imports_are_safe(root, &path, stack, visits),
            ImportTarget::NotImport => true,
            ImportTarget::Unverifiable => false,
        });
    stack.pop();
    safe
}

enum ImportTarget {
    File(PathBuf),
    /// メンションやパッケージ名など、ファイルを指さない `@`
    NotImport,
    Unverifiable,
}

fn resolve_import(root: &Path, base: &Path, token: &str) -> ImportTarget {
    let token = token.split('#').next().unwrap_or_default();
    let trimmed = token.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '/');
    if trimmed.is_empty() {
        return ImportTarget::NotImport;
    }
    // ホーム・絶対パス・空白のエスケープは、リポジトリ内だけでは確認できない
    if token.starts_with(['~', '/']) || token.contains('\\') {
        return ImportTarget::Unverifiable;
    }
    let rel = Path::new(trimmed);
    if rel.components().any(|c| matches!(c, Component::Prefix(_))) {
        return ImportTarget::Unverifiable;
    }
    match base.join(rel).canonicalize() {
        Ok(path) if !path.starts_with(root) => ImportTarget::Unverifiable,
        Ok(path) if path.is_file() => ImportTarget::File(path),
        Ok(_) => ImportTarget::NotImport,
        Err(_) => {
            let looks_like_doc = rel
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| {
                    ["md", "mdc", "markdown", "txt", "yaml", "yml", "json"]
                        .contains(&e.to_ascii_lowercase().as_str())
                });
            if looks_like_doc || trimmed.starts_with("..") {
                ImportTarget::Unverifiable
            } else {
                ImportTarget::NotImport
            }
        }
    }
}

fn split_front_matter(raw: &str) -> Option<(&'static str, &str, &str)> {
    let (eol, rest) = if let Some(r) = raw.strip_prefix("---\r\n") {
        ("\r\n", r)
    } else if let Some(r) = raw.strip_prefix("---\n") {
        ("\n", r)
    } else {
        return None;
    };
    let needle = format!("{eol}---");
    let end_pos = rest.find(&needle)?;
    let yaml_str = &rest[..end_pos];
    let after = &rest[end_pos + needle.len()..];
    // 閉じ区切りの直後は改行またはファイル終端でなければならない
    if !after.is_empty() && !after.starts_with('\n') && !after.starts_with("\r\n") {
        return None;
    }
    Some((eol, yaml_str, after))
}

fn leading_spaces(line: &str) -> Option<usize> {
    let mut count = 0usize;
    for b in line.bytes() {
        match b {
            b' ' => count += 1,
            b'\t' => return None,
            _ => break,
        }
    }
    Some(count)
}

fn insert_max_iterations_locally(yaml_str: &str, eol: &str) -> Option<String> {
    let mut lines: Vec<String> = yaml_str.split(eol).map(String::from).collect();

    // トップレベルの `loop_frames:` 行を探す
    let mut lf_idx = None;
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if leading_spaces(line) == Some(0) {
            let without_comment = trimmed.split('#').next().unwrap_or("").trim();
            if without_comment == "loop_frames:" {
                lf_idx = Some(idx);
                break;
            }
        }
    }
    let lf_idx = lf_idx?;

    // `loop_frames:` 配下の単一 `-` アイテム範囲を特定する
    let mut item_start = None;
    let mut dash_indent = 0usize;
    let mut item_end = lines.len();

    for (idx, line) in lines.iter().enumerate().skip(lf_idx + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = leading_spaces(line)?;
        if indent == 0 {
            item_end = idx;
            break;
        }
        if item_start.is_none() {
            if let Some(after_dash) = trimmed.strip_prefix('-')
                && (after_dash.is_empty() || after_dash.starts_with(' '))
            {
                // フロー記法 `{ ... }` は局所補完の対象外
                if after_dash.trim_start().starts_with('{') {
                    return None;
                }
                item_start = Some(idx);
                dash_indent = indent;
            } else {
                return None;
            }
        } else if indent == dash_indent && trimmed.starts_with('-') {
            // 2件目のフレームが存在する
            return None;
        } else if indent < dash_indent {
            item_end = idx;
            break;
        }
    }

    let item_start = item_start?;

    // アイテム内のプロパティ行のインデントと挿入位置を決める
    let mut prop_indent: Option<usize> = None;
    let mut insert_before_exit: Option<usize> = None;
    let mut last_content_line = item_start;

    for (idx, line) in lines.iter().enumerate().take(item_end).skip(item_start + 1) {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        last_content_line = idx;
        let indent = leading_spaces(line)?;
        if indent > dash_indent && !trimmed.starts_with('-') && trimmed.contains(':') {
            let p_indent = *prop_indent.get_or_insert(indent);
            if indent == p_indent && trimmed.starts_with("exit_condition:") && insert_before_exit.is_none() {
                insert_before_exit = Some(idx);
            }
        }
    }

    let indent = prop_indent.unwrap_or(dash_indent + 2);
    let insert_idx = insert_before_exit.unwrap_or(last_content_line + 1);
    lines.insert(insert_idx, format!("{}max_iterations: 5", " ".repeat(indent)));
    Some(lines.join(eol))
}

/// テキスト内に明示された反復・試行回数の上限（例: `max 5`, `5回`, `5 failed attempts`, `最大3回`）を抽出する。
fn extract_mentioned_limits(text: &str) -> Vec<u64> {
    let mut found = Vec::new();
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        if chars[i].1.is_ascii_digit() {
            let start_i = i;
            let start_byte = chars[i].0;
            while i < len && chars[i].1.is_ascii_digit() {
                i += 1;
            }
            let end_byte = if i < len { chars[i].0 } else { text.len() };
            // 識別子やバージョン・パスの一部（例: `REQ-001`, `v5`, `0001.sql`, `3.14`）は除外する
            let prev_char = if start_i > 0 { Some(chars[start_i - 1].1) } else { None };
            let next_char = if i < len { Some(chars[i].1) } else { None };
            let attached_before = prev_char.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
            let attached_after = next_char.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
            if attached_before || attached_after {
                continue;
            }
            let Ok(num) = text[start_byte..end_byte].parse::<u64>() else {
                continue;
            };
            let before = text[..start_byte].trim_end();
            let after = &text[end_byte..];
            let before_lower = before.to_ascii_lowercase();
            let after_trimmed = after.trim_start();
            let after_lower = after_trimmed.to_ascii_lowercase();

            let prefix_match = before_lower.ends_with("max")
                && !before_lower[..before_lower.len() - 3]
                    .chars()
                    .next_back()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
                || before_lower.ends_with("max:")
                || before_lower.ends_with("maximum")
                || before.ends_with("最大")
                || before.ends_with("上限");

            let suffix_match = after.starts_with('回')
                || after_trimmed.starts_with('回')
                || starts_with_word(&after_lower, "failed attempts")
                || starts_with_word(&after_lower, "failed attempt")
                || starts_with_word(&after_lower, "attempts")
                || starts_with_word(&after_lower, "attempt")
                || starts_with_word(&after_lower, "iterations")
                || starts_with_word(&after_lower, "iteration")
                || starts_with_word(&after_lower, "retries")
                || starts_with_word(&after_lower, "retry")
                || starts_with_word(&after_lower, "tries")
                || starts_with_word(&after_lower, "loops")
                || starts_with_word(&after_lower, "passes");

            if prefix_match || suffix_match {
                found.push(num);
            }
        } else {
            i += 1;
        }
    }
    found
}

fn starts_with_word(s: &str, phrase: &str) -> bool {
    let Some(rest) = s.strip_prefix(phrase) else {
        return false;
    };
    !rest
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod lop001_auto_tests {
    use super::*;
    use hc_core::sandbox::apply_transaction;
    use tempfile::tempdir;

    fn sample_workflow(extra_comment: bool, max_line: Option<&str>, escalation: &str, body_limit: &str) -> String {
        let mut s = String::from("---\nname: feature-loop\ndescription: Run TDD loop.\n");
        if extra_comment {
            s.push_str("# Keep this comment intact\n");
        }
        s.push_str("loop_frames:\n  - id: feature_tdd_cycle\n    label: 機能実装ループ\n    node_ids:\n      - impl\n      - check\n");
        if let Some(ml) = max_line {
            s.push_str(&format!("    {ml}\n"));
        }
        s.push_str(&format!(
            "    exit_condition: pnpm test が終了コード0\n    escalation_target: {escalation}\n---\n\n# Feature loop\n\n{body_limit}\n"
        ));
        s
    }

    #[test]
    fn patches_single_frame_locally_preserving_comments_without_writing_files() {
        let dir = tempdir().unwrap();
        let rel = ".harness/workflows/feature-loop.md";
        let full = dir.path().join(rel);
        fs::create_dir_all(full.parent().unwrap()).unwrap();
        let original = sample_workflow(
            true,
            None,
            "5回失敗時は HumanGate で停止して人間へ報告",
            "Stop after 5 failed attempts.",
        );
        fs::write(&full, &original).unwrap();

        let draft = plan_lop001_auto_single_file(dir.path(), rel)
            .unwrap()
            .expect("should be eligible for Auto");

        // 試算によるファイル変更は 0 件
        assert_eq!(fs::read_to_string(&full).unwrap(), original);
        assert_eq!(draft.plan.changes.len(), 1);
        assert_ne!(draft.before_sha256, draft.after_sha256);

        let patched = &draft.plan.changes[0].new_content;
        assert!(patched.contains("# Keep this comment intact"));
        assert!(patched.contains("    max_iterations: 5\n    exit_condition:"));

        // 実際に適用すると LOP-001 が解消する
        apply_transaction(dir.path(), &draft.plan, None).unwrap();
        let report = crate::diagnose(dir.path(), &Default::default()).unwrap();
        let lop001 = report.results.iter().find(|r| r.id == "LOP-001").unwrap();
        assert_eq!(lop001.status, "pass");
    }

    #[test]
    fn rejects_existing_value_conflict_limit_missing_fields_and_multiple_frames() {
        let dir = tempdir().unwrap();
        fs::create_dir_all(dir.path().join(".harness/workflows")).unwrap();

        let cases = [
            (
                ".harness/workflows/existing.md",
                sample_workflow(false, Some("max_iterations: 0"), "5回失敗時は停止", ""),
                Lop001AutoRejection::ExistingValueChange,
            ),
            (
                ".harness/workflows/mismatch-ja.md",
                sample_workflow(false, None, "3回失敗時は停止", ""),
                Lop001AutoRejection::LimitMismatch,
            ),
            (
                ".harness/workflows/mismatch-en.md",
                sample_workflow(false, None, "Escalate to human", "Retry max 10 iterations."),
                Lop001AutoRejection::LimitMismatch,
            ),
            (
                ".harness/workflows/missing-fields.md",
                "---\nname: a\nloop_frames:\n  - id: f1\n    label: loop\n---\nbody\n".into(),
                Lop001AutoRejection::OtherFieldsMissing,
            ),
            (
                ".harness/workflows/two-frames.md",
                "---\nname: a\nloop_frames:\n  - id: f1\n    exit_condition: ok\n    escalation_target: human\n  - id: f2\n    exit_condition: ok\n    escalation_target: human\n---\nbody\n".into(),
                Lop001AutoRejection::MultiFrameOrMissingFrame,
            ),
        ];

        for (rel, content, expected) in cases {
            fs::write(dir.path().join(rel), content).unwrap();
            let res = plan_lop001_auto_single_file(dir.path(), rel).unwrap();
            assert_eq!(res.unwrap_err(), expected, "case {rel}");
        }
    }
}

#[cfg(test)]
mod ctx005_auto_tests {
    use super::*;
    use hc_core::sandbox::{apply_transaction, rollback_snapshot};
    use tempfile::{TempDir, tempdir};

    const GUIDE: &str = "# Guide\n\nAsk @karamage about @scope/pkg.\n\n- Run `cargo test` before finishing.\n";

    fn repo(files: &[(&str, &str)]) -> TempDir {
        let dir = tempdir().unwrap();
        for (rel, content) in files {
            let full = dir.path().join(rel);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, content).unwrap();
        }
        dir
    }

    fn rejection(dir: &TempDir) -> Ctx005AutoRejection {
        plan_ctx005_auto_exact_match(dir.path()).unwrap().unwrap_err()
    }

    #[test]
    fn exact_match_is_planned_without_writing_then_applied_verified_and_restored() {
        let dir = repo(&[("AGENTS.md", GUIDE), ("CLAUDE.md", GUIDE)]);
        let draft = plan_ctx005_auto_exact_match(dir.path()).unwrap().unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap(), GUIDE);
        assert_eq!(draft.plan.changes.len(), 1);
        assert_eq!(draft.plan.changes[0].rel_path, "CLAUDE.md");
        assert!(!verify_ctx005_consolidated(dir.path(), &draft.before_sha256).unwrap());

        let snapshot = apply_transaction(dir.path(), &draft.plan, None).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap(), "@AGENTS.md\n");
        assert_eq!(fs::read_to_string(dir.path().join("AGENTS.md")).unwrap(), GUIDE);
        assert!(verify_ctx005_consolidated(dir.path(), &draft.before_sha256).unwrap());

        // 正本が書き換わっていたら、統合前の指示が保たれたとはみなさない
        fs::write(dir.path().join("AGENTS.md"), "# Changed\n").unwrap();
        assert!(!verify_ctx005_consolidated(dir.path(), &draft.before_sha256).unwrap());

        rollback_snapshot(dir.path(), &snapshot.id).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("CLAUDE.md")).unwrap(), GUIDE);
    }

    #[test]
    fn manual_consolidation_keeps_claude_only_instructions() {
        let dir = repo(&[("AGENTS.md", GUIDE), ("CLAUDE.md", &format!("{GUIDE}- No IE\n"))]);
        let plan = fix_ctx005(dir.path()).unwrap();
        assert_eq!(plan.changes[0].new_content, "@AGENTS.md\n\n# Guide\n\n- No IE\n");
    }

    #[test]
    fn any_byte_difference_is_rejected() {
        for claude in [
            format!("{GUIDE}\n"),
            GUIDE.replace('\n', "\r\n"),
            format!("---\nowner: a\n---\n{GUIDE}"),
            GUIDE.replace("cargo test", "cargo check"),
        ] {
            let dir = repo(&[("AGENTS.md", GUIDE), ("CLAUDE.md", &claude)]);
            assert_eq!(rejection(&dir), Ctx005AutoRejection::ContentMismatch, "{claude:?}");
        }
    }

    #[test]
    fn imports_must_expand_to_the_same_content_one_hop_deeper() {
        let with = |guide: &str, docs: &[(&str, &str)]| {
            let mut files = vec![("AGENTS.md", guide), ("CLAUDE.md", guide)];
            files.extend_from_slice(docs);
            repo(&files)
        };
        // CLAUDE.md → AGENTS.md → a → b → c がちょうど 4 段。相対パスは参照元から解決する
        let chain = [("docs/a.md", "@b.md\n"), ("docs/b.md", "@c.md\n"), ("docs/c.md", "end\n")];
        assert!(plan_ctx005_auto_exact_match(with("@docs/a.md\n", &chain).path()).unwrap().is_ok());

        let too_deep = [
            ("docs/a.md", "@b.md\n"),
            ("docs/b.md", "@c.md\n"),
            ("docs/c.md", "@d.md\n"),
            ("docs/d.md", "end\n"),
        ];
        for (guide, docs) in [
            ("@docs/a.md\n", &too_deep[..]),
            ("@AGENTS.md\n", &[]),
            ("See @CLAUDE.md.\n", &[]),
            ("@docs/a.md\n", &[("docs/a.md", "@../CLAUDE.md\n")]),
            ("@docs/a.md\n", &[("docs/a.md", "@b.md\n"), ("docs/b.md", "@a.md\n")]),
            ("@docs/missing.md\n", &[]),
            ("@~/shared.md\n", &[]),
            ("@../outside.md\n", &[]),
            ("Hi\n", &[(".claude/settings.json", "{\"claudeMdExcludes\":[\"**/AGENTS.md\"]}")]),
        ] {
            let dir = with(guide, docs);
            assert_eq!(rejection(&dir), Ctx005AutoRejection::ImportsNotPreserved, "{guide:?} {docs:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn symlinked_or_empty_files_are_rejected() {
        let dir = repo(&[("AGENTS.md", GUIDE)]);
        std::os::unix::fs::symlink("AGENTS.md", dir.path().join("CLAUDE.md")).unwrap();
        assert_eq!(rejection(&dir), Ctx005AutoRejection::UnsupportedFile);
        let empty = repo(&[("AGENTS.md", "\n"), ("CLAUDE.md", "\n")]);
        assert_eq!(rejection(&empty), Ctx005AutoRejection::UnsupportedFile);
    }
}
