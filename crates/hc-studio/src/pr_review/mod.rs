//! PR レビュー診断＆機械化改善サイクル機能。
//!
//! 対象リポジトリの直近 N 日（デフォルト 30 日＝1 ヶ月）の PR とレビュー指摘・
//! チェックリストを収集し、同じ指摘や確認事項を機械的チェックへ置き換え可能か判定したうえで、
//! 改善バックログと時系列スナップショットで継続的に改善を回せるようにする。

pub mod ai_deep;
pub mod ai_plan;
pub mod analyzer;
pub mod api;
pub mod cli;
pub mod collector;
pub mod model;
pub mod plan_gen;
pub mod store;

use anyhow::{Result, anyhow, bail};
use chrono::Utc;
use model::{
    ImprovementActionItem, ImprovementStatus, Mechanizability, MechanismKind, PatternCategory,
    PrReviewWorkspaceState, RawPullRequest,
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

/// 直近 N 日の PR を収集・解析し、既存の改善バックログとマージしてスナップショットを保存する。
pub fn run_scan(repo_root: &Path, req: &ScanRequest) -> Result<PrReviewWorkspaceState> {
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
            bail!(
                "対象 GitHub リポジトリ (`owner/repo`) を特定できませんでした。リポジトリ名を入力するか、デモデータで試してください。"
            );
        };
        let fetched = collector::fetch_github_prs(repo_root, &slug, days, max_prs)?;
        (fetched, slug, "github_gh".to_string())
    };

    finalize_scan(
        repo_root,
        &raw_prs,
        effective_slug,
        days,
        req.include_bots,
        data_source,
    )
}

/// 外部から渡された RawPullRequest JSON を解析して状態に反映する（ネットワーク分離環境向け）。
pub fn run_import_scan(
    repo_root: &Path,
    raw_prs: &[RawPullRequest],
    repo_slug: Option<String>,
    days: u32,
    include_bots: bool,
) -> Result<PrReviewWorkspaceState> {
    if raw_prs.is_empty() {
        bail!("インポートされた PR データが空です");
    }
    let slug = repo_slug
        .filter(|s| !s.trim().is_empty())
        .or_else(|| collector::detect_github_remote(repo_root).map(|(_, s)| s))
        .unwrap_or_else(|| "imported/repo".to_string());

    finalize_scan(
        repo_root,
        raw_prs,
        slug,
        days.clamp(1, 180),
        include_bots,
        "imported_json".to_string(),
    )
}

fn finalize_scan(
    repo_root: &Path,
    raw_prs: &[RawPullRequest],
    repo_slug: String,
    days: u32,
    include_bots: bool,
    data_source: String,
) -> Result<PrReviewWorkspaceState> {
    let mut prev = load_or_init_state(repo_root);
    let inventory = collector::scan_repo_inventory(repo_root);
    let now_iso = Utc::now().to_rfc3339();

    let analysis = analyzer::analyze_pull_requests(raw_prs, &inventory, include_bots);
    let improvements =
        analyzer::merge_improvements(&prev.improvements, &analysis.patterns, &now_iso);
    let summary = analyzer::compute_summary(&analysis.prs, &analysis.patterns, &improvements);
    let snapshot =
        analyzer::build_snapshot(&repo_slug, days, &data_source, &summary, &now_iso);

    let mut snapshots = prev.snapshots;
    snapshots.insert(0, snapshot);
    snapshots.truncate(24);

    prev.repo_root = repo_root.to_string_lossy().to_string();
    prev.repo_slug = Some(repo_slug);
    prev.days = days;
    prev.include_bots = include_bots;
    prev.last_scanned_at = Some(now_iso);
    prev.data_source = Some(data_source);
    prev.inventory = inventory;
    prev.prs = analysis.prs;
    prev.patterns = analysis.patterns;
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
        .ok_or_else(|| anyhow!("改善項目 `{}` が見つかりません", patch.id))?;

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
        }
    }
    if let Some(snippet) = patch.suggested_check_snippet {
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
        bail!("改善項目のタイトルを入力してください");
    }
    let mut state = load_or_init_state(repo_root);
    let now_iso = Utc::now().to_rfc3339();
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
            description: input.description.trim().to_string(),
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
            suggested_check_snippet: input.suggested_check_snippet,
            existing_gap: "手動登録された改善アクション".to_string(),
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
        bail!("改善項目 `{id}` が見つかりません");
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
        store::set_test_store_dir(None);
    }
}
