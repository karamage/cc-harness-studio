import { type KeyboardEvent, useEffect, useRef, useState } from 'react';
import { AlertTriangle, ArrowLeftRight, CheckCircle2, CircleDashed, CircleDot, FileText, Loader2, Play, Plus, RotateCcw, Square, Trash2, XCircle } from 'lucide-react';
import { useL } from '../i18n/useL';
import { ModelPicker } from '../settings/ModelPicker';
import { useSettings } from '../settings/SettingsContext';
import { useActions } from './actions';
import { workbenchApi } from './api';
import { openInEditor } from './open';
import {
  affectsLab,
  countTrials,
  forget,
  judge,
  type KeywordHit,
  type LabSide,
  missingJobs,
  percent,
  recordOf,
  type RequestCase,
  score,
  type TestEdit,
  type TriggerReport,
  type Verdict,
} from './skillLab';
import { useWorkbench, workbench } from './store';
import { labSkill, runTrials, stopTrials, trialError, trialModel, trialRecords, trialRun, trialTimes, useSkillLab } from './useSkillLab';

type L = (ja: string, en: string) => string;

const field = 'h-7 rounded-md border border-line-strong bg-base px-2 text-xs text-slate-100 outline-none focus:border-indigo-400';
const icon = 'grid h-6 w-6 place-items-center rounded text-slate-400 hover:bg-line-strong hover:text-slate-100 disabled:opacity-40';

