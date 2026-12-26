//! PR レビュー診断＆機械化改善サイクル機能。
//!
//! 対象リポジトリの直近 N 日（デフォルト 30 日＝1 ヶ月）の PR とレビュー指摘・
//! チェックリストを収集し、同じ指摘や確認事項を機械的チェックへ置き換え可能か判定したうえで、
//! 改善バックログと時系列スナップショットで継続的に改善を回せるようにする。
//! バグ修正・障害対応の PR も集め、同じ原因を静的チェックで防ぐ案を出す（`past_bugs`）。

/// 現在のロケールに応じて日本語／英語の書式で `format!` する。
macro_rules! trf {
    ($ja:literal, $en:literal $(, $($arg:tt)*)?) => {
        if hc_core::i18n::current_locale().is_en() {
            format!($en $(, $($arg)*)?)
        } else {
            format!($ja $(, $($arg)*)?)
        }
    };
}

pub mod ai_deep;
pub mod ai_plan;
pub mod ai_preflight;
pub mod ai_scan;
pub mod analyzer;
pub mod api;
pub mod cli;
pub mod collector;
pub mod localize;
pub mod model;
pub mod past_bugs;
pub mod plan_gen;
pub mod store;

use anyhow::{Result, anyhow, bail};
use chrono::Utc;
use hc_core::i18n::{Locale, with_locale};
use hc_core::ir::ModelChoice;
use model::{
    ImprovementActionItem, ImprovementStatus, ImprovementTextEn, Mechanizability, MechanismKind, PatternCategory,
    PrReviewWorkspaceState, RawPullRequest, ScanEngine,
};
use std::path::Path;
use uuid::Uuid;

/// スキャン要求パラメータ。
#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub repo_slug: Option<String>,
    pub days: u32,
    pub include_bots: bool,
    pub max_prs: usize,
    /// `true` の場合は GitHub ではなく内蔵デモデータで診断を実行する。
    pub demo_mode: bool,
}

impl Default for ScanRequest {
    fn default() -> Self {
        Self {
            repo_slug: None,
            days: 30,
            include_bots: false,
            max_prs: 80,
            demo_mode: false,
        }
    }
}

/// 現在のリポジトリに保存されている PR レビュー診断状態を読み込む（なければ空状態を作成）。
pub fn load_or_init_state(repo_root: &Path) -> PrReviewWorkspaceState {
    let inventory = collector::scan_repo_inventory(repo_root);
    let detected_slug = collector::detect_github_remote(repo_root).map(|(_, s)| s);

    if let Some(mut saved) = store::load_state(repo_root) {
        saved.repo_root = repo_root.to_string_lossy().to_string();
        if saved.repo_slug.is_none() {
            saved.repo_slug = detected_slug;
        }
        // 保存時のインベントリから文言を作り直すため、最新のもので置き換える前に補う
        localize::backfill_text_en(&mut saved);
        saved.inventory = inventory;
        saved.summary = analyzer::compute_summary(&saved.prs, &saved.patterns, &saved.improvements);
        return saved;
    }

    PrReviewWorkspaceState::empty(
        &repo_root.to_string_lossy(),
        detected_slug,
        inventory,
    )
}

/// 収集済みの PR と調査条件。分類エンジンに渡す共通の入力。
pub struct CollectedPrs {
    raw_prs: Vec<RawPullRequest>,
    repo_slug: String,
    days: u32,
    include_bots: bool,
    data_source: String,
}

/// 直近 N 日の PR をルールベースで解析し、既存の改善バックログとマージして保存する。
#[cfg(test)]
pub fn run_scan(repo_root: &Path, req: &ScanRequest) -> Result<PrReviewWorkspaceState> {
    finalize_scan(repo_root, &collect_scan(repo_root, req)?, None)
}

