import type { TransactionPlan } from '../types';

export type DoctorStatus = 'fail' | 'unknown' | 'pass' | 'na';
export type DoctorSeverity = 'critical' | 'warning' | 'info';
export type DoctorExportFormat = 'prompt' | 'json' | 'markdown' | 'sarif' | 'github' | 'human';
export type DoctorCategoryId =
  | 'context'
  | 'environment'
  | 'specification'
  | 'verification'
  | 'guardrails'
  | 'loop'
  | 'observability';

export interface DoctorEvidence {
  path: string;
  line: number | null;
  field: string | null;
}

export interface DoctorSummary {
  pass: number;
  fail: number;
  unknown: number;
  na: number;
  critical_failures: number;
  score: number | null;
  coverage: number | null;
}

export interface DoctorQuickFix {
  id: string;
  label_ja: string;
  label_en: string;
  target_hint: string;
}

export interface DoctorRuleItem {
  id: string;
  category: DoctorCategoryId;
  severity: DoctorSeverity;
  status: DoctorStatus;
  title_ja: string;
  title_en: string;
  message: string;
  message_en: string;
  evidence: DoctorEvidence[];
  remediation: string | null;
  remediation_en: string | null;
  baseline_status: 'new' | 'known' | null;
  quick_fix: DoctorQuickFix | null;
  studio_view: 'context' | 'guardrails' | 'mcp' | 'loops' | 'prose' | 'spec' | 'lab' | null;
}

export interface DoctorCategoryScore {
  id: DoctorCategoryId;
  label_ja: string;
  label_en: string;
  summary_ja: string;
  summary_en: string;
  summary: DoctorSummary;
  active: boolean;
}

export interface DoctorResolvedRule {
  id: string;
  previous_status: string;
  current_status: string;
  title_ja: string;
  title_en: string;
}

export interface DoctorBaselineDiff {
  active: boolean;
  file_exists: boolean;
  source_path: string;
  baseline_score: number | null;
  score_delta: number | null;
  new_issues: number;
  known_issues: number;
  resolved_count: number;
  resolved_rules: DoctorResolvedRule[];
  parse_error: string | null;
}

export interface DoctorReport {
  schema: string;
  doctor_version: string;
  repo_name: string;
  scope: DoctorCategoryId[];
  skipped: string[];
  summary: DoctorSummary;
  categories: DoctorCategoryScore[];
  results: DoctorRuleItem[];
  baseline: DoctorBaselineDiff;
  evidence_file_count: number;
  fixable_count: number;
}

export interface DoctorDiagnoseRequest {
  scope?: string[];
  skip?: string[];
  use_baseline?: boolean;
  baseline_json?: string | null;
}

export interface DoctorRuleExplanation {
  id: string;
  category: string;
  category_label_ja: string;
  category_label_en: string;
  severity: DoctorSeverity;
  title_ja: string;
  title_en: string;
  studio_view: string | null;
  detail_markdown: string;
  docs_url_ja: string;
  docs_url_en: string;
}

export interface DoctorEvidenceFile {
  path: string;
  content: string;
  writable: boolean;
  language: string;
  line_count: number;
  size_bytes: number;
  exists: boolean;
  resolved_line: number | null;
}

export interface DoctorExportOutput {
  format: DoctorExportFormat;
  filename: string;
  content: string;
}

/** Diff にできず、人が手で適用する AI の提案。 */
export interface DoctorAiManualSuggestion {
  rel_path: string;
  content: string;
  rationale: string;
  /** AI がハーネスファイルとして出したが Studio が受け付けなかった理由。 */
  blocked_reason: string | null;
}

/** Harness Doctor 指摘ごとの AI 修正案（`claude -p` 読み取り専用）。 */
export interface DoctorAiFixResult {
  rule_id: string;
  generated_at: string;
  model: string;
  summary: string;
  no_change_reason: string | null;
  plan: TransactionPlan | null;
  manual_suggestions: DoctorAiManualSuggestion[];
}