/** `description` を編集しながら、どの依頼でその Skill が選ばれるかを試す。 */
export function SkillLabPanel() {
  const L = useL();
  const actions = useActions();
  const { settings } = useSettings();
  const active = useWorkbench((s) => s.active);
  const picked = labSkill.use();
  // エディタで SKILL.md を開いたら、その Skill に合わせる
  const followed = useRef<string | null>(picked);
  useEffect(() => {
    if (!active?.endsWith('/SKILL.md') || followed.current === active) return;
    followed.current = active;
    labSkill.set(active);
  }, [active]);

  const { report, plan, error, stale } = useSkillLab(picked);
  const model = trialModel.use() ?? settings?.models.skill_lab ?? 'default';
  const times = trialTimes.use();
  const records = trialRecords.use();
  const run = trialRun.use();
  const runError = trialError.use();
  const editing = useRef(false);
  const drafts = useWorkbench((s) => workbenchDrafts(s.docs, report));

  if (!report) {
    return (
      <div role={error ? 'alert' : 'status'} className="grid h-full place-items-center whitespace-pre-wrap px-6 text-center text-xs text-slate-400">
        {error || L('調べています…', 'Checking…')}
      </div>
    );
  }
  const { after, before } = report;
  if (!after || !report.skill) {
    return (
      <div className="grid h-full place-content-center justify-items-center gap-3 px-6 text-center text-xs text-slate-400">
        {L('このリポジトリには Skill がまだありません。', 'This repository has no skills yet.')}
        <button type="button" onClick={() => actions.openCreate('skill')} className="h-7 rounded-md bg-indigo-600 px-3 font-medium text-white hover:bg-indigo-500">
          {L('Skill を作る', 'Create a skill')}
        </button>
      </div>
    );
  }

  const start = (prompts?: string[], again = false) => {
    trialRecords.set(forget(report, trialRecords.get(), model, { prompts, failuresOnly: !again }));
    void runTrials(report, plan, model, missingJobs(report, trialRecords.get(), model, times, prompts));
  };
  /** 依頼文の編集は下書きにする。書き込むのは差分を確認した後 */
  const edit = async (path: string, change: TestEdit): Promise<boolean> => {
    if (editing.current) return false;
    editing.current = true;
    try {
      const doc = await workbench.load(path);
      if (doc?.status !== 'ready') throw new Error(doc?.error ?? path);
      const next = await workbenchApi.editSkillTests(doc.content, after.name, change);
      if (!workbench.draft(path, doc.content, next)) throw new Error(L(`${path} が編集中に変わりました。もう一度試してください`, `${path} changed while editing. Try again`));
      return true;
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
      return false;
    } finally {
      editing.current = false;
    }
  };
  const review = async () => {
    try {
      actions.stage(await workbench.planFor(drafts, L(`Skill「${after.name}」の説明と依頼文`, `Description and requests for “${after.name}”`)));
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    }
  };

  const missing = missingJobs(report, records, model, times);
  const all = countTrials(missingJobs(report, {}, model, times));
  const again = !missing.length;
  const count = again ? all : countTrials(missing);
  const blocked = !actions.aiAvailable
    ? L('claude CLI が使えないため、評価できません', 'The claude CLI is not available')
    : (after.hidden ?? (!report.cases.length ? L('先に依頼文を追加してください', 'Add a request first') : ''));
  const groups = [true, false].map((on) => ({ on, rows: report.cases.map((c, i) => ({ c, i })).filter(({ c }) => c.should_trigger === on) }));

  return (
    <div className="@container flex h-full flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-2 px-3 py-2 text-xs">
        <select aria-label={L('試す Skill', 'Skill to try')} value={report.skill} onChange={(e) => {
            trialError.set('');
            labSkill.set(e.target.value);
          }} className={`${field} max-w-56`}>
          {report.skills.map((s) => (
            <option key={s.path} value={s.path}>
              {s.name}
              {report.skills.some((o) => o !== s && o.name === s.name) ? ` — ${s.path}` : ''}
              {s.cases ? ` (${s.cases})` : ''}
            </option>
          ))}
        </select>
        <button type="button" title={L('SKILL.md を開く', 'Open SKILL.md')} aria-label={L('SKILL.md を開く', 'Open SKILL.md')} onClick={() => openInEditor(report.skill!)} className={icon}>
          <FileText className="h-3.5 w-3.5" />
        </button>
        <span className="flex-1" />
        {drafts.length > 0 && (
          <button type="button" onClick={() => void review()} className="h-7 rounded-md border border-line-strong px-2.5 text-slate-200 hover:bg-hover">
            {L(`変更を確認（${drafts.length}）`, `Review changes (${drafts.length})`)}
          </button>
        )}
        <ModelPicker value={model} onChange={(m) => trialModel.set(m)} en={L('ja', 'en') === 'en'} disabled={!!run} optionPrefix={L('モデル: ', 'Model: ')} />
        <select aria-label={L('依頼文ごとの試行回数', 'Trials per request')} value={times} disabled={!!run} onChange={(e) => trialTimes.set(Number(e.target.value))} className={field}>
          {[1, 3, 5, 10].map((n) => (
            <option key={n} value={n}>
              {L(`各 ${n} 回`, `${n}× each`)}
            </option>
          ))}
        </select>
        {run ? (
          <button type="button" onClick={stopTrials} className="flex h-7 items-center gap-1.5 rounded-md bg-hover px-3 font-medium tabular-nums text-slate-100 hover:bg-line-strong">
            <Square className="h-3 w-3" />
            {L(`止める ${run.done}/${run.total}`, `Stop ${run.done}/${run.total}`)}
          </button>
        ) : (
          <button
            type="button"
            disabled={!!blocked || stale}
            onClick={() => start(undefined, again)}
            title={
              blocked ||
              L(
                `claude を ${count} 回呼びます。${before ? '保存済みと下書きの両方を試します。' : ''}Skill は実行しません`,
                `Calls claude ${count} times. ${before ? 'Tries both the saved and the edited version. ' : ''}Skills are not run`,
              )
            }
            className="flex h-7 items-center gap-1.5 rounded-md bg-indigo-600 px-3 font-medium text-white hover:bg-indigo-500 disabled:opacity-40"
          >
            {again && all ? <RotateCcw className="h-3 w-3" /> : <Play className="h-3 w-3" />}
            {again && all ? L(`評価し直す（${count} 回）`, `Run again (${count})`) : L(`モデルで評価（${count} 回）`, `Ask the model (${count})`)}
          </button>
        )}
      </div>

      <div aria-busy={stale} className={`min-h-0 flex-1 overflow-y-auto border-t border-line pb-3 text-xs ${stale ? 'opacity-60' : ''}`}>
        {report.errors.map((e) => (
          <button key={e.path} type="button" onClick={() => openInEditor(e.path)} className="flex w-full items-start gap-2 border-b border-rose-400/20 bg-rose-400/10 px-3 py-1.5 text-left text-rose-200">
            <XCircle className="mt-0.5 h-3 w-3 shrink-0" />
            <span className="min-w-0 break-words">
              {L(`${e.path} を読めません`, `Cannot read ${e.path}`)}: {e.message}
            </span>
          </button>
        ))}
        {runError && (
          <p role="alert" className="flex items-start gap-2 border-b border-rose-400/20 bg-rose-400/10 px-3 py-1.5 text-rose-200">
            <XCircle className="mt-0.5 h-3 w-3 shrink-0" />
            <span className="min-w-0 break-words">{L(`評価できませんでした: ${runError}`, `The run failed: ${runError}`)}</span>
          </p>
        )}
        {(after.hidden ?? after.note) && (
          <p className="flex items-start gap-2 border-b border-amber-400/20 bg-amber-400/10 px-3 py-1.5 text-amber-200">
            <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
            {after.hidden ?? after.note}
          </p>
        )}
        <Summary report={report} model={model} />
        <table className="w-full table-fixed text-left">
          <thead className="text-[11px] text-slate-500">
            <tr>
              <th className="py-1 pl-3 font-normal">{L('依頼文', 'Request')}</th>
              <th className="w-[30%] py-1 font-normal" title={L('依頼文と、名前か説明の両方にある語から推測した候補です。モデルは使いません', 'Guessed from words shared with the name or description. No model is used')}>
                {L('キーワードの候補', 'Keyword guess')}
              </th>
              <th className="w-[26%] py-1 font-normal">{L('モデルが選んだ回数', 'Chosen by the model')}</th>
              <th className="w-24 py-1 pr-3">
                <span className="sr-only">{L('操作', 'Actions')}</span>
              </th>
            </tr>
          </thead>
          {groups.map(({ on, rows }) => (
            <tbody key={String(on)}>
              <tr>
                <th colSpan={4} scope="rowgroup" className="px-3 pb-1 pt-2 text-[11px] font-medium text-slate-300">
                  {on ? L(`「${after.name}」が選ばれてほしい依頼`, `Should choose “${after.name}”`) : L(`「${after.name}」が選ばれてほしくない依頼`, `Should not choose “${after.name}”`)}
                </th>
              </tr>
              {rows.map(({ c, i }) => (
                <Row key={c.prompt} c={c} i={i} report={report} model={model} busy={!!run || !!blocked || stale} onEdit={(e) => void edit(c.path, e)} onRun={(redo) => start([c.prompt], redo)} />
              ))}
              <tr>
                <td colSpan={4} className="px-3 py-1">
                  <AddRequest on={on} L={L} onAdd={(prompt) => edit(report.tests_path, { kind: 'add', prompt, should_trigger: on })} />
                </td>
              </tr>
            </tbody>
          ))}
        </table>
        <p className="px-3 pt-2 text-[11px] leading-relaxed text-slate-500">
          {L(
            `モデルには、このリポジトリの Skill とコマンド ${after.skills.length} 件の名前と説明だけを見せて尋ねます。会話の流れ、個人設定やプラグインの Skill は含まないので、実際の選択と違うことがあります。`,
            `The model sees only the names and descriptions of the ${after.skills.length} skills and commands in this repository. Conversation context and personal or plugin skills are not included, so real sessions can differ.`,
          )}
        </p>
      </div>
    </div>
  );
}

