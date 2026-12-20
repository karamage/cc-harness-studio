//! # hc-doctor
//!
//! [harness-doctor](https://github.com/karamage/harness-doctor)（7 領域 43 ルールの静的・読み取り専用ハーネス診断）を
//! CC Harness Studio へ統合する IDE 診断エンジン。
//!
//! - [`diagnose`][]: 静的診断の実行、ベースライン差分（NEW / KNOWN / RESOLVED・スコア増減）、Quick Fix 候補とスタジオ連動の付与
//! - [`export`][]: AI 修正プロンプト・JSON v1・SARIF 2.1.0・Markdown・GitHub 注釈・Human テキスト生成
//! - [`catalog`][]: 7 領域・43 ルールの日英カタログとオフライン詳細解説（`harness explain`）
//! - [`inspector`][]: 診断根拠（Evidence）ファイルの安全な読み取り（秘密ファイル・シンボリックリンク遮断）
//! - [`quickfix`][]: 安全境界（`hc_core::sandbox`）内の決定論的 Quick Fix とベースライン保存の `TransactionPlan` 生成
//! - [`cli`][]: `cc-harness-studio doctor` ヘッドレス CLI サブコマンド

pub mod catalog;
pub mod cli;
pub mod inspector;
pub mod quickfix;

use anyhow::{Result, anyhow, bail};
use harness_doctor::render::{self, HumanOptions};
use harness_doctor::report::{Category, Report, RuleResult, Severity, Status, Summary};
use harness_doctor::{Baseline, Options};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

pub use catalog::{CategoryMeta, RuleCatalogItem, RuleExplanation};
pub use harness_doctor::report::Evidence;
pub use inspector::EvidenceFileView;
pub use quickfix::{BASELINE_REL_PATH, QuickFixMeta};

/// 組み込まれている `harness-doctor` のバージョン。
pub const DOCTOR_VERSION: &str = harness_doctor::VERSION;

/// 診断リクエスト。
#[derive(Debug, Clone, Deserialize)]
pub struct DiagnoseRequest {
    /// 診断対象カテゴリ（空なら全 7 領域）
    #[serde(default)]
    pub scope: Vec<String>,
    /// 除外するルール ID
    #[serde(default)]
    pub skip: Vec<String>,
    /// リポジトリ内の `.harness/doctor-baseline.json` または明示 JSON との差分比較を行うか
    #[serde(default = "default_true")]
    pub use_baseline: bool,
    /// 明示的に渡すベースライン JSON（省略時は `.harness/doctor-baseline.json` を自動検出）
    #[serde(default)]
    pub baseline_json: Option<String>,
}

impl Default for DiagnoseRequest {
    fn default() -> Self {
        Self {
            scope: Vec::new(),
            skip: Vec::new(),
            use_baseline: true,
            baseline_json: None,
        }
    }
}

fn default_true() -> bool {
    true
}

/// エクスポート形式。
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Prompt,
    Json,
    Markdown,
    Sarif,
    Github,
    Human,
}

impl ExportFormat {
    pub fn file_ext(self) -> &'static str {
        match self {
            ExportFormat::Prompt => "md",
            ExportFormat::Json => "json",
            ExportFormat::Markdown => "md",
            ExportFormat::Sarif => "sarif.json",
            ExportFormat::Github => "txt",
            ExportFormat::Human => "txt",
        }
    }
}

/// エクスポート出力。
#[derive(Debug, Clone, Serialize)]
pub struct ExportOutput {
    pub format: ExportFormat,
    pub filename: String,
    pub content: String,
}

/// ベースライン比較のステータス。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum BaselineMatch {
    New,
    Known,
}

/// IDE 表示向けにメタデータを付加した単一ルール診断結果。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorRuleItem {
    pub id: &'static str,
    pub category: &'static str,
    pub severity: &'static str,
    pub status: &'static str,
    pub title_ja: &'static str,
    pub title_en: &'static str,
    pub message: String,
    pub message_en: &'static str,
    pub evidence: Vec<Evidence>,
    pub remediation: Option<String>,
    pub remediation_en: Option<&'static str>,
    pub baseline_status: Option<BaselineMatch>,
    pub quick_fix: Option<QuickFixMeta>,
    pub studio_view: Option<&'static str>,
}

