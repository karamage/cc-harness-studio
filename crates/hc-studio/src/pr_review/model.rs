//! PRレビュー診断・機械化判定・改善サイクル管理のデータモデル定義。

use serde::{Deserialize, Serialize};

/// 調査前の環境チェック結果（git / gh / remote / claude の利用可否）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrReviewPreflight {
    pub git_available: bool,
    pub gh_available: bool,
    pub gh_authenticated: bool,
    pub gh_user: Option<String>,
    pub detected_repo: Option<String>,
    pub remote_host: Option<String>,
    pub default_branch: Option<String>,
    pub claude_available: bool,
    pub warnings: Vec<String>,
}

/// 対象リポジトリに既に存在する機械的チェック資産のインベントリ。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RepoCheckInventory {
    pub languages: Vec<String>,
    pub ci_workflows: Vec<String>,
    pub linters: Vec<String>,
    pub test_runners: Vec<String>,
    pub harness_hooks: Vec<String>,
    pub harness_rules: Vec<String>,
    pub has_pr_template: bool,
    pub has_codeowners: bool,
    pub has_specs: bool,
}

/// 収集した PR のサマリ。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrSummary {
    pub number: u64,
    pub title: String,
    pub url: String,
    /// `MERGED` | `OPEN` | `CLOSED`
    pub state: String,
    pub author: String,
    pub created_at: String,
    pub updated_at: String,
    pub merged_at: Option<String>,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    pub files: Vec<String>,
    pub review_count: usize,
    pub comment_count: usize,
    pub changes_requested_count: usize,
    /// `success` | `failure` | `pending` | `none`
    pub ci_status: String,
    pub ci_checks: Vec<String>,
    pub signal_count: usize,
}

/// 指摘・確認事項の発生源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignalSource {
    ReviewThread,
    ReviewBody,
    IssueComment,
    PrChecklist,
    /// バグ修正・リバートの PR。
    BugFix,
    /// 本番障害への対応（hotfix など）の PR。
    IncidentFix,
}

impl SignalSource {
    /// レビュー指摘ではなく、実際に起きた障害・バグの記録かどうか。
    pub fn is_past_bug(self) -> bool {
        matches!(self, Self::BugFix | Self::IncidentFix)
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            Self::ReviewThread | Self::ReviewBody => "レビュー指摘",
            Self::IssueComment => "PR コメント",
            Self::PrChecklist => "PR チェックリスト",
            Self::BugFix => "バグ修正 PR",
            Self::IncidentFix => "障害対応 PR",
        }
    }
}

/// 指摘・確認事項の分類カテゴリ。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatternCategory {
    FormattingStyle,
    TypeSafety,
    TestCoverage,
    Security,
    ErrorHandling,
    ArchitectureBoundary,
    SchemaMigration,
    DocsPrHygiene,
    Performance,
    BusinessLogic,
}

impl PatternCategory {
    pub fn as_slug(self) -> &'static str {
        match self {
            Self::FormattingStyle => "formatting-style",
            Self::TypeSafety => "type-safety",
            Self::TestCoverage => "test-coverage",
            Self::Security => "security",
            Self::ErrorHandling => "error-handling",
            Self::ArchitectureBoundary => "architecture-boundary",
            Self::SchemaMigration => "schema-migration",
            Self::DocsPrHygiene => "docs-pr-hygiene",
            Self::Performance => "performance",
            Self::BusinessLogic => "business-logic",
        }
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            Self::FormattingStyle => "フォーマット・スタイル・命名",
            Self::TypeSafety => "型安全性・Null/境界チェック",
            Self::TestCoverage => "テスト不足・回帰テスト・動作確認",
            Self::Security => "セキュリティ・秘密情報・入力検証",
            Self::ErrorHandling => "エラーハンドリング・例外・ログ",
            Self::ArchitectureBoundary => "アーキテクチャ・依存境界・責務",
            Self::SchemaMigration => "スキーマ・マイグレーション・互換性",
            Self::DocsPrHygiene => "ドキュメント・PR説明・変更根拠",
            Self::Performance => "パフォーマンス・N+1・リソース管理",
            Self::BusinessLogic => "業務ロジック・仕様例外・手確認",
        }
    }
}

/// 機械的チェックへの置換可能性。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mechanizability {
    /// Linter / 型検査 / CI / フック等で完全に機械化可能。
    FullAuto,
    /// スクリプト・テストひな形・決定表・ガードレールで半自動化可能。
    SemiAuto,
    /// 設計・業務優先度など人の判断を残すべき（観点の明文化のみ支援）。
    HumanOnly,
}

/// 推奨する機械的チェックの手段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MechanismKind {
    LinterRule,
    CiCheck,
    ClaudeHook,
    HarnessRule,
    RegressionTest,
    SpecGate,
    PrGuard,
}