/** この Skill の説明と依頼文のうち、まだ書き込んでいないもの。 */
function workbenchDrafts(docs: ReturnType<typeof workbench.get>['docs'], report: TriggerReport | null): string[] {
  const next = !report ? [] : [report.skill, report.tests_path, ...report.cases.map((c) => c.path)].filter((p, i, a): p is string => !!p && a.indexOf(p) === i && affectsLab(p) && isPending(docs[p]));
  // 選択の結果が同じ間は同じ配列を返し、無限に描き直さない
  if (next.join('\n') !== lastDrafts.join('\n')) lastDrafts = next;
  return lastDrafts;
}
let lastDrafts: string[] = [];
const isPending = (d: ReturnType<typeof workbench.get>['docs'][string] | undefined) => !!d && d.status === 'ready' && d.content !== (d.base ?? '');

function AddRequest({ on, L, onAdd }: { on: boolean; L: L; onAdd: (prompt: string) => Promise<boolean> }) {
  const [text, setText] = useState('');
  const submit = async () => {
    const prompt = text.trim().replace(/\s*\n\s*/g, ' ');
    if (prompt && (await onAdd(prompt))) setText('');
  };
  const onKey = (e: KeyboardEvent) => {
    // 変換を確定する Enter では追加しない
    if (e.key !== 'Enter' || e.nativeEvent.isComposing || e.keyCode === 229) return;
    e.preventDefault();
    void submit();
  };
  const name = on ? L('選ばれてほしい依頼文を追加', 'Add a request that should choose it') : L('選ばれてほしくない依頼文を追加', 'Add a request that should not choose it');
  return (
    <div className="flex items-center gap-1">
      <input
        value={text}
        onChange={(e) => setText(e.target.value)}
        onKeyDown={onKey}
        aria-label={name}
        placeholder={on ? L('依頼文を追加（例: DBにカラムを追加して）', 'Add a request (e.g. Add a database column)') : L('依頼文を追加（例: マイグレーションをレビューして）', 'Add a request (e.g. Review this migration)')}
        className={`${field} min-w-0 flex-1 placeholder:text-slate-500`}
      />
      <button type="button" title={name} aria-label={name} disabled={!text.trim()} onClick={() => void submit()} className={icon}>
        <Plus className="h-3.5 w-3.5" />
      </button>
    </div>
  );
}