/// 収集済みの PR を指定エンジンで解析して保存する。
///
/// AI モードで `claude -p` が失敗した場合はエラーを返し、ルールベースへ黙って切り替えない。
/// このとき保存済みの診断結果は変わらない。
pub async fn analyze_collected(
    repo_root: &Path,
    collected: CollectedPrs,
    engine: ScanEngine,
    model: &ModelChoice,
    locale: Locale,
) -> Result<PrReviewWorkspaceState> {
    let repo = repo_root.to_path_buf();
    if engine == ScanEngine::Rules {
        return tokio::task::spawn_blocking(move || finalize_scan(&repo, &collected, None)).await?;
    }

    let (collected, signals, state) = tokio::task::spawn_blocking(move || {
        let state = load_or_init_state(&repo);
        let signals = analyzer::analyze_pull_requests(
            &collected.raw_prs,
            &state.inventory,
            collected.include_bots,
        )
        .signals;
        // AI に渡す既知のパターンなどは、プロンプトと同じ言語にそろえる
        let state = with_locale(locale, || localize::localize_state(state));
        (collected, signals, state)
    })
    .await?;
    let ai = ai_scan::run_ai_scan(
        repo_root,
        &signals,
        &state.inventory,
        state.ai_preflight.as_ref(),
        &state.improvements,
        model,
        locale,
    )
    .await?;

    let repo = repo_root.to_path_buf();
    tokio::task::spawn_blocking(move || finalize_scan(&repo, &collected, Some(ai))).await?
}

/// `claude -p` で診断前の環境チェックを行い、結果を保存する。
pub async fn run_ai_preflight(
    repo_root: &Path,
    model: &ModelChoice,
    locale: Locale,
) -> Result<PrReviewWorkspaceState> {
    let repo = repo_root.to_path_buf();
    let (preflight, inventory) = tokio::task::spawn_blocking(move || {
        (
            collector::check_preflight(&repo),
            collector::scan_repo_inventory(&repo),
        )
    })
    .await?;
    let report = ai_preflight::run_ai_preflight(repo_root, &preflight, &inventory, model, locale)
        .await?;

    let repo = repo_root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        // 実行中に行われたバックログの変更を失わないよう、保存直前に読み直す
        let mut state = load_or_init_state(&repo);
        state.ai_preflight = Some(report);
        store::save_state(&repo, &state)?;
        Ok(state)
    })
    .await?
}

/// AI 深掘り分析の結果を保存する。
/// 分析中に行われたバックログの変更を失わないよう、保存直前に読み直す。
pub fn save_ai_insights(
    repo_root: &Path,
    insights: model::AiDeepAnalysis,
) -> Result<PrReviewWorkspaceState> {
    let mut state = load_or_init_state(repo_root);
    state.ai_insights = Some(insights);
    store::save_state(repo_root, &state)?;
    Ok(state)
}

/// 直近 N 日の PR を収集する。
pub fn collect_scan(repo_root: &Path, req: &ScanRequest) -> Result<CollectedPrs> {
    let days = req.days.clamp(1, 180);
    let max_prs = req.max_prs.clamp(1, 200);
    let detected = collector::detect_github_remote(repo_root).map(|(_, s)| s);
    let repo_slug = req
        .repo_slug
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or(detected);

    let (raw_prs, effective_slug, data_source) = if req.demo_mode {
        let slug = repo_slug.unwrap_or_else(|| "demo/billing-api".to_string());
        (
            collector::build_demo_dataset(&slug),
            slug,
            "demo_sample".to_string(),
        )
    } else {
        let Some(slug) = repo_slug else {
            bail!("{}", trf!(
                "対象 GitHub リポジトリ (`owner/repo`) を特定できませんでした。リポジトリ名を入力するか、デモデータで試してください。",
                "Could not determine the target GitHub repository (`owner/repo`). Enter a repository name, or try demo data."
            ));
        };
        let fetched = collector::fetch_github_prs(repo_root, &slug, days, max_prs)?;
        (fetched, slug, "github_gh".to_string())
    };

    Ok(CollectedPrs {
        raw_prs,
        repo_slug: effective_slug,
        days,
        include_bots: req.include_bots,
        data_source,
    })
}

/// 外部から渡された RawPullRequest JSON を調査の入力にする（ネットワーク分離環境向け）。
pub fn collect_import(
    repo_root: &Path,
    raw_prs: Vec<RawPullRequest>,
    repo_slug: Option<String>,
    days: u32,
    include_bots: bool,
) -> Result<CollectedPrs> {
    if raw_prs.is_empty() {
        bail!("{}", trf!("インポートされた PR データが空です", "The imported PR data is empty"));
    }
    let slug = repo_slug
        .filter(|s| !s.trim().is_empty())
        .or_else(|| collector::detect_github_remote(repo_root).map(|(_, s)| s))
        .unwrap_or_else(|| "imported/repo".to_string());

    Ok(CollectedPrs {
        raw_prs,
        repo_slug: slug,
        days: days.clamp(1, 180),
        include_bots,
        data_source: "imported_json".to_string(),
    })
}

