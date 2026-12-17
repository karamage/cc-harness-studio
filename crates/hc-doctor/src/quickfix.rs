//! harness-doctor の診断結果に対する安全な Quick Fix（TransactionPlan 生成）。
//!
//! すべての修正案は `hc_core::sandbox` の Allowlist（ハーネス資産のみ）と
//! 事前バリデーションを通した `TransactionPlan` として返し、直接書き込みは一切行わない。

use anyhow::{Context, Result, anyhow, bail};
use harness_doctor::report::{Report, RuleResult, Status};
use hc_core::ir::TransactionPlan;
use hc_core::sandbox::{build_single_file_plan, build_transaction_plan, is_allowed_path};
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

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
    let next = "@AGENTS.md\n\n<!-- Claude Code 固有の指示がある場合はここに差分のみ追記してください -->\n".to_string();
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
