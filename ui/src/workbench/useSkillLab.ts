import { useEffect, useMemo, useRef, useState } from 'react';
import { useI18n } from '../i18n';
import type { TransactionPlan } from '../types';
import { runSkillTrials, workbenchApi } from './api';
import { createSignal } from './signal';
import { addTrial, affectsLab, countTrials, type TrialJob, type TrialRecords, type TriggerReport } from './skillLab';
import { isDirty, useWorkbench, workbench } from './store';

const DELAY = 300;

/** 試す Skill の `SKILL.md`。ほかの画面からも選べる */
export const labSkill = createSignal<string | null>(null);

/** 指定した Skill を選んで、下のパネルの「Skill の選択」を開く。App が受け取る。 */
export function openSkillLab(path?: string) {
  if (path) labSkill.set(path);
  window.dispatchEvent(new CustomEvent('hc:show-skill-lab'));
}

// 評価は時間も利用枠も使うので、タブを切り替えても結果と実行を残す
export const trialRecords = createSignal<TrialRecords>({});
export const trialRun = createSignal<{ done: number; total: number } | null>(null);
export const trialError = createSignal('');
/** 選んだモデル。null なら設定の値を使う。戻ってきたときに同じ結果を見せるため、画面の外に持つ */
export const trialModel = createSignal<string | null>(null);
export const trialTimes = createSignal(3);
let abort: AbortController | null = null;

export interface LabState {
  report: TriggerReport | null;
  /** `report` を作ったときの下書き */
  plan: TransactionPlan | null;
  error: string;
  /** 編集の後で、まだ `report` に反映していない */
  stale: boolean;
}

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

/** 下書きを含む内容で、キーワードの候補を調べる。モデルは呼ばない。 */
export function useSkillLab(skill: string | null): LabState {
  const { locale } = useI18n();
  const repo = useWorkbench((s) => s.repoRoot);
  const listing = useWorkbench((s) => s.listing);
  const docs = useWorkbench((s) => s.docs);
  const key = useMemo(
    () => JSON.stringify(Object.values(docs).filter((d) => affectsLab(d.path) && isDirty(d)).map((d) => [d.path, d.base, d.content])),
    [docs],
  );
  const [state, setState] = useState<LabState>({ report: null, plan: null, error: '', stale: true });
  const seq = useRef(0);
  const first = useRef(true);
  useEffect(() => {
    const mine = ++seq.current;
    setState((s) => ({ ...s, stale: true }));
    if (!repo) return;
    const timer = window.setTimeout(async () => {
      try {
        const paths = workbench.dirtyPaths().filter(affectsLab);
        const plan = paths.length ? await workbench.planFor(paths, '') : null;
        const report = await workbenchApi.skillLab(repo, skill, plan);
        if (mine === seq.current) setState({ report, plan, error: '', stale: false });
      } catch (e) {
        if (mine === seq.current) setState({ report: null, plan: null, error: message(e), stale: false });
      }
    }, first.current ? 0 : DELAY);
    first.current = false;
    return () => {
      window.clearTimeout(timer);
      seq.current++;
    };
  }, [repo, listing, key, skill, locale]);
  return state;
}

/** モデルに尋ねる。結果は届いた順に `trialRecords` へ入る。 */
export async function runTrials(report: TriggerReport, plan: TransactionPlan | null, model: string, jobs: TrialJob[]) {
  if (trialRun.get() || !report.skill || !jobs.length) return;
  const ac = new AbortController();
  abort = ac;
  trialError.set('');
  trialRun.set({ done: 0, total: countTrials(jobs) });
  try {
    await runSkillTrials(
      { repo_root: report.repo_root, skill: report.skill, plan, model, jobs },
      (ev) => {
        if (ac.signal.aborted) return;
        if (ev.type === 'error') trialError.set(ev.message);
        if (ev.type !== 'result' && ev.type !== 'failed') return;
        trialRecords.set(addTrial(trialRecords.get(), model, ev));
        const cur = trialRun.get();
        if (cur) trialRun.set({ ...cur, done: cur.done + 1 });
      },
      ac.signal,
    );
  } catch (e) {
    if (!ac.signal.aborted) trialError.set(message(e));
  } finally {
    if (abort === ac) {
      abort = null;
      trialRun.set(null);
    }
  }
}

/** 残りをやめる。届いた結果は残す。 */
export function stopTrials() {
  abort?.abort();
  abort = null;
  trialRun.set(null);
}