fn finalize_scan(
    repo_root: &Path,
    collected: &CollectedPrs,
    ai: Option<ai_scan::AiScanOutput>,
) -> Result<PrReviewWorkspaceState> {
    let CollectedPrs {
        raw_prs,
        repo_slug,
        days,
        include_bots,
        data_source,
    } = collected;
    let (days, include_bots) = (*days, *include_bots);
    let mut prev = load_or_init_state(repo_root);
    let inventory = collector::scan_repo_inventory(repo_root);
    let now_iso = Utc::now().to_rfc3339();

    let analysis = analyzer::analyze_pull_requests(raw_prs, &inventory, include_bots);
    let (patterns, fallback, ai_meta) = match ai {
        Some(ai) => (ai.patterns, analysis.patterns, Some(ai.meta)),
        None => (analysis.patterns, Vec::new(), None),
    };
    let ai_absence_known = ai_meta
        .as_ref()
        .is_some_and(|m| m.analyzed_signals == m.total_signals);
    let improvements = analyzer::merge_improvements(
        &prev.improvements,
        &patterns,
        &fallback,
        ai_absence_known,
        &now_iso,
    );
    let summary = analyzer::compute_summary(&analysis.prs, &patterns, &improvements);
    let snapshot =
        analyzer::build_snapshot(repo_slug, days, data_source, &summary, &now_iso);

    let mut snapshots = prev.snapshots;
    snapshots.insert(0, snapshot);
    snapshots.truncate(24);

    prev.repo_root = repo_root.to_string_lossy().to_string();
    prev.repo_slug = Some(repo_slug.clone());
    prev.days = days;
    prev.include_bots = include_bots;
    prev.last_scanned_at = Some(now_iso);
    prev.data_source = Some(data_source.clone());
    prev.inventory = inventory;
    prev.prs = analysis.prs;
    prev.patterns = patterns;
    prev.scan_engine = if ai_meta.is_some() {
        ScanEngine::Ai
    } else {
        ScanEngine::Rules
    };
    prev.ai_scan = ai_meta;
    prev.improvements = improvements;
    prev.snapshots = snapshots;
    prev.summary = summary;

    store::save_state(repo_root, &prev)?;
    Ok(prev)
}

/// 改善アイテムの更新パッチ。
#[derive(Debug, Clone, Default)]
pub struct UpdateImprovementPatch {
    pub id: String,
    pub status: Option<ImprovementStatus>,
    pub owner: Option<String>,
    pub notes: Option<String>,
    pub implementation_pr: Option<String>,
    pub title: Option<String>,
    pub suggested_check_snippet: Option<String>,
}

/// 改善バックログ項目を更新し永続化する。
pub fn update_improvement(
    repo_root: &Path,
    patch: UpdateImprovementPatch,
) -> Result<PrReviewWorkspaceState> {
    let mut state = load_or_init_state(repo_root);
    let now_iso = Utc::now().to_rfc3339();

    let target = state
        .improvements
        .iter_mut()
        .find(|i| i.id == patch.id)
        .ok_or_else(|| anyhow!("{}", trf!("改善項目 `{}` が見つかりません", "Improvement item `{}` was not found", patch.id)))?;

    if let Some(new_status) = patch.status {
        if target.status != new_status {
            target.status = new_status;
            target.status_changed_at = Some(now_iso.clone());
            if new_status == ImprovementStatus::Implemented {
                target.implemented_at = Some(now_iso.clone());
                target.recurrence_alert = false;
                target.ready_to_verify = false;
            } else if new_status == ImprovementStatus::Verified {
                target.recurrence_alert = false;
                target.ready_to_verify = false;
            } else {
                target.recurrence_alert = false;
                target.ready_to_verify = false;
            }
        }
    }
    if let Some(owner) = patch.owner {
        target.owner = owner;
    }
    if let Some(notes) = patch.notes {
        target.notes = notes;
    }
    if let Some(pr) = patch.implementation_pr {
        target.implementation_pr = pr;
    }
    if let Some(title) = patch.title {
        let t = title.trim();
        if !t.is_empty() {
            target.title = t.to_string();
            if let Some(text) = &mut target.text_en {
                text.title = t.to_string();
            }
        }
    }
    if let Some(snippet) = patch.suggested_check_snippet {
        if let Some(text) = &mut target.text_en {
            text.suggested_check_snippet = snippet.clone();
        }
        target.suggested_check_snippet = snippet;
    }
    target.updated_at = now_iso;

    state.summary =
        analyzer::compute_summary(&state.prs, &state.patterns, &state.improvements);
    store::save_state(repo_root, &state)?;
    Ok(state)
}