impl MechanismKind {
    pub fn label_ja(self) -> &'static str {
        match self {
            Self::LinterRule => "Linter / Formatter ルール",
            Self::CiCheck => "CI 必須チェック",
            Self::ClaudeHook => "Claude Hook / 検証スクリプト",
            Self::HarnessRule => "ハーネスルール (.claude/rules)",
            Self::RegressionTest => "回帰テスト / 契約テスト",
            Self::SpecGate => "仕様・決定表ゲート (Prose/Spec)",
            Self::PrGuard => "PR テンプレート / 差分ガード",
        }
    }
}

/// PR から抽出された個別の指摘・確認事項シグナル。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReviewSignal {
    pub id: String,
    pub pr_number: u64,
    pub pr_title: String,
    pub pr_url: String,
    pub source: SignalSource,
    pub author: String,
    pub is_bot: bool,
    pub created_at: String,
    pub file_path: Option<String>,
    pub line: Option<u64>,
    pub body: String,
    pub excerpt: String,
    pub resolved: Option<bool>,
    pub category: PatternCategory,
    pub keywords: Vec<String>,
}

/// 同じ指摘・確認事項をまとめた反復パターン。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecurringPattern {
    /// 再スキャン間で安定する決定論的 ID。
    pub id: String,
    pub title: String,
    pub summary: String,
    pub category: PatternCategory,
    pub mechanizability: Mechanizability,
    pub recommended_mechanism: MechanismKind,
    pub rationale: String,
    pub existing_gap: String,
    pub occurrence_count: usize,
    pub pr_count: usize,
    pub pr_numbers: Vec<u64>,
    pub reviewers: Vec<String>,
    pub affected_paths: Vec<String>,
    pub priority_score: u32,
    /// `high` | `medium` | `low`
    pub priority: String,
    pub suggested_check_title: String,
    pub suggested_check_snippet: String,
    pub can_apply_to_harness: bool,
    pub signals: Vec<ReviewSignal>,
}

/// 改善バックログ項目のステータス（改善サイクルを回すための状態）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImprovementStatus {
    Open,
    InProgress,
    Implemented,
    Verified,
    WontFix,
}

/// 改善を回すためのアクションアイテム。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImprovementActionItem {
    pub id: String,
    pub pattern_id: Option<String>,
    pub title: String,
    pub description: String,
    pub category: PatternCategory,
    pub mechanizability: Mechanizability,
    pub mechanism: MechanismKind,
    /// `high` | `medium` | `low`
    pub priority: String,
    pub priority_score: u32,
    pub status: ImprovementStatus,
    pub owner: String,
    pub notes: String,
    pub implementation_pr: String,
    pub suggested_check_snippet: String,
    pub existing_gap: String,
    pub can_apply_to_harness: bool,
    /// 初回検出時の直近期間発生 PR 数。
    pub baseline_pr_count: usize,
    /// 最新スキャンでの発生 PR 数。
    pub latest_pr_count: usize,
    /// 最新スキャンでの発生シグナル総数。
    pub latest_occurrence_count: usize,
    pub evidence_prs: Vec<u64>,
    pub affected_paths: Vec<String>,
    /// `Implemented` または `Verified` なのに最新スキャンで再発したフラグ。
    pub recurrence_alert: bool,
    /// `Implemented` かつ最新スキャンで再発 0 件（`Verified` へ昇格可能）。
    pub ready_to_verify: bool,
    pub created_at: String,
    pub updated_at: String,
    pub status_changed_at: Option<String>,
    pub implemented_at: Option<String>,
}

/// 時系列の診断スナップショット（改善の推移を追跡）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSnapshot {
    pub id: String,
    pub scanned_at: String,
    pub repo_slug: String,
    pub days: u32,
    /// `github_gh` | `demo_sample` | `imported_json`
    pub data_source: String,
    pub total_prs: usize,
    pub prs_with_signals: usize,
    pub total_signals: usize,
    pub recurring_pattern_count: usize,
    pub mechanizable_signal_count: usize,
    pub mechanizable_ratio_pct: u32,
    pub open_improvements: usize,
    pub in_progress_improvements: usize,
    pub implemented_improvements: usize,
    pub verified_improvements: usize,
    pub recurrence_alert_count: usize,
}

/// 任意の `claude -p` 読み取り専用深掘り分析結果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiDeepAnalysis {
    pub generated_at: String,
    pub model: String,
    pub executive_summary: String,
    pub findings: Vec<AiDeepFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiDeepFinding {
    pub title: String,
    pub category: PatternCategory,
    pub mechanizability: Mechanizability,
    pub mechanism: MechanismKind,
    pub rationale: String,
    pub suggested_check: String,
    pub related_prs: Vec<u64>,
}

/// PR 調査で指摘を反復パターンへまとめるエンジン。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScanEngine {
    /// キーワードと規則による分類（`claude` を使わない）。
    #[default]
    Rules,
    /// 読み取り専用の `claude -p` による分類。
    Ai,
}

