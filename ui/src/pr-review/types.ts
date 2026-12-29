import type { TransactionPlan } from '../types';

export type SignalSource =
  | 'review_thread'
  | 'review_body'
  | 'issue_comment'
  | 'pr_checklist'
  | 'bug_fix'
  | 'incident_fix';

export type PatternCategory =
  | 'formatting_style'
  | 'type_safety'
  | 'test_coverage'
  | 'security'
  | 'error_handling'
  | 'architecture_boundary'
  | 'schema_migration'
  | 'docs_pr_hygiene'
  | 'performance'
  | 'business_logic';

export type Mechanizability = 'full_auto' | 'semi_auto' | 'human_only';

export type MechanismKind =
  | 'linter_rule'
  | 'ci_check'
  | 'claude_hook'
  | 'harness_rule'
  | 'regression_test'
  | 'spec_gate'
  | 'pr_guard';

export type ImprovementStatus =
  | 'open'
  | 'in_progress'
  | 'implemented'
  | 'verified'
  | 'wont_fix';

export type ApplyTargetKind = 'harness_rule' | 'stop_hook' | 'prose_spec';

export interface PrReviewPreflight {
  git_available: boolean;
  gh_available: boolean;
  gh_authenticated: boolean;
  gh_user: string | null;
  detected_repo: string | null;
  remote_host: string | null;
  default_branch: string | null;
  claude_available: boolean;
  claude_issue: string | null;
  warnings: string[];
}

export interface RepoCheckInventory {
  languages: string[];
  ci_workflows: string[];
  linters: string[];
  test_runners: string[];
  harness_hooks: string[];
  harness_rules: string[];
  has_pr_template: boolean;
  has_codeowners: boolean;
  has_specs: boolean;
}

export interface PrSummary {
  number: number;
  title: string;
  url: string;
  state: string;
  author: string;
  created_at: string;
  updated_at: string;
  merged_at: string | null;
  additions: number;
  deletions: number;
  changed_files: number;
  files: string[];
  review_count: number;
  comment_count: number;
  changes_requested_count: number;
  ci_status: string;
  ci_checks: string[];
  signal_count: number;
}

export interface ReviewSignal {
  id: string;
  pr_number: number;
  pr_title: string;
  pr_url: string;
  source: SignalSource;
  author: string;
  is_bot: boolean;
  created_at: string;
  file_path: string | null;
  line: number | null;
  body: string;
  excerpt: string;
  resolved: boolean | null;
  category: PatternCategory;
  keywords: string[];
}

export interface RecurringPattern {
  id: string;
  title: string;
  summary: string;
  category: PatternCategory;
  mechanizability: Mechanizability;
  recommended_mechanism: MechanismKind;
  rationale: string;
  existing_gap: string;
  occurrence_count: number;
  pr_count: number;
  pr_numbers: number[];
  reviewers: string[];
  affected_paths: string[];
  priority_score: number;
  priority: 'high' | 'medium' | 'low' | string;
  suggested_check_title: string;
  suggested_check_snippet: string;
  can_apply_to_harness: boolean;
  signals: ReviewSignal[];
}

export interface ImprovementActionItem {
  id: string;
  pattern_id: string | null;
  title: string;
  description: string;
  category: PatternCategory;
  mechanizability: Mechanizability;
  mechanism: MechanismKind;
  priority: 'high' | 'medium' | 'low' | string;
  priority_score: number;
  status: ImprovementStatus;
  owner: string;
  notes: string;
  implementation_pr: string;
  suggested_check_snippet: string;
  existing_gap: string;
  can_apply_to_harness: boolean;
  baseline_pr_count: number;
  latest_pr_count: number;
  latest_occurrence_count: number;
  evidence_prs: number[];
  affected_paths: string[];
  recurrence_alert: boolean;
  ready_to_verify: boolean;
  created_at: string;
  updated_at: string;
  status_changed_at: string | null;
  implemented_at: string | null;
}