/// 手動または AI 提案から新しい改善項目をバックログへ追加する。
#[derive(Debug, Clone)]
pub struct CreateImprovementInput {
    pub title: String,
    pub description: String,
    pub category: PatternCategory,
    pub mechanizability: Mechanizability,
    pub mechanism: MechanismKind,
    pub priority: String,
    pub owner: String,
    pub suggested_check_snippet: String,
    pub evidence_prs: Vec<u64>,
}

pub fn create_improvement(
    repo_root: &Path,
    input: CreateImprovementInput,
) -> Result<PrReviewWorkspaceState> {
    let title = input.title.trim();
    if title.is_empty() {
        bail!("{}", trf!("改善項目のタイトルを入力してください", "Enter a title for the improvement item"));
    }
    let mut state = load_or_init_state(repo_root);
    let now_iso = Utc::now().to_rfc3339();
    let description = input.description.trim();
    let priority_score = match input.priority.as_str() {
        "high" => 80,
        "low" => 35,
        _ => 60,
    };

    state.improvements.insert(
        0,
        ImprovementActionItem {
            id: format!("imp-custom-{}", &Uuid::new_v4().to_string()[..8]),
            pattern_id: None,
            title: title.to_string(),
            description: description.to_string(),
            category: input.category,
            mechanizability: input.mechanizability,
            mechanism: input.mechanism,
            priority: match input.priority.as_str() {
                "high" | "medium" | "low" => input.priority,
                _ => "medium".to_string(),
            },
            priority_score,
            status: ImprovementStatus::Open,
            owner: input.owner.trim().to_string(),
            notes: String::new(),
            implementation_pr: String::new(),
            text_en: Some(ImprovementTextEn {
                title: title.to_string(),
                description: description.to_string(),
                existing_gap: localize::MANUAL_GAP_EN.to_string(),
                suggested_check_snippet: input.suggested_check_snippet.clone(),
            }),
            suggested_check_snippet: input.suggested_check_snippet,
            existing_gap: localize::MANUAL_GAP_JA.to_string(),
            can_apply_to_harness: true,
            baseline_pr_count: input.evidence_prs.len(),
            latest_pr_count: input.evidence_prs.len(),
            latest_occurrence_count: input.evidence_prs.len(),
            evidence_prs: input.evidence_prs,
            affected_paths: Vec::new(),
            recurrence_alert: false,
            ready_to_verify: false,
            created_at: now_iso.clone(),
            updated_at: now_iso,
            status_changed_at: None,
            implemented_at: None,
        },
    );

    state.summary =
        analyzer::compute_summary(&state.prs, &state.patterns, &state.improvements);
    store::save_state(repo_root, &state)?;
    Ok(state)
}