/// AI モードの PR 調査の実行情報。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiScanMeta {
    pub generated_at: String,
    pub model: String,
    pub summary: String,
    /// Claude に渡した指摘数。上限を超えた古い指摘は渡さない。
    pub analyzed_signals: usize,
    pub total_signals: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiPreflightReadiness {
    Ready,
    NeedsAttention,
    Blocked,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiPreflightStatus {
    Ok,
    Warning,
    Missing,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiPreflightCheck {
    pub area: String,
    pub status: AiPreflightStatus,
    pub detail: String,
    #[serde(default)]
    pub evidence_paths: Vec<String>,
}

/// `claude -p` による診断前の環境チェック結果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AiPreflightReport {
    pub generated_at: String,
    pub model: String,
    pub readiness: AiPreflightReadiness,
    pub summary: String,
    pub checks: Vec<AiPreflightCheck>,
    pub recommendations: Vec<String>,
}

/// ダッシュボードおよびコンソール連携用の集計サマリ。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WorkspaceSummary {
    pub total_prs: usize,
    pub prs_with_signals: usize,
    pub total_signals: usize,
    pub recurring_pattern_count: usize,
    pub full_auto_patterns: usize,
    pub semi_auto_patterns: usize,
    pub human_only_patterns: usize,
    pub mechanizable_signal_count: usize,
    pub mechanizable_ratio_pct: u32,
    pub open_count: usize,
    pub in_progress_count: usize,
    pub implemented_count: usize,
    pub verified_count: usize,
    pub wont_fix_count: usize,
    pub recurrence_alert_count: usize,
    pub ready_to_verify_count: usize,
    /// パターンの根拠になった障害対応 PR の件数。
    #[serde(default)]
    pub incident_fix_count: usize,
    /// パターンの根拠になったバグ修正 PR の件数。
    #[serde(default)]
    pub bug_fix_count: usize,
    pub category_counts: Vec<CategoryStat>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CategoryStat {
    pub category: PatternCategory,
    pub signal_count: usize,
    pub pattern_count: usize,
    pub pr_count: usize,
}

/// リポジトリ単位で永続化される PR レビュー診断の全体状態。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PrReviewWorkspaceState {
    pub repo_root: String,
    pub repo_slug: Option<String>,
    pub days: u32,
    pub include_bots: bool,
    pub last_scanned_at: Option<String>,
    pub data_source: Option<String>,
    pub inventory: RepoCheckInventory,
    pub prs: Vec<PrSummary>,
    pub patterns: Vec<RecurringPattern>,
    pub improvements: Vec<ImprovementActionItem>,
    pub snapshots: Vec<ScanSnapshot>,
    pub ai_insights: Option<AiDeepAnalysis>,
    /// 最新の調査で使ったエンジン。
    #[serde(default)]
    pub scan_engine: ScanEngine,
    /// 最新の調査が AI モードだった場合の実行情報。
    #[serde(default)]
    pub ai_scan: Option<AiScanMeta>,
    #[serde(default)]
    pub ai_preflight: Option<AiPreflightReport>,
    pub summary: WorkspaceSummary,
}

impl PrReviewWorkspaceState {
    pub fn empty(repo_root: &str, repo_slug: Option<String>, inventory: RepoCheckInventory) -> Self {
        Self {
            repo_root: repo_root.to_string(),
            repo_slug,
            days: 30,
            include_bots: false,
            last_scanned_at: None,
            data_source: None,
            inventory,
            prs: Vec::new(),
            patterns: Vec::new(),
            improvements: Vec::new(),
            snapshots: Vec::new(),
            ai_insights: None,
            scan_engine: ScanEngine::Rules,
            ai_scan: None,
            ai_preflight: None,
            summary: WorkspaceSummary::default(),
        }
    }
}

/// 収集器が返す生の PR レコード（GitHub GraphQL / インポート JSON / デモ共通形式）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawPullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub state: String,
    pub author: String,
    pub body: String,
    pub created_at: String,
    pub updated_at: String,
    pub merged_at: Option<String>,
    pub additions: u64,
    pub deletions: u64,
    pub changed_files: u64,
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub ci_status: String,
    #[serde(default)]
    pub ci_checks: Vec<String>,
    #[serde(default)]
    pub reviews: Vec<RawReview>,
    #[serde(default)]
    pub review_comments: Vec<RawReviewComment>,
    #[serde(default)]
    pub issue_comments: Vec<RawIssueComment>,
    #[serde(default)]
    pub labels: Vec<String>,
    /// PR のブランチ名。
    #[serde(default)]
    pub head_ref: String,
    /// この PR がクローズする Issue。
    #[serde(default)]
    pub linked_issues: Vec<RawLinkedIssue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawLinkedIssue {
    pub number: u64,
    pub title: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub labels: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawReview {
    pub author: String,
    pub is_bot: bool,
    pub state: String,
    pub body: String,
    pub submitted_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawReviewComment {
    pub author: String,
    pub is_bot: bool,
    pub body: String,
    pub path: Option<String>,
    pub line: Option<u64>,
    pub created_at: String,
    pub resolved: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawIssueComment {
    pub author: String,
    pub is_bot: bool,
    pub body: String,
    pub created_at: String,
}