function Summary({ report, model }: { report: TriggerReport; model: string }) {
  const L = useL();
  const records = trialRecords.use();
  if (!report.after || !report.cases.length) return null;
  const now = score(report, report.after, records, model);
  const old = report.before && score(report, report.before, records, model);
  if (!now.trials && !old?.trials && !now.failures) {
    return <p className="px-3 pt-2 text-slate-400">{L('モデルではまだ評価していません。キーワードの候補は目安です。', 'Not tried with the model yet. The keyword guess is only a rough hint.')}</p>;
  }
  const used = report.cases.map((c) => recordOf(records, report.after!, model, c.prompt).model).find(Boolean) ?? report.cases.map((c) => (report.before ? recordOf(records, report.before, model, c.prompt).model : null)).find(Boolean);
  const metric = (name: string, title: string, key: 'precision' | 'recall') => {
    const [a, b] = [old?.[key] ?? null, now[key]];
    const tone = !old || a === null || b === null || a === b ? 'text-slate-100' : b > a ? 'text-emerald-300' : 'text-rose-300';
    return (
      <span title={title} className="whitespace-nowrap">
        <span className="text-slate-400">{name}</span> <span className="tabular-nums">{old && <span className="text-slate-400">{percent(a)} → </span>}</span>
        <b className={`tabular-nums ${tone}`}>{percent(b)}</b>
      </span>
    );
  };
  const rivals = (s: typeof now) => (s.rivals.length ? s.rivals.map(([n, k]) => `${n} ${k}`).join(', ') : L('なし', 'none'));
  const partial = [now, ...(old ? [old] : [])].some((s) => s.evaluated < report.cases.length);
  return (
    <div role="status" className="flex flex-wrap items-center gap-x-4 gap-y-1 px-3 pt-2">
      {old && <span className="text-slate-500">{L('保存済み → 下書き', 'Saved → edited')}</span>}
      {metric(L('適合率', 'Precision'), L('この Skill が選ばれた回のうち、選ばれてほしい依頼だった割合', 'Of the times it was chosen, how often it should have been'), 'precision')}
      {metric(L('再現率', 'Recall'), L('選ばれてほしい依頼のうち、実際に選ばれた回の割合', 'Of the requests that should choose it, how often it was chosen'), 'recall')}
      <span title={L('選ばれてほしい依頼で、代わりに、または一緒に選ばれた回数', 'Chosen instead of, or together with, this skill')}>
        <span className="text-slate-400">{L('競合', 'Rivals')}</span> {old && rivals(old) !== rivals(now) && <span className="text-slate-400">{rivals(old)} → </span>}
        <span className={now.rivals.length ? 'text-amber-200' : 'text-slate-200'}>{rivals(now)}</span>
      </span>
      <span className="tabular-nums text-slate-500">
        {used ?? model} · {L(`${(old?.trials ?? 0) + now.trials} 回`, `${(old?.trials ?? 0) + now.trials} trials`)}
      </span>
      {partial && <span className="text-amber-300">{L('まだ評価していない依頼文があります', 'Some requests are not tried yet')}</span>}
      {now.failures + (old?.failures ?? 0) > 0 && <span className="text-rose-300">{L(`応答なし ${now.failures + (old?.failures ?? 0)} 回`, `${now.failures + (old?.failures ?? 0)} without an answer`)}</span>}
    </div>
  );
}