/// 領域ごとのスコアとメタデータ。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorCategoryScore {
    pub id: &'static str,
    pub label_ja: &'static str,
    pub label_en: &'static str,
    pub summary_ja: &'static str,
    pub summary_en: &'static str,
    pub summary: Summary,
    pub active: bool,
}

/// ベースラインとの比較で解消されたルール。
#[derive(Debug, Clone, Serialize)]
pub struct ResolvedRule {
    pub id: String,
    pub previous_status: String,
    pub current_status: String,
    pub title_ja: String,
    pub title_en: String,
}

/// ベースライン比較サマリ。
#[derive(Debug, Clone, Serialize)]
pub struct BaselineDiffSummary {
    pub active: bool,
    pub file_exists: bool,
    pub source_path: String,
    pub baseline_score: Option<u32>,
    pub score_delta: Option<i32>,
    pub new_issues: usize,
    pub known_issues: usize,
    pub resolved_count: usize,
    pub resolved_rules: Vec<ResolvedRule>,
    pub parse_error: Option<String>,
}

/// IDE 向けの完全な診断レスポンス。
#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub schema: &'static str,
    pub doctor_version: &'static str,
    pub repo_name: String,
    pub scope: Vec<&'static str>,
    pub skipped: Vec<String>,
    pub summary: Summary,
    pub categories: Vec<DoctorCategoryScore>,
    pub results: Vec<DoctorRuleItem>,
    pub baseline: BaselineDiffSummary,
    /// 単一ルール向け Fix Prompt を即座に作れるよう、証拠ファイルの総件数を返す
    pub evidence_file_count: usize,
    /// 安全境界内で自動 Quick Fix 可能なルール件数（一括修正ボタン用）
    pub fixable_count: usize,
}

/// リクエストから `harness_doctor::Options` を組み立てる。
pub fn build_options(req: &DiagnoseRequest) -> Result<Options> {
    let mut scope = Vec::new();
    for s in &req.scope {
        let key = s.trim().to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        let cat = Category::parse(&key)
            .ok_or_else(|| anyhow!("未知の診断領域です: '{s}'"))?;
        if !scope.contains(&cat) {
            scope.push(cat);
        }
    }
    let mut skip: Vec<String> = req
        .skip
        .iter()
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty())
        .collect();
    skip.sort();
    skip.dedup();
    Ok(Options {
        scope,
        skip,
        ..Options::default()
    })
}

