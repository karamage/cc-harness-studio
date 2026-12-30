import { getCurrentLocale } from './i18n';
import type {
  AiPreflightStatus,
  ApprovedAutoCandidate,
  AutoRunRecord,
  AutoStatusResponse,
  ContextSimulationResult,
  CreatePrResult,
  ExecutionRun,
  HarnessGraph,
  McpSelection,
  Overview,
  HookStage,
  HookTestResult,
  LoopGraph,
  PermissionPolicy,
  SnapshotMeta,
  ToolPermissionMatrix,
  TransactionPlan,
} from './types';
import type { PrReviewPreflight } from './pr-review/types';
import type { BehaviorDiff } from './workbench/behavior';
import type { Outcome, TestGiven, TestReport } from './workbench/harnessTests';
import { KEEP_ALIVE_HEADER, unwrapResponse } from './keepAlive';

export class ApiHttpError extends Error {
  status: number;
  constructor(status: number, message: string) {
    super(message);
    this.status = status;
  }
}

export async function request<T>(url: string, init?: RequestInit): Promise<T> {
  const startedAt = Date.now();
  // 応答が返らないまま切れると、WebKit は「TypeError: Load failed」としか言わない
  const disconnected = (e: unknown): never => {
    if (!(e instanceof TypeError)) throw e;
    const secs = Math.round((Date.now() - startedAt) / 1000);
    throw new Error(
      getCurrentLocale() === 'en'
        ? `The connection to Studio was lost after ${secs}s (${e.message}). Please try again.`
        : `Studio との通信が ${secs} 秒で切れました（${e.message}）。もう一度お試しください。`,
    );
  };
  const res = await fetch(url, {
    headers: {
      [KEEP_ALIVE_HEADER]: '1',
      'Content-Type': 'application/json',
      'Accept-Language': getCurrentLocale(),
      ...(init?.headers || {}),
    },
    ...init,
  }).catch(disconnected);
  // 本文を受け取り終える前の切断を、空の応答として扱わない
  const text = await res.text().catch(disconnected);
  const { status, data } = unwrapResponse(res.status, res.headers.has(KEEP_ALIVE_HEADER), text);
  if (status < 200 || status >= 300) {
    throw new ApiHttpError(status, data.error || `HTTP ${status}`);
  }
  return data as T;
}