const VERDICT: Record<Verdict, { icon: typeof XCircle; color: string; ja: string; en: string }> = {
  pass: { icon: CheckCircle2, color: 'text-emerald-400', ja: '期待どおり', en: 'As expected' },
  mixed: { icon: CircleDot, color: 'text-amber-400', ja: '回によって違う', en: 'Varies' },
  fail: { icon: XCircle, color: 'text-rose-400', ja: '期待と違う', en: 'Not as expected' },
  none: { icon: CircleDashed, color: 'text-slate-500', ja: 'モデルでは未評価', en: 'Not tried with the model' },
};

interface RowProps {
  c: RequestCase;
  i: number;
  report: TriggerReport;
  model: string;
  busy: boolean;
  onEdit: (e: TestEdit) => void;
  onRun: (redo: boolean) => void;
}

function Row({ c, i, report, model, busy, onEdit, onRun }: RowProps) {
  const L = useL();
  const records = trialRecords.use();
  const after = report.after!;
  const { before } = report;
  const rec = recordOf(records, after, model, c.prompt);
  const now = judge(c, after, rec);
  const old = before && judge(c, before, recordOf(records, before, model, c.prompt));
  const { icon: Icon, color, ja, en } = VERDICT[now.verdict];
  const names = (hits: KeywordHit[]) => hits.map((h) => h.name).join();
  const flip = c.should_trigger ? L('「選ばれてほしくない」に移す', 'Move to “should not choose”') : L('「選ばれてほしい」に移す', 'Move to “should choose”');
  const rate = (j: typeof now) => (j.total ? `${j.hits}/${j.total}` : '—');
  const tried = now.total > 0 && (!old || old.total > 0);
  return (
    <tr className="align-top hover:bg-hover/60">
      <td className="py-1.5 pl-3 pr-3">
        <div className="flex items-start gap-2">
          <Icon role="img" aria-label={L(ja, en)} className={`mt-0.5 h-3.5 w-3.5 shrink-0 ${color}`} />
          <button type="button" title={`${c.path}:${c.line}`} onClick={() => openInEditor(c.path, c.line)} className="min-w-0 break-words text-left text-slate-100 hover:underline">
            {c.prompt}
          </button>
        </div>
      </td>
      <td className="py-1.5 pr-3">
        <Hits hits={after.candidates[i] ?? []} side={after} c={c} />
        {before && names(before.candidates[i] ?? []) !== names(after.candidates[i] ?? []) && (
          <span className="block break-words text-[11px] text-slate-500">
            {L('保存済み: ', 'Saved: ')}
            {before.candidates[i]?.map((h) => h.name).join(', ') || L('候補なし', 'no match')}
          </span>
        )}
      </td>
      <td className="py-1.5 pr-3">
        <span className="tabular-nums">
          {old && <span className="text-slate-400">{rate(old)} → </span>}
          <span className={now.verdict === 'pass' ? 'text-emerald-300' : now.verdict === 'fail' ? 'text-rose-300' : now.verdict === 'mixed' ? 'text-amber-200' : 'text-slate-500'}>{rate(now)}</span>
        </span>
        {now.others.length > 0 && (
          <span className={`block break-words text-[11px] ${c.should_trigger ? 'text-amber-200' : 'text-slate-400'}`}>
            {c.should_trigger ? L('競合: ', 'Rival: ') : L('選ばれた: ', 'Chosen: ')}
            {now.others.map(([n, k]) => `${n} ${k}`).join(', ')}
          </span>
        )}
        {rec.failures.length > 0 && (
          <span className="block truncate text-[11px] text-rose-300" title={rec.failures.join('\n')}>
            {L(`応答なし ${rec.failures.length} 回`, `${rec.failures.length} without an answer`)}
          </span>
        )}
      </td>
      <td className="py-1 pr-3">
        <div className="flex justify-end">
          <button type="button" disabled={busy} title={tried ? L('この依頼文を評価し直す', 'Run this request again') : L('この依頼文を評価', 'Run this request')} aria-label={tried ? L('この依頼文を評価し直す', 'Run this request again') : L('この依頼文を評価', 'Run this request')} onClick={() => onRun(tried)} className={icon}>
            {tried ? <RotateCcw className="h-3 w-3" /> : <Play className="h-3 w-3" />}
          </button>
          <button type="button" title={flip} aria-label={flip} onClick={() => onEdit({ kind: 'flip', prompt: c.prompt })} className={icon}>
            <ArrowLeftRight className="h-3 w-3" />
          </button>
          <button type="button" title={L('依頼文を消す', 'Remove request')} aria-label={L('依頼文を消す', 'Remove request')} onClick={() => onEdit({ kind: 'remove', prompt: c.prompt })} className={icon}>
            <Trash2 className="h-3 w-3" />
          </button>
        </div>
      </td>
    </tr>
  );
}

const SHOWN = 3;

function Hits({ hits, side, c }: { hits: KeywordHit[]; side: LabSide; c: RequestCase }) {
  const L = useL();
  if (!hits.length) return <span className="text-slate-500">{L('候補なし', 'No match')}</span>;
  const target = hits.find((h) => h.name === side.name);
  // 対象が下位でも、候補に入っていることは必ず見せる
  const shown = hits.slice(0, SHOWN);
  if (target && !shown.includes(target)) shown[SHOWN - 1] = target;
  return (
    <span className="break-words">
      {shown.map((h, k) => (
        <span key={h.name}>
          {k > 0 && ', '}
          <span className={h.name !== side.name ? 'text-slate-400' : c.should_trigger ? 'text-emerald-300' : 'text-amber-200'}>{h.name}</span>
          <span className="text-slate-500"> ({h.named ? L('名前', 'name') : h.words.join(' ')})</span>
        </span>
      ))}
      {hits.length > shown.length && <span className="text-slate-500"> +{hits.length - shown.length}</span>}
    </span>
  );
}
