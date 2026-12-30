// 変更案の「挙動の差分」の型と、並べ方・数え方。

import type { CaseStatus, Outcome, TestCaseReport } from './harnessTests';

export type CaseChange = 'changed' | 'unchanged' | 'not_run' | 'undetermined';

export interface CaseDiff {
  id: string;
  change: CaseChange;
  before: TestCaseReport;
  after: TestCaseReport;
}

export interface Change<T> {
  path: string;
  name: string;
  before: T | null;
  after: T | null;
}

export interface AgentTools {
  /** null は制限なし */
  tools: string[] | null;
  disallowed: string[];
}

export interface ContextChange {
  /** 空なら、どの作業でも常に読み込む分 */
  scopes: string[];
  before: number;
  after: number;
  layers: { path: string; before: number | null; after: number | null }[];
}

export interface BehaviorDiff {
  repo_root: string;
  settings_path: string;
  fingerprint: string;
  cases: CaseDiff[];
  dropped_tests: string[];
  errors: { path: string; message: string; in_draft: boolean }[];
  contexts: ContextChange[];
  skills: Change<{ description: string; auto: boolean }>[];
  agents: Change<AgentTools>[];
  permissions: { list: 'allow' | 'ask' | 'deny'; rule: string; added: boolean }[];
}

/** 結果が変わったものを先頭に、変わらないものを最後に並べる。 */
export function sortDiffs(cases: CaseDiff[]): CaseDiff[] {
  const rank = ({ change, after }: CaseDiff) => {
    if (change === 'changed') return after.status === 'failed' ? 0 : 1;
    if (after.status === 'failed') return 2;
    return change === 'undetermined' ? 3 : change === 'not_run' ? 4 : 5;
  };
  return [...cases].sort((a, b) => rank(a) - rank(b));
}

const stops = (o: Outcome) => o === 'blocked' || o === 'ask';

/** 操作を新たに通すようになるか、止めるようになるか。両方の結果が分かっているときだけ答える。 */
export function direction({ before, after }: CaseDiff): 'opens' | 'stops' | null {
  // ほかのイベントの「拒否」は、操作の実行を止めるものではない
  if (after.given.stage !== 'PreToolUse' && after.given.stage !== 'UserPromptSubmit') return null;
  const [b, a] = [knownOutcome(before), knownOutcome(after)];
  if (!b || !a || stops(b) === stops(a)) return null;
  return stops(b) ? 'opens' : 'stops';
}

/** 設定に無い Hook は呼ばれないので、「対象外」と同じに扱う。 */
export function knownOutcome(c: TestCaseReport): Outcome | null {
  return c.actual ?? (c.matching.status === 'missing' ? 'not_matched' : null);
}

export function summarize(d: BehaviorDiff) {
  const count = (f: (c: CaseDiff) => boolean) => d.cases.filter(f).length;
  const status = (s: CaseStatus) => count((c) => c.after.status === s);
  const changed = count((c) => c.change === 'changed');
  return {
    changed,
    opens: count((c) => direction(c) === 'opens'),
    stops: count((c) => direction(c) === 'stops'),
    failed: status('failed'),
    /** この変更で初めて失敗するもの */
    broken: count((c) => c.change === 'changed' && c.after.status === 'failed'),
    not_run: count((c) => c.change === 'not_run'),
    undetermined: count((c) => c.change === 'undetermined'),
    unchanged: count((c) => c.change === 'unchanged'),
    /** タブに出す件数。編集のたびに動くトークン数は数えない */
    notable: changed + d.dropped_tests.length + d.skills.length + d.agents.length + d.permissions.length,
  };
}

/** 一部のケースだけを実行したとき。実行しなかったケースには、内容が同じ間だけ前の結果を残す。 */
export function mergeCases(prev: BehaviorDiff | null, next: BehaviorDiff, ids?: string[]): BehaviorDiff {
  if (!ids || prev?.fingerprint !== next.fingerprint) return next;
  const old = new Map(prev.cases.map((c) => [c.id, c]));
  return { ...next, cases: next.cases.map((c) => (ids.includes(c.id) ? c : (old.get(c.id) ?? c))) };
}