export const api = {
  getOverview: () => request<Overview>('/api/overview'),

  getOverviewBase: () => request<Overview>('/api/overview?stage=base'),

  enrichOverview: (scan_generation: number, busy_paths: string[] = []) =>
    request<Overview>('/api/overview/enrich', {
      method: 'POST',
      body: JSON.stringify({ scan_generation, busy_paths }),
    }),

  getAutoStatus: () => request<AutoStatusResponse>('/api/auto/status'),

  startAuto: (payload: {
    repo_root: string;
    approved_candidates: ApprovedAutoCandidate[];
    busy_paths?: string[];
  }) =>
    request<AutoRunRecord>('/api/auto/start', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  stopAuto: () =>
    request<AutoStatusResponse>('/api/auto/stop', {
      method: 'POST',
    }),

  acknowledgeAuto: (run_id: string) =>
    request<AutoStatusResponse>('/api/auto/acknowledge', {
      method: 'POST',
      body: JSON.stringify({ run_id }),
    }),

  previewMcp: (selection: McpSelection) =>
    request<TransactionPlan>('/api/mcp/preview', {
      method: 'POST',
      body: JSON.stringify(selection),
    }),

  getGraph: () => request<HarnessGraph>('/api/graph'),

  getProjects: () =>
    request<{ current: string; recent: string[]; sample_repo: string | null }>('/api/projects'),

  openProject: (payload: { path?: string; pick_dialog?: boolean }) =>
    request<HarnessGraph>('/api/projects/open', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  simulateContext: (target_path: string, task_prompt: string) =>
    request<ContextSimulationResult>('/api/simulate/context', {
      method: 'POST',
      body: JSON.stringify({ target_path, task_prompt }),
    }),

  consolidateContext: () =>
    request<TransactionPlan>('/api/context/consolidate', { method: 'POST' }),

  wireNodes: (source_id: string, target_id: string) =>
    request<TransactionPlan>('/api/wire', {
      method: 'POST',
      body: JSON.stringify({ source_id, target_id }),
    }),

  createAsset: (payload: {
    kind: string;
    name: string;
    description?: string;
    template_id?: string;
    stage?: HookStage;
    matcher?: string;
    command?: string;
    target_dir?: string;
  }) =>
    request<TransactionPlan>('/api/assets/create', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  previewFileEdit: (rel_path: string, content: string, title?: string) =>
    request<TransactionPlan>('/api/file/preview', {
      method: 'POST',
      body: JSON.stringify({ rel_path, content, title }),
    }),

  updateAgent: (payload: {
    agent_name: string;
    model: string;
    description: string;
    matrix: ToolPermissionMatrix;
    body?: string;
  }) =>
    request<TransactionPlan>('/api/agents/update', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  saveGuardrails: (payload: {
    hooks: Array<{ id?: string; stage: HookStage; matcher: string; command: string }>;
    base_hooks: Array<{ id: string; command: string }>;
    permissions: PermissionPolicy;
  }) =>
    request<TransactionPlan>('/api/guardrails/save', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  compileSoftRule: (rule_id: string) =>
    request<TransactionPlan>('/api/rules/compile', {
      method: 'POST',
      body: JSON.stringify({ rule_id }),
    }),

  getWorkflowTemplates: () => request<LoopGraph[]>('/api/workflows/templates'),

  saveWorkflow: (graph: LoopGraph) =>
    request<TransactionPlan>('/api/workflows/save', {
      method: 'POST',
      body: JSON.stringify(graph),
    }),

  compileWorkflow: (
    graph: LoopGraph,
    options: {
      save_workflow_md: boolean;
      emit_slash_command: boolean;
      emit_gate_script: boolean;
      wire_stop_hook: boolean;
    },
  ) =>
    request<TransactionPlan>('/api/workflows/compile', {
      method: 'POST',
      body: JSON.stringify({ graph, options }),
    }),

  runWorkflow: (graph: LoopGraph, options: { execute_script_gates: boolean; task_input: string }) =>
    request<ExecutionRun>('/api/workflows/run', {
      method: 'POST',
      body: JSON.stringify({ graph, options }),
    }),

  quickFix: (quick_fix_id: string) =>
    request<TransactionPlan>('/api/diagnostics/quickfix', {
      method: 'POST',
      body: JSON.stringify({ quick_fix_id }),
    }),

  applyTransaction: (plan: TransactionPlan, selected_paths?: string[]) =>
    request<{ snapshot: SnapshotMeta; graph: HarnessGraph }>('/api/transactions/apply', {
      method: 'POST',
      body: JSON.stringify({ plan, selected_paths, mcp: plan.mcp }),
    }),

  prPreflight: () => request<PrReviewPreflight>('/api/transactions/pr-preflight'),

  createPr: (payload: {
    plan: TransactionPlan;
    selected_paths: string[];
    branch: string;
    base: string;
    title: string;
    body: string;
    draft: boolean;
  }) =>
    request<CreatePrResult>('/api/transactions/create-pr', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  getSnapshots: () => request<SnapshotMeta[]>('/api/snapshots'),

  rollbackSnapshot: (snapshot_id: string) =>
    request<{ restored_files: string[]; graph: HarnessGraph }>('/api/snapshots/rollback', {
      method: 'POST',
      body: JSON.stringify({ snapshot_id }),
    }),

  listHarnessTests: () => request<TestReport>('/api/harness-tests'),
  runHarnessTests: (repo_root: string, ids?: string[]) =>
    request<TestReport>('/api/harness-tests/run', { method: 'POST', body: JSON.stringify({ repo_root, ids }) }),
  planHarnessTest: (payload: { repo_root: string; name: string; given: TestGiven; hook_command: string; result: Outcome }) =>
    request<TransactionPlan>('/api/harness-tests/plan', { method: 'POST', body: JSON.stringify(payload) }),

  /** 変更案を適用する前と後を比べる。`run` を付けたときだけ、写しの中で Hook を起動する */
  compareBehavior: (repo_root: string, plan: TransactionPlan, opts: { run?: boolean; ids?: string[] } = {}) =>
    request<BehaviorDiff>('/api/harness-tests/compare', { method: 'POST', body: JSON.stringify({ repo_root, plan, ...opts }) }),

  testHook: (payload: {
    stage: HookStage;
    command: string;
    tool_name: string;
    file_path: string;
    shell_command?: string;
    custom_payload_json?: string;
  }) =>
    request<HookTestResult>('/api/hooks/test', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  getAiPreflight: () => request<AiPreflightStatus>('/api/ai/preflight'),

  runAiTask: (payload: { mode: string; goal: string; model: string }) =>
    request<ExecutionRun>('/api/ai/run', {
      method: 'POST',
      body: JSON.stringify(payload),
    }),

  getRuns: () => request<ExecutionRun[]>('/api/runs'),
};
