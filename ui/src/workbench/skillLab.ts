// Skill の選択を試す画面の型と集計。`hc_core::skill_trigger`・`hc_runtime::skill_trial` と対になる。

export interface KeywordHit {
  name: string;
  words: string[];
  named: boolean;
}

export interface RequestCase {
  prompt: string;
  should_trigger: boolean;
  path: string;
  line: number;
}

export interface LabSide {
  name: string;
  /** AI に見せる一覧の内容から作る値。同じなら評価の結果をそのまま使える */
  fingerprint: string;
  skills: { name: string; path: string; description: string }[];
  /** 対象が一覧に載らない理由 */
  hidden: string | null;
  note: string | null;
  /** 依頼文ごとのキーワードの候補（`cases` と同じ並び） */
  candidates: KeywordHit[][];
}

export interface TriggerReport {
  repo_root: string;
  skills: { name: string; path: string; cases: number }[];
  skill: string | null;
  tests_path: string;
  cases: RequestCase[];
  errors: { path: string; message: string }[];
  /** 保存済みの内容。AI に見せる一覧が下書きと同じなら null */
  before: LabSide | null;
  after: LabSide | null;
}

export type TestEdit =
  | { kind: 'add'; prompt: string; should_trigger: boolean }
  | { kind: 'remove'; prompt: string }
  | { kind: 'flip'; prompt: string };

export interface TrialJob {
  side: 'before' | 'after';
  prompt: string;
  times: number;
}

export type TrialEvent =
  | { type: 'result'; fingerprint: string; prompt: string; skills: string[]; model: string | null }
  | { type: 'failed'; fingerprint: string; prompt: string; message: string }
  | { type: 'done' }
  | { type: 'error'; message: string };

/** 1 つの依頼文を、同じ一覧と同じモデルで試した記録。 */
export interface TrialRecord {
  /** 回ごとに選ばれた Skill */
  picks: string[][];
  /** 答えを得られなかった回の理由。選ばれなかった回とは分けて数える */
  failures: string[];
  /** 実際に応答したモデル */
  model: string | null;
}

export type TrialRecords = Record<string, TrialRecord>;

export const trialKey = (fingerprint: string, model: string, prompt: string) => JSON.stringify([fingerprint, model, prompt]);

const EMPTY: TrialRecord = { picks: [], failures: [], model: null };

export const recordOf = (records: TrialRecords, side: LabSide, model: string, prompt: string): TrialRecord =>
  records[trialKey(side.fingerprint, model, prompt)] ?? EMPTY;

export function addTrial(records: TrialRecords, model: string, ev: Extract<TrialEvent, { type: 'result' | 'failed' }>): TrialRecords {
  const key = trialKey(ev.fingerprint, model, ev.prompt);
  const cur = records[key] ?? EMPTY;
  const next =
    ev.type === 'result'
      ? { ...cur, picks: [...cur.picks, ev.skills], model: ev.model ?? cur.model }
      : { ...cur, failures: [...cur.failures, ev.message] };
  return { ...records, [key]: next };
}

const sidesOf = (r: TriggerReport) => (['before', 'after'] as const).flatMap((id) => (r[id] ? [{ id, side: r[id] }] : []));

/** まだ足りない回だけを数える。全部揃っていれば空になる。 */
export function missingJobs(r: TriggerReport, records: TrialRecords, model: string, times: number, prompts?: string[]): TrialJob[] {
  return sidesOf(r).flatMap(({ id, side }) =>
    r.cases
      .filter((c) => !prompts || prompts.includes(c.prompt))
      .map((c) => ({ side: id, prompt: c.prompt, times: times - recordOf(records, side, model, c.prompt).picks.length }))
      .filter((j) => j.times > 0),
  );
}

export const countTrials = (jobs: TrialJob[]) => jobs.reduce((n, j) => n + j.times, 0);

/** 試し直すために、いま表示している依頼文の記録を消す。`failuresOnly` なら失敗の記録だけを消す。 */
export function forget(r: TriggerReport, records: TrialRecords, model: string, opts: { prompts?: string[]; failuresOnly?: boolean } = {}): TrialRecords {
  const next = { ...records };
  for (const { side } of sidesOf(r)) {
    for (const c of r.cases) {
      if (opts.prompts && !opts.prompts.includes(c.prompt)) continue;
      const key = trialKey(side.fingerprint, model, c.prompt);
      if (!next[key]) continue;
      if (opts.failuresOnly) next[key] = { ...next[key], failures: [] };
      else delete next[key];
    }
  }
  return next;
}

export interface Score {
  /** 選ばれた回のうち、選ばれてほしい依頼だった割合。1 度も選ばれなければ null */
  precision: number | null;
  /** 選ばれてほしい依頼のうち、選ばれた回の割合。該当する回がなければ null */
  recall: number | null;
  trials: number;
  /** 1 回以上の答えがある依頼文の数 */
  evaluated: number;
  failures: number;
  /** 選ばれてほしい依頼で、代わりに、または一緒に選ばれた Skill（多い順） */
  rivals: [string, number][];
}

export function score(r: TriggerReport, side: LabSide, records: TrialRecords, model: string): Score {
  let hit = 0;
  let picked = 0;
  let wanted = 0;
  let trials = 0;
  let evaluated = 0;
  let failures = 0;
  const rivals = new Map<string, number>();
  for (const c of r.cases) {
    const rec = recordOf(records, side, model, c.prompt);
    failures += rec.failures.length;
    trials += rec.picks.length;
    if (rec.picks.length) evaluated++;
    for (const names of rec.picks) {
      const on = names.includes(side.name);
      if (on) picked++;
      if (!c.should_trigger) continue;
      wanted++;
      if (on) hit++;
      for (const n of names) if (n !== side.name) rivals.set(n, (rivals.get(n) ?? 0) + 1);
    }
  }
  return {
    precision: picked ? hit / picked : null,
    recall: wanted ? hit / wanted : null,
    trials,
    evaluated,
    failures,
    rivals: [...rivals].sort((a, b) => b[1] - a[1]),
  };
}

export type Verdict = 'pass' | 'mixed' | 'fail' | 'none';

/** 選ばれた回数と、期待どおりだったか。 */
export function judge(c: RequestCase, side: LabSide, rec: TrialRecord): { verdict: Verdict; hits: number; total: number; others: [string, number][] } {
  const total = rec.picks.length;
  const hits = rec.picks.filter((p) => p.includes(side.name)).length;
  const good = c.should_trigger ? hits : total - hits;
  const others = new Map<string, number>();
  for (const n of rec.picks.flat()) if (n !== side.name) others.set(n, (others.get(n) ?? 0) + 1);
  return {
    verdict: !total ? 'none' : good === total ? 'pass' : good ? 'mixed' : 'fail',
    hits,
    total,
    others: [...others].sort((a, b) => b[1] - a[1]),
  };
}

export const percent = (v: number | null) => (v === null ? '—' : `${Math.round(v * 100)}%`);

/** AI に見せる一覧や依頼文に関わる下書き。 */
export const affectsLab = (path: string) =>
  /(^|\/)SKILL\.md$|^\.claude\/commands\/.+\.md$|^\.harness\/skill-tests\/|^\.claude\/settings\.json$/.test(path);