pub fn delete_improvement(repo_root: &Path, id: &str) -> Result<PrReviewWorkspaceState> {
    let mut state = load_or_init_state(repo_root);
    let before = state.improvements.len();
    state.improvements.retain(|i| i.id != id);
    if state.improvements.len() == before {
        bail!("{}", trf!("改善項目 `{id}` が見つかりません", "Improvement item `{id}` was not found"));
    }
    state.summary =
        analyzer::compute_summary(&state.prs, &state.patterns, &state.improvements);
    store::save_state(repo_root, &state)?;
    Ok(state)
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::sandbox::apply_transaction;

    #[test]
    fn saving_ai_insights_keeps_edits_made_during_the_analysis() {
        let cfg_dir = tempfile::tempdir().unwrap();
        let repo_dir = tempfile::tempdir().unwrap();
        store::set_test_store_dir(Some(cfg_dir.path().to_path_buf()));
        let req = ScanRequest { demo_mode: true, ..Default::default() };
        let id = run_scan(repo_dir.path(), &req).unwrap().improvements[0].id.clone();

        // 分析が始まったあとに担当者とステータスを変える
        let patch = UpdateImprovementPatch {
            id: id.clone(),
            status: Some(ImprovementStatus::InProgress),
            owner: Some("alice".into()),
            ..Default::default()
        };
        update_improvement(repo_dir.path(), patch).unwrap();
        let insights = model::AiDeepAnalysis {
            generated_at: Utc::now().to_rfc3339(),
            model: "Sonnet".into(),
            executive_summary: "x".into(),
            findings: vec![],
        };
        save_ai_insights(repo_dir.path(), insights).unwrap();

        let saved = load_or_init_state(repo_dir.path());
        store::set_test_store_dir(None);
        assert!(saved.ai_insights.is_some());
        let item = saved.improvements.iter().find(|i| i.id == id).unwrap();
        assert_eq!((item.owner.as_str(), item.status), ("alice", ImprovementStatus::InProgress));
    }

    #[test]
    fn full_improvement_cycle_persists_and_generates_safe_harness_plans() {
        let cfg_dir = tempfile::tempdir().unwrap();
        let repo_dir = tempfile::tempdir().unwrap();
        store::set_test_store_dir(Some(cfg_dir.path().to_path_buf()));

        // 1. デモスキャンを実行して反復パターンと改善バックログを作成
        let state = run_scan(
            repo_dir.path(),
            &ScanRequest {
                repo_slug: Some("acme/billing-api".into()),
                days: 30,
                include_bots: false,
                max_prs: 50,
                demo_mode: true,
            },
        )
        .unwrap();
        assert!(!state.prs.is_empty());
        assert!(!state.patterns.is_empty());
        assert!(!state.improvements.is_empty());
        assert_eq!(state.snapshots.len(), 1);

        // 2. 最初の改善アイテムから安全な TransactionPlan（ルール & Stop Hook）を生成・適用
        let first = &state.improvements[0];
        let pat = state
            .patterns
            .iter()
            .find(|p| Some(p.id.as_str()) == first.pattern_id.as_deref());

        let rule_plan = plan_gen::build_improvement_plan(
            repo_dir.path(),
            first,
            pat,
            plan_gen::ApplyTargetKind::HarnessRule,
        )
        .unwrap();
        assert_eq!(rule_plan.changes.len(), 1);
        assert!(rule_plan.changes[0].rel_path.starts_with(".claude/rules/pr-review-"));
        apply_transaction(repo_dir.path(), &rule_plan, None).unwrap();

        let hook_plan = plan_gen::build_improvement_plan(
            repo_dir.path(),
            first,
            pat,
            plan_gen::ApplyTargetKind::StopHook,
        )
        .unwrap();
        assert_eq!(hook_plan.changes.len(), 2);
        apply_transaction(repo_dir.path(), &hook_plan, None).unwrap();
        assert!(repo_dir.path().join(".claude/settings.json").is_file());

        // 3. ステータスを Implemented に更新して永続化を検証
        let updated = update_improvement(
            repo_dir.path(),
            UpdateImprovementPatch {
                id: first.id.clone(),
                status: Some(ImprovementStatus::Implemented),
                owner: Some("sato-lead".into()),
                notes: Some("ESLintルールとStop Hookを追加".into()),
                implementation_pr: Some("#420".into()),
                ..Default::default()
            },
        )
        .unwrap();
        let saved_first = updated
            .improvements
            .iter()
            .find(|i| i.id == first.id)
            .unwrap();
        assert_eq!(saved_first.status, ImprovementStatus::Implemented);
        assert_eq!(saved_first.owner, "sato-lead");

        // 4. Markdown レポートが生成できる
        let md = plan_gen::export_markdown_report(&updated);
        assert!(md.contains("acme/billing-api"));
        assert!(md.contains("改善バックログ一覧"));

        // 5. リセットすると診断結果は空に戻り、適用済みのハーネス資産は残る
        store::clear_state(repo_dir.path()).unwrap();
        let reset = load_or_init_state(repo_dir.path());
        assert!(reset.last_scanned_at.is_none());
        assert!(reset.prs.is_empty() && reset.patterns.is_empty());
        assert!(reset.improvements.is_empty() && reset.snapshots.is_empty());
        assert!(repo_dir.path().join(".claude/settings.json").is_file());
        store::set_test_store_dir(None);
    }
}