/// リポジトリを静的診断し、IDE 向けの構造化レポートを返す。
pub fn diagnose(repo_root: &Path, req: &DiagnoseRequest) -> Result<DoctorReport> {
    let options = build_options(req)?;
    let raw_report = harness_doctor::diagnose(repo_root, &options).map_err(|e| anyhow!("{e}"))?;

    // ベースラインの読み込みと解析
    let baseline_file = repo_root.join(BASELINE_REL_PATH);
    let file_exists = baseline_file.is_file();
    let raw_baseline_json = if !req.use_baseline {
        None
    } else if let Some(ref explicit) = req.baseline_json {
        if explicit.trim().is_empty() {
            None
        } else {
            Some(explicit.clone())
        }
    } else if file_exists {
        fs::read_to_string(&baseline_file).ok()
    } else {
        None
    };

    let mut parsed_baseline: Option<Baseline> = None;
    let mut baseline_score: Option<u32> = None;
    let mut baseline_prev_issues: BTreeMap<String, String> = BTreeMap::new();
    let mut parse_error: Option<String> = None;

    if let Some(ref json) = raw_baseline_json {
        match Baseline::parse(json) {
            Ok(b) => {
                parsed_baseline = Some(b);
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(json) {
                    baseline_score = val
                        .get("summary")
                        .and_then(|s| s.get("score"))
                        .and_then(|v| v.as_u64())
                        .map(|n| n as u32);
                    if let Some(arr) = val.get("results").and_then(|r| r.as_array()) {
                        for item in arr {
                            let id = item.get("id").and_then(|v| v.as_str());
                            let st = item.get("status").and_then(|v| v.as_str());
                            if let (Some(id), Some(st @ ("fail" | "unknown"))) = (id, st) {
                                baseline_prev_issues.insert(id.to_string(), st.to_string());
                            }
                        }
                    }
                }
            }
            Err(e) => {
                parse_error = Some(e.to_string());
            }
        }
    }

    // ルール結果の変換とベースライン照合
    let mut new_issues = 0usize;
    let mut known_issues = 0usize;
    let mut evidence_paths = std::collections::BTreeSet::new();
    let mut current_status_map: HashMap<&str, Status> = HashMap::new();

    let results: Vec<DoctorRuleItem> = raw_report
        .results
        .iter()
        .map(|r| {
            current_status_map.insert(r.id, r.status);
            for ev in &r.evidence {
                if !ev.path.is_empty() {
                    evidence_paths.insert(ev.path.clone());
                }
            }
            let baseline_status = parsed_baseline.as_ref().and_then(|b| {
                if matches!(r.status, Status::Fail | Status::Unknown) {
                    if b.is_known(r) {
                        known_issues += 1;
                        Some(BaselineMatch::Known)
                    } else {
                        new_issues += 1;
                        Some(BaselineMatch::New)
                    }
                } else {
                    None
                }
            });
            let (message_en, remediation_en) = catalog::rule_message_en(r.id, r.status);
            DoctorRuleItem {
                id: r.id,
                category: r.category.as_str(),
                severity: r.severity.as_str(),
                status: r.status.as_str(),
                title_ja: r.title,
                title_en: catalog::rule_title_en(r.id),
                message: r.message.clone(),
                message_en,
                evidence: r.evidence.clone(),
                remediation: r.remediation.clone(),
                remediation_en,
                baseline_status,
                quick_fix: quickfix::quickfix_for(r),
                studio_view: catalog::rule_studio_view(r.id),
            }
        })
        .collect();

    // ベースラインでは fail/unknown だったが現在 pass になったルールを抽出
    let resolved_rules: Vec<ResolvedRule> = if parsed_baseline.is_some() {
        baseline_prev_issues
            .into_iter()
            .filter_map(|(id, prev_status)| {
                let cur = current_status_map.get(id.as_str()).copied()?;
                if matches!(cur, Status::Pass | Status::Na) {
                    let rule = harness_doctor::rules::find(&id);
                    Some(ResolvedRule {
                        title_ja: rule.map(|r| r.title.to_string()).unwrap_or_else(|| id.clone()),
                        title_en: catalog::rule_title_en(&id).to_string(),
                        id,
                        previous_status: prev_status,
                        current_status: cur.as_str().to_string(),
                    })
                } else {
                    None
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let score_delta = match (raw_report.summary.score, baseline_score) {
        (Some(cur), Some(base)) if parsed_baseline.is_some() => Some(cur as i32 - base as i32),
        _ => None,
    };

    // 全 7 領域のスコアカード（スコープ外も inactive として返し UI で切替可能にする）
    let cat_map: HashMap<Category, Summary> = raw_report.categories.0.iter().copied().collect();
    let metas = catalog::categories_meta();
    let categories: Vec<DoctorCategoryScore> = Category::ALL
        .iter()
        .zip(metas)
        .map(|(cat, meta)| {
            let active = raw_report.scope.contains(cat);
            let summary = cat_map.get(cat).copied().unwrap_or_default();
            DoctorCategoryScore {
                id: meta.id,
                label_ja: meta.label_ja,
                label_en: meta.label_en,
                summary_ja: meta.summary_ja,
                summary_en: meta.summary_en,
                summary,
                active,
            }
        })
        .collect();

    let repo_name = repo_root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repository")
        .to_string();

    let fixable_count = results.iter().filter(|r| r.quick_fix.is_some()).count();

    Ok(DoctorReport {
        schema: raw_report.schema,
        doctor_version: DOCTOR_VERSION,
        repo_name,
        scope: raw_report.scope.iter().map(|c| c.as_str()).collect(),
        skipped: options.skip,
        summary: raw_report.summary,
        categories,
        results,
        baseline: BaselineDiffSummary {
            active: parsed_baseline.is_some(),
            file_exists,
            source_path: BASELINE_REL_PATH.to_string(),
            baseline_score,
            score_delta,
            new_issues,
            known_issues,
            resolved_count: resolved_rules.len(),
            resolved_rules,
            parse_error,
        },
        evidence_file_count: evidence_paths.len(),
        fixable_count,
    })
}

/// 生の `harness_doctor::Report` を取得する（Quick Fix / ベースライン保存・エクスポート用）。
pub fn diagnose_raw(repo_root: &Path, req: &DiagnoseRequest) -> Result<Report> {
    let options = build_options(req)?;
    harness_doctor::diagnose(repo_root, &options).map_err(|e| anyhow!("{e}"))
}

/// 指定形式で診断レポートをレンダリングする（ベースライン有効時は既知指摘を除外/反映する）。
pub fn export(
    repo_root: &Path,
    req: &DiagnoseRequest,
    format: ExportFormat,
) -> Result<ExportOutput> {
    let report = diagnose_raw(repo_root, req)?;
    let baseline = load_baseline(repo_root, req);
    let repo_name = repo_root
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("repo");
    let content = match format {
        ExportFormat::Prompt => render::prompt(&report, baseline.as_ref()),
        ExportFormat::Json => render::json(&report),
        ExportFormat::Markdown => render::markdown(&report, baseline.as_ref()),
        ExportFormat::Sarif => render::sarif(&report, baseline.as_ref()),
        ExportFormat::Github => render::github(&report, baseline.as_ref()),
        ExportFormat::Human => render::human(
            &report,
            HumanOptions {
                verbose: true,
                color: false,
            },
        ),
    };
    let filename = format!("harness-doctor-{repo_name}.{}", format.file_ext());
    Ok(ExportOutput {
        format,
        filename,
        content,
    })
}

fn load_baseline(repo_root: &Path, req: &DiagnoseRequest) -> Option<Baseline> {
    if !req.use_baseline {
        return None;
    }
    let raw = if let Some(ref explicit) = req.baseline_json {
        if explicit.trim().is_empty() {
            return None;
        }
        explicit.clone()
    } else {
        fs::read_to_string(repo_root.join(BASELINE_REL_PATH)).ok()?
    };
    Baseline::parse(&raw).ok()
}

/// 単一ルール向けの修正プロンプトを生成する（Claude Code / Codex へそのまま貼れる形式）。
pub fn rule_fix_prompt(repo_root: &Path, rule_id: &str) -> Result<String> {
    let report = harness_doctor::diagnose(repo_root, &Options::default())
        .map_err(|e| anyhow!("{e}"))?;
    let clean = rule_id.trim().to_ascii_uppercase();
    let matched: Vec<RuleResult> = report
        .results
        .into_iter()
        .filter(|r| r.id == clean)
        .collect();
    if matched.is_empty() {
        bail!("ルール '{clean}' が見つかりません");
    }
    let scope = vec![matched[0].category];
    let single = Report::new(scope, matched);
    Ok(render::prompt(&single, None))
}

/// 任意の重要度フィルタ付きで CI 終了コードを計算するヘルパー。
pub fn severity_rank(s: Severity) -> u8 {
    match s {
        Severity::Critical => 0,
        Severity::Warning => 1,
        Severity::Info => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::sandbox::apply_transaction;
    use tempfile::TempDir;

    #[test]
    fn diagnoses_empty_repo_and_exports_all_formats() {
        let dir = TempDir::new().unwrap();
        let req = DiagnoseRequest::default();
        let report = diagnose(dir.path(), &req).unwrap();

        assert_eq!(report.schema, "harness-doctor/v1");
        assert_eq!(report.categories.len(), 7);
        assert_eq!(report.results.len(), 43);
        // 空リポジトリでは CTX-001 / SPC-001 / VER-002 / GRD-004 などが fail になる
        let ctx001 = report.results.iter().find(|r| r.id == "CTX-001").unwrap();
        assert_eq!(ctx001.status, "fail");
        assert!(ctx001.quick_fix.is_some());

        for fmt in [
            ExportFormat::Prompt,
            ExportFormat::Json,
            ExportFormat::Markdown,
            ExportFormat::Sarif,
            ExportFormat::Github,
            ExportFormat::Human,
        ] {
            let out = export(dir.path(), &req, fmt).unwrap();
            assert!(!out.content.trim().is_empty(), "empty export for {:?}", fmt);
        }
    }

    #[test]
    fn quickfix_ctx001_and_spc001_turn_fail_into_pass() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join("package.json"),
            r#"{"name":"demo","scripts":{"test":"vitest run"}}"#,
        )
        .unwrap();

        // CTX-001: fail -> quickfix -> pass (and CTX-006 + CTX-010 also pass!)
        let raw_before = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        assert_eq!(
            raw_before.results.iter().find(|r| r.id == "CTX-001").unwrap().status,
            Status::Fail
        );
        let plan = quickfix::generate_quickfix(dir.path(), &raw_before, "CTX-001").unwrap();
        apply_transaction(dir.path(), &plan, None).unwrap();

        let raw_after = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        assert_eq!(
            raw_after.results.iter().find(|r| r.id == "CTX-001").unwrap().status,
            Status::Pass
        );
        assert_eq!(
            raw_after.results.iter().find(|r| r.id == "CTX-006").unwrap().status,
            Status::Pass
        );
        assert_eq!(
            raw_after.results.iter().find(|r| r.id == "CTX-010").unwrap().status,
            Status::Pass
        );

        // SPC-001: fail -> quickfix -> SPC-001/002/004 all pass!
        let plan = quickfix::generate_quickfix(dir.path(), &raw_after, "SPC-001").unwrap();
        apply_transaction(dir.path(), &plan, None).unwrap();
        let raw_spec = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        for id in ["SPC-001", "SPC-002", "SPC-004"] {
            assert_eq!(
                raw_spec.results.iter().find(|r| r.id == id).unwrap().status,
                Status::Pass,
                "{id} should pass after SPC-001 scaffold"
            );
        }
    }

    #[test]
    fn quickfix_grd003_and_grd005_clean_settings_json() {
        let dir = TempDir::new().unwrap();
        fs::create_dir_all(dir.path().join(".claude")).unwrap();
        fs::write(
            dir.path().join(".claude/settings.json"),
            r#"{
  "model": "sonnet",
  "permissions": {
    "defaultMode": "bypassPermissions",
    "allow": ["Bash(*)", "Bash(cargo test:*)", "*"]
  }
}
"#,
        )
        .unwrap();

        let before = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        assert_eq!(before.results.iter().find(|r| r.id == "GRD-003").unwrap().status, Status::Fail);
        assert_eq!(before.results.iter().find(|r| r.id == "GRD-005").unwrap().status, Status::Fail);

        let plan3 = quickfix::generate_quickfix(dir.path(), &before, "GRD-003").unwrap();
        apply_transaction(dir.path(), &plan3, None).unwrap();
        let mid = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        assert_eq!(mid.results.iter().find(|r| r.id == "GRD-003").unwrap().status, Status::Pass);

        let plan5 = quickfix::generate_quickfix(dir.path(), &mid, "GRD-005").unwrap();
        apply_transaction(dir.path(), &plan5, None).unwrap();
        let after = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        assert_eq!(after.results.iter().find(|r| r.id == "GRD-005").unwrap().status, Status::Pass);

        // 他のキー（model や安全な許可）が保持されていること
        let saved: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(dir.path().join(".claude/settings.json")).unwrap()).unwrap();
        assert_eq!(saved["model"], "sonnet");
        assert_eq!(saved["permissions"]["allow"], serde_json::json!(["Bash(cargo test:*)"]));
    }

    #[test]
    fn quickfix_ctx006_and_spc004_and_loop_frames() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("AGENTS.md"), "# Agent\n\nRun `cargo test`.\n").unwrap();
        fs::write(dir.path().join("CLAUDE.md"), "# Claude only note\n").unwrap();
        fs::create_dir_all(dir.path().join("specs")).unwrap();
        fs::write(dir.path().join("specs/a.md"), "# Spec\n\n- **AUTH-001** Must require MFA.\n").unwrap();
        fs::create_dir_all(dir.path().join(".harness/workflows")).unwrap();
        fs::write(
            dir.path().join(".harness/workflows/dev.md"),
            "---\nname: dev\nloop_frames:\n  - id: f1\n    label: Fix loop\n---\n\n# Loop\n",
        )
        .unwrap();

        let r0 = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
        assert_eq!(r0.results.iter().find(|r| r.id == "CTX-006").unwrap().status, Status::Fail);
        assert_eq!(r0.results.iter().find(|r| r.id == "SPC-004").unwrap().status, Status::Fail);
        assert_eq!(r0.results.iter().find(|r| r.id == "LOP-001").unwrap().status, Status::Fail);
        assert_eq!(r0.results.iter().find(|r| r.id == "LOP-002").unwrap().status, Status::Fail);
        assert_eq!(r0.results.iter().find(|r| r.id == "LOP-003").unwrap().status, Status::Fail);
        assert_eq!(r0.results.iter().find(|r| r.id == "OBS-001").unwrap().status, Status::Fail);

        for id in ["CTX-006", "SPC-004", "LOP-001", "LOP-002", "LOP-003", "OBS-001"] {
            let cur = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
            let plan = quickfix::generate_quickfix(dir.path(), &cur, id).unwrap();
            apply_transaction(dir.path(), &plan, None).unwrap();
            let next = diagnose_raw(dir.path(), &DiagnoseRequest::default()).unwrap();
            assert_eq!(
                next.results.iter().find(|r| r.id == id).unwrap().status,
                Status::Pass,
                "{id} did not pass after quickfix"
            );
        }
    }

    #[test]
    fn baseline_diff_tracks_known_new_and_resolved() {
        let dir = TempDir::new().unwrap();
        let req = DiagnoseRequest::default();

        // 初期状態をベースライン保存
        let raw0 = diagnose_raw(dir.path(), &req).unwrap();
        let plan = quickfix::build_save_baseline_plan(dir.path(), &raw0).unwrap();
        apply_transaction(dir.path(), &plan, None).unwrap();

        // 直後はすべて known で resolved=0, new=0
        let rep1 = diagnose(dir.path(), &req).unwrap();
        assert!(rep1.baseline.active);
        assert_eq!(rep1.baseline.new_issues, 0);
        assert_eq!(rep1.baseline.resolved_count, 0);
        assert!(rep1.baseline.known_issues > 0);
        assert_eq!(rep1.baseline.score_delta, Some(0));

        // CTX-001 を修正すると resolved が増え、score_delta が正になる
        let fix = quickfix::generate_quickfix(dir.path(), &raw0, "CTX-001").unwrap();
        apply_transaction(dir.path(), &fix, None).unwrap();

        // さらに新規の壊れた settings.json を置いて NEW 指摘を 1 件増やす
        fs::create_dir_all(dir.path().join(".claude")).unwrap();
        fs::write(dir.path().join(".claude/settings.json"), "{broken json").unwrap();

        let rep2 = diagnose(dir.path(), &req).unwrap();
        assert!(rep2.baseline.resolved_count >= 1);
        assert!(rep2.baseline.resolved_rules.iter().any(|r| r.id == "CTX-001"));
        assert!(rep2.baseline.new_issues >= 1);
        let grd001 = rep2.results.iter().find(|r| r.id == "GRD-001").unwrap();
        assert_eq!(grd001.baseline_status, Some(BaselineMatch::New));
    }

    #[test]
    fn evidence_inspector_blocks_secrets_and_symlinks() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join(".env"), "TOKEN=secret").unwrap();
        fs::write(dir.path().join("AGENTS.md"), "# Hello\nLine 2\n").unwrap();
        fs::write(dir.path().join("package.json"), "{}\n").unwrap();

        assert!(inspector::read_evidence_file(dir.path(), ".env").is_err());
        assert!(inspector::read_evidence_file(dir.path(), "../etc/passwd").is_err());
        assert!(inspector::read_evidence_file(dir.path(), ".git/config").is_err());

        let agents = inspector::read_evidence_file(dir.path(), "AGENTS.md").unwrap();
        assert!(agents.writable);
        assert_eq!(agents.language, "markdown");
        assert_eq!(agents.line_count, 2);

        let pkg = inspector::read_evidence_file(dir.path(), "package.json").unwrap();
        assert!(!pkg.writable);
        assert_eq!(pkg.language, "json");
    }

    #[test]
    fn catalog_covers_all_43_rules_with_explanations() {
        let items = catalog::catalog();
        assert_eq!(items.len(), 43);
        for item in &items {
            assert!(!item.title_en.is_empty());
            assert_ne!(item.title_en, "Harness rule", "missing EN title for {}", item.id);
            let exp = catalog::explain_rule(item.id).unwrap();
            assert!(exp.detail_markdown.contains(item.id));
        }
    }
}