export interface ScanSnapshot {
  id: string;
  scanned_at: string;
  repo_slug: string;
  days: number;
  data_source: string;
  total_prs: number;
  prs_with_signals: number;
  total_signals: number;
  recurring_pattern_count: number;
  mechanizable_signal_count: number;
  mechanizable_ratio_pct: number;
  open_improvements: number;
  in_progress_improvements: number;
  implemented_improvements: number;
  verified_improvements: number;
  recurrence_alert_count: number;
}

export interface AiDeepFinding {
  title: string;
  category: PatternCategory;
  mechanizability: Mechanizability;
  mechanism: MechanismKind;
  rationale: string;
  suggested_check: string;
  related_prs: number[];
}

export interface AiDeepAnalysis {
  generated_at: string;
  model: string;
  executive_summary: string;
  findings: AiDeepFinding[];
}

/** Diff にできず、人が手で適用する AI の提案。 */
export interface AiManualSuggestion {
  rel_path: string;
  content: string;
  rationale: string;
  /** AI がハーネスファイルとして出したが Studio が受け付けなかった理由。 */
  blocked_reason: string | null;
}

/** 改善アイテムごとの AI 修正案（`claude -p` 読み取り専用）。 */
export interface AiPlanResult {
  improvement_id: string;
  generated_at: string;
  model: string;
  summary: string;
  no_change_reason: string | null;
  plan: TransactionPlan | null;
  manual_suggestions: AiManualSuggestion[];
  registered_stop_hooks: string[];
}

/** 指摘を反復パターンへまとめるエンジン。`ai` は読み取り専用の `claude -p`。 */
export type ScanEngine = 'rules' | 'ai';

export interface AiScanMeta {
  generated_at: string;
  model: string;
  summary: string;
  analyzed_signals: number;
  total_signals: number;
}

export interface AiPreflightCheck {
  area: string;
  status: 'ok' | 'warning' | 'missing';
  detail: string;
  evidence_paths: string[];
}

/** `claude -p` による診断前の環境チェック結果。 */
export interface AiPreflightReport {
  generated_at: string;
  model: string;
  readiness: 'ready' | 'needs_attention' | 'blocked';
  summary: string;
  checks: AiPreflightCheck[];
  recommendations: string[];
}

export interface CategoryStat {
  category: PatternCategory;
  signal_count: number;
  pattern_count: number;
  pr_count: number;
}

export interface WorkspaceSummary {
  total_prs: number;
  prs_with_signals: number;
  total_signals: number;
  recurring_pattern_count: number;
  full_auto_patterns: number;
  semi_auto_patterns: number;
  human_only_patterns: number;
  mechanizable_signal_count: number;
  mechanizable_ratio_pct: number;
  open_count: number;
  in_progress_count: number;
  implemented_count: number;
  verified_count: number;
  wont_fix_count: number;
  recurrence_alert_count: number;
  ready_to_verify_count: number;
  incident_fix_count: number;
  bug_fix_count: number;
  category_counts: CategoryStat[];
}

export interface PrReviewWorkspaceState {
  repo_root: string;
  repo_slug: string | null;
  days: number;
  include_bots: boolean;
  last_scanned_at: string | null;
  data_source: string | null;
  inventory: RepoCheckInventory;
  prs: PrSummary[];
  patterns: RecurringPattern[];
  improvements: ImprovementActionItem[];
  snapshots: ScanSnapshot[];
  ai_insights: AiDeepAnalysis | null;
  scan_engine: ScanEngine;
  ai_scan: AiScanMeta | null;
  ai_preflight: AiPreflightReport | null;
  summary: WorkspaceSummary;
}

