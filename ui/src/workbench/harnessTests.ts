// ハーネスの単体テスト（`.harness/tests`）の型と、画面に残す結果の決め方。

import type { HookStage } from '../types';

export type Outcome = 'not_matched' | 'allowed' | 'error' | 'ask' | 'blocked';
export type CaseStatus = 'passed' | 'failed' | 'not_run' | 'undetermined';

export interface TestGiven {
  stage: HookStage;
  tool?: string;
  target?: string;
  command?: string;
  input?: Record<string, unknown>;
  prompt?: string;
  source?: string;
  agent?: string;
}

export interface TestCaseReport {
  id: string;
  path: string;
  line: number;
  name: string;
  given: TestGiven;
  expect: { hook?: string; result: Outcome };
  status: CaseStatus;
  actual: Outcome | null;
  reason: string;
  matching: { status: 'matched' | 'not_matched' | 'missing' | 'undetermined'; reason: string; line: number | null };
  executions: { command: string; outcome: Outcome; reason: string; exit_code: number; stdout: string; stderr: string; duration_ms: number }[];
}

export interface TestReport {
  repo_root: string;
  settings_path: string;
  fingerprint: string;
  cases: TestCaseReport[];
  errors: { path: string; message: string }[];
}

/**
 * 照合だけの一覧を取り直したとき。テスト・設定・スクリプトが同じなら前の実行結果を残し、
 * 変わっていれば捨てて「未実行」に戻す。
 */
export function mergeListed(prev: TestReport | null, next: TestReport): TestReport {
  return prev && prev.repo_root === next.repo_root && prev.fingerprint === next.fingerprint ? prev : next;
}

/** 一部だけを実行したとき。実行しなかったケースには、有効なら前の結果を残す。 */
export function mergeRan(prev: TestReport | null, next: TestReport, ids?: string[]): TestReport {
  const base = mergeListed(prev, next);
  if (!ids || base === next) return next;
  const old = new Map(base.cases.map((c) => [c.id, c]));
  return { ...next, cases: next.cases.map((c) => (ids.includes(c.id) ? c : (old.get(c.id) ?? c))) };
}

/** 直す必要があるものを先に並べる。同じ状態の中では書かれた順を保つ。 */
export function sortCases(cases: TestCaseReport[]): TestCaseReport[] {
  const rank: Record<CaseStatus, number> = { failed: 0, undetermined: 1, not_run: 2, passed: 3 };
  return [...cases].sort((a, b) => rank[a.status] - rank[b.status]);
}

export function countBy(cases: TestCaseReport[]): Record<CaseStatus, number> {
  const n: Record<CaseStatus, number> = { passed: 0, failed: 0, not_run: 0, undetermined: 0 };
  for (const c of cases) n[c.status]++;
  return n;
}

const OUTCOMES: Record<Outcome, [string, string]> = {
  blocked: ['拒否', 'Blocked'],
  allowed: ['通過', 'Allowed'],
  ask: ['確認', 'Ask'],
  not_matched: ['対象外', 'Not matched'],
  error: ['Hook の失敗', 'Hook error'],
};
export const outcomeLabel = (o: Outcome, L: (ja: string, en: string) => string) => L(...OUTCOMES[o]);

/** そのイベントで期待値に選べる結果。`hc_core::harness_test` の検証と同じ規則。 */
export function expectable(stage: HookStage): Outcome[] {
  if (stage === 'PreToolUse') return ['blocked', 'allowed', 'ask', 'not_matched'];
  if (stage === 'SessionStart') return ['allowed', 'not_matched'];
  return ['blocked', 'allowed', 'not_matched'];
}
