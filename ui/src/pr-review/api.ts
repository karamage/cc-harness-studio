import { request } from '../api';
import type { TransactionPlan } from '../types';
import type {
  AiPlanResult,
  ApplyTargetKind,
  ImprovementStatus,
  Mechanizability,
  MechanismKind,
  PatternCategory,
  PrReviewPreflight,
  PrReviewWorkspaceState,
  ScanEngine,
} from './types';

export const prReviewApi = {
  preflight: () => request<PrReviewPreflight>('/api/pr-review/preflight'),

  /** モデルはサーバーが設定画面の値を使う */
  aiPreflight: () =>
    request<PrReviewWorkspaceState>('/api/pr-review/ai-preflight', {
      method: 'POST',
      body: JSON.stringify({}),
    }),

  getState: () => request<PrReviewWorkspaceState>('/api/pr-review/state'),

  scan: (payload: {
    repo_slug?: string | null;
    days: number;
    include_bots: boolean;
    max_prs?: number;
    demo_mode?: boolean;
    engine?: ScanEngine;
  }) =>
    request<PrReviewWorkspaceState>('/api/pr-review/scan', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  importPrs: (payload: {
    repo_slug?: string | null;
    days: number;
    include_bots: boolean;
    prs: unknown[];
    engine?: ScanEngine;
  }) =>
    request<PrReviewWorkspaceState>('/api/pr-review/import', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  /** model を省略するとサーバーが設定画面の値を使う */
  aiAnalyze: (model?: string) =>
    request<PrReviewWorkspaceState>('/api/pr-review/ai-analyze', {
      method: 'POST',
      body: JSON.stringify({ model }),
    }),

  createImprovement: (payload: {
    title: string;
    description: string;
    category: PatternCategory;
    mechanizability: Mechanizability;
    mechanism: MechanismKind;
    priority: string;
    owner?: string;
    suggested_check_snippet?: string;
    evidence_prs?: number[];
  }) =>
    request<PrReviewWorkspaceState>('/api/pr-review/improvements', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  updateImprovement: (payload: {
    id: string;
    status?: ImprovementStatus;
    owner?: string;
    notes?: string;
    implementation_pr?: string;
    title?: string;
    suggested_check_snippet?: string;
  }) =>
    request<PrReviewWorkspaceState>('/api/pr-review/improvements/update', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  deleteImprovement: (id: string) =>
    request<PrReviewWorkspaceState>('/api/pr-review/improvements/delete', {
      method: 'POST',
      body: JSON.stringify({ id }),
    }),

  previewPlan: (improvement_id: string, target: ApplyTargetKind) =>
    request<TransactionPlan>('/api/pr-review/improvements/preview-plan', {
      method: 'POST',
      body: JSON.stringify({ improvement_id, target }),
    }),

  /** model を省略するとサーバーが設定画面の値を使う */
  aiPlan: (improvement_id: string, model?: string) =>
    request<AiPlanResult>('/api/pr-review/improvements/ai-plan', {
      method: 'POST',
      body: JSON.stringify({ improvement_id, model }),
    }),

  fixPrompt: (payload: { improvement_id?: string; pattern_id?: string } = {}) =>
    request<{ prompt: string }>('/api/pr-review/prompt', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  exportMarkdown: () =>
    request<{ markdown: string; filename: string }>('/api/pr-review/export'),

  resetState: () =>
    request<PrReviewWorkspaceState>('/api/pr-review/reset', {
      method: 'POST',
    }),
};