export const CATEGORY_LABELS: Record<PatternCategory, { ja: string; en: string }> = {
  formatting_style: { ja: 'フォーマット・命名', en: 'Formatting & Naming' },
  type_safety: { ja: '型安全性・Nullチェック', en: 'Type Safety' },
  test_coverage: { ja: 'テスト不足・回帰テスト', en: 'Missing Tests' },
  security: { ja: 'セキュリティ・認可', en: 'Security & Auth' },
  error_handling: { ja: 'エラー処理・ログ', en: 'Error Handling' },
  architecture_boundary: { ja: '依存境界・設計', en: 'Architecture Boundary' },
  schema_migration: { ja: 'マイグレーション・互換性', en: 'Schema & Migration' },
  docs_pr_hygiene: { ja: 'PR説明・ドキュメント', en: 'Docs & PR Hygiene' },
  performance: { ja: 'パフォーマンス・N+1', en: 'Performance' },
  business_logic: { ja: '業務仕様・手確認', en: 'Business Logic & Manual' },
};

/** レビュー指摘ではなく、実際に起きた障害・バグの記録を示すバッジ。 */
export const PAST_BUG_META: Record<
  'incident_fix' | 'bug_fix',
  { ja: string; en: string; badgeClass: string }
> = {
  incident_fix: {
    ja: '過去の障害',
    en: 'Past Incident',
    badgeClass: 'bg-rose-500/15 text-rose-300 border-rose-500/40',
  },
  bug_fix: {
    ja: '過去のバグ',
    en: 'Past Bug',
    badgeClass: 'bg-orange-500/15 text-orange-300 border-orange-500/40',
  },
};

/** パターンの根拠に含まれる障害・バグの種類。障害を優先し、なければ null。 */
export function pastBugKind(
  signals: ReviewSignal[] | undefined,
): keyof typeof PAST_BUG_META | null {
  if (signals?.some((s) => s.source === 'incident_fix')) return 'incident_fix';
  if (signals?.some((s) => s.source === 'bug_fix')) return 'bug_fix';
  return null;
}

export const MECHANIZABILITY_META: Record<
  Mechanizability,
  { ja: string; en: string; badgeClass: string }
> = {
  full_auto: {
    ja: '完全機械化',
    en: 'Full Auto',
    badgeClass: 'bg-emerald-500/15 text-emerald-300 border-emerald-500/35',
  },
  semi_auto: {
    ja: '半自動化',
    en: 'Semi-Auto',
    badgeClass: 'bg-sky-500/15 text-sky-300 border-sky-500/35',
  },
  human_only: {
    ja: '人に残す',
    en: 'Human Judgment',
    badgeClass: 'bg-amber-500/15 text-amber-300 border-amber-500/35',
  },
};

export const MECHANISM_LABELS: Record<MechanismKind, { ja: string; en: string }> = {
  linter_rule: { ja: 'Linter / Formatter', en: 'Linter / Formatter' },
  ci_check: { ja: 'CI 必須チェック', en: 'CI Required Check' },
  claude_hook: { ja: 'Claude Hook / Script', en: 'Claude Hook / Script' },
  harness_rule: { ja: 'ハーネスルール', en: 'Harness Rule' },
  regression_test: { ja: '回帰テスト', en: 'Regression Test' },
  spec_gate: { ja: '仕様・決定表ゲート', en: 'Spec / Decision Table' },
  pr_guard: { ja: 'PR テンプレート / ガード', en: 'PR Template / Guard' },
};

export const STATUS_META: Record<
  ImprovementStatus,
  { ja: string; en: string; badgeClass: string }
> = {
  open: {
    ja: '未着手',
    en: 'Open',
    badgeClass: 'bg-slate-700/60 text-slate-200 border-slate-600/60',
  },
  in_progress: {
    ja: '対応中',
    en: 'In Progress',
    badgeClass: 'bg-indigo-500/20 text-indigo-200 border-indigo-500/45',
  },
  implemented: {
    ja: '導入済み',
    en: 'Implemented',
    badgeClass: 'bg-sky-500/20 text-sky-200 border-sky-500/45',
  },
  verified: {
    ja: '検証済み',
    en: 'Verified',
    badgeClass: 'bg-emerald-500/20 text-emerald-200 border-emerald-500/45',
  },
  wont_fix: {
    ja: '人手維持',
    en: 'Keep Manual',
    badgeClass: 'bg-amber-500/15 text-amber-200 border-amber-500/35',
  },
};
