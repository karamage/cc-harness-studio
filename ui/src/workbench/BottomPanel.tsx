import { useEffect, useMemo, useState } from 'react';
import {
  AlertTriangle,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  GitPullRequest,
  Info,
  Loader2,
  Minus,
  RotateCcw,
  Sparkles,
  Terminal,
  Wrench,
  X,
  XCircle,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { useL } from '../i18n/useL';
import type { PlannedFileChange, SnapshotMeta, TraceEvent, TransactionPlan } from '../types';
import { type PlanView, useActions } from './actions';
import { summarize } from './behavior';
import { BehaviorPanel } from './BehaviorPanel';
import { applyHunks, countChanges, type Hunk, inlineRange, parseHunks } from './diff';
import { fuzzy } from './fuzzy';
import { KEYS, label, matches } from './keys';
import { composerIntent } from './signal';
import { useWorkbench, workbench } from './store';
import { SkillLabPanel } from './SkillLabPanel';
import { TestsPanel } from './TestsPanel';
import type { Problem } from './types';
import type { HarnessTests } from './useHarnessTests';
import { IconButton, Resizer } from './ui';
import { useBehaviorDiff } from './useBehaviorDiff';

export type PanelTab = 'problems' | 'tests' | 'skills' | 'changes' | 'trace' | 'snapshots';

interface Props {
  tab: PanelTab;
  onTab: (t: PanelTab) => void;
  onClose: () => void;
  height: number;
  onHeight: (h: number) => void;
  problems: Problem[];
  scanning: boolean;
  onOpenProblem: (p: Problem) => void;
  tests: HarnessTests;
  plan: TransactionPlan | null;
  planView: PlanView;
  planDrafts: string[];
  onDismissPlan: () => void;
  onApplyPlan: (plan: TransactionPlan, paths: string[]) => void;
  onCreatePr: (plan: TransactionPlan, paths: string[]) => void;
  applying: boolean;
  trace: TraceEvent[];
  onClearTrace: () => void;
  snapshots: SnapshotMeta[];
  rollingBackId: string | null;
  onRollback: (id: string) => void;
}

export function BottomPanel(p: Props) {
  const L = useL();
  const tabs: [PanelTab, string, number][] = [
    ['problems', L('問題', 'Problems'), p.problems.length],
    ['tests', L('テスト', 'Tests'), (p.tests.report?.cases.length ?? 0) + (p.tests.report?.errors.length ?? 0)],
    ['skills', L('Skill の選択', 'Skill triggers'), 0],
    ['changes', L('変更の確認', 'Review'), p.plan?.changes.length ?? 0],
    ['trace', L('実行ログ', 'Trace'), p.trace.length],
    ['snapshots', L('履歴', 'History'), p.snapshots.length],
  ];
  return (
    <>
      <Resizer side="bottom" value={p.height} min={140} max={Math.max(200, window.innerHeight - 220)} initial={280} onChange={p.onHeight} label={L('下のパネルの高さ', 'Panel height')} />
      <section aria-label={L('下のパネル', 'Bottom panel')} className="no-print flex shrink-0 flex-col bg-panel" style={{ height: p.height }}>
        <div className="flex h-9 shrink-0 items-center gap-1 px-2" role="tablist">
          {tabs.map(([id, name, count]) => (
            <button
              key={id}
              type="button"
              role="tab"
              aria-selected={p.tab === id}
              onClick={() => p.onTab(id)}
              className={`flex h-7 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium ${
                p.tab === id ? 'bg-hover text-slate-100' : 'text-slate-400 hover:text-slate-100'
              }`}
            >
              {name}
              {count > 0 && <span className={`tabular-nums ${id === 'changes' ? 'rounded-full bg-emerald-500/25 px-1.5 text-emerald-200' : 'text-slate-500'}`}>{count}</span>}
            </button>
          ))}
          <span className="flex-1" />
          {p.tab === 'trace' && p.trace.length > 0 && (
            <button type="button" onClick={p.onClearTrace} className="rounded px-2 py-1 text-xs text-slate-400 hover:bg-hover hover:text-slate-100">
              {L('消去', 'Clear')}
            </button>
          )}
          <IconButton title={`${L('閉じる', 'Close')} (${label(KEYS.panel)})`} onClick={p.onClose}>
            <ChevronDown className="h-4 w-4" />
          </IconButton>
        </div>
        <div className="min-h-0 flex-1 border-t border-line" role="tabpanel">
          {p.tab === 'problems' && <Problems problems={p.problems} scanning={p.scanning} onOpen={p.onOpenProblem} />}
          {p.tab === 'tests' && <TestsPanel tests={p.tests} />}
          {p.tab === 'skills' && <SkillLabPanel />}
          {p.tab === 'changes' &&
            (p.plan ? (
              // 別の変更案になったら、選び方も最初からにする
              <PlanReview key={p.plan.id} plan={p.plan} initialView={p.planView} drafts={p.planDrafts} onDismiss={p.onDismissPlan} onApply={p.onApplyPlan} onCreatePr={p.onCreatePr} applying={p.applying} />
            ) : (
              <Empty text={L('確認待ちの変更はありません。修正やエディタの変更を「確認」すると、ここに差分が出ます。', 'Nothing to review. Fixes and edits you choose to review show their diff here.')} />
            ))}
          {p.tab === 'trace' && <Trace events={p.trace} />}
          {p.tab === 'snapshots' && <Snapshots list={p.snapshots} busy={p.rollingBackId} onRollback={p.onRollback} />}
        </div>
      </section>
    </>
  );
}

const Empty = ({ text }: { text: string }) => <div className="grid h-full flex-1 place-items-center px-6 text-center text-xs text-slate-400">{text}</div>;

export function SeverityIcon({ s, className = 'h-3.5 w-3.5' }: { s: Problem['severity']; className?: string }) {
  if (s === 'error') return <XCircle className={`${className} shrink-0 text-rose-400`} />;
  if (s === 'warning') return <AlertTriangle className={`${className} shrink-0 text-amber-400`} />;
  return <Info className={`${className} shrink-0 text-sky-400`} />;
}

function Problems({ problems, scanning, onOpen }: { problems: Problem[]; scanning: boolean; onOpen: (p: Problem) => void }) {
  const L = useL();
  const actions = useActions();
  const [query, setQuery] = useState('');
  const [closed, setClosed] = useState<Record<string, boolean>>({});
  const groups = useMemo(() => {
    const map = new Map<string, Problem[]>();
    for (const p of problems) {
      if (query && !fuzzy(query, `${p.path} ${p.title} ${p.code} ${p.detail}`)) continue;
      map.set(p.path, [...(map.get(p.path) ?? []), p]);
    }
    const rank = { error: 0, warning: 1, info: 2 };
    for (const l of map.values()) l.sort((a, b) => rank[a.severity] - rank[b.severity] || (a.line ?? 0) - (b.line ?? 0));
    return [...map].sort(([, a], [, b]) => rank[a[0].severity] - rank[b[0].severity]);
  }, [problems, query]);
  if (!problems.length) {
    return <Empty text={scanning ? L('調べています…', 'Checking…') : L('問題は見つかっていません。', 'No problems found.')} />;
  }
  return (
    <div className="flex h-full flex-col">
      <input
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={L('ファイル名や内容で絞り込む', 'Filter by file or text')}
        aria-label={L('問題を絞り込む', 'Filter problems')}
        className="mx-3 my-2 h-7 shrink-0 rounded-md border border-line-strong bg-base px-2.5 text-xs text-slate-100 outline-none placeholder:text-slate-500 focus:border-indigo-400"
      />
      <div className="min-h-0 flex-1 overflow-y-auto pb-2">
        {groups.length === 0 && <Empty text={L('一致する問題はありません。', 'No matching problems.')} />}
        {groups.map(([path, list]) => (
          <div key={path}>
            <button
              type="button"
              aria-expanded={!closed[path]}
              onClick={() => setClosed({ ...closed, [path]: !closed[path] })}
              className="flex h-7 w-full items-center gap-1.5 px-3 text-left text-xs text-slate-200 hover:bg-hover"
            >
              <ChevronRight className={`h-3 w-3 shrink-0 text-slate-500 transition-transform ${closed[path] ? '' : 'rotate-90'}`} />
              <span className="truncate">{path || L('リポジトリ全体', 'Whole repository')}</span>
              <span className="tabular-nums text-slate-500">{list.length}</span>
            </button>
            {!closed[path] &&
              list.map((p) => (
                <div key={p.key} className="group flex min-h-7 items-center gap-2 pl-8 pr-3 text-xs hover:bg-hover">
                  <button type="button" title={p.detail} onClick={() => onOpen(p)} className="flex min-w-0 flex-1 items-center gap-2 py-1 text-left">
                    <SeverityIcon s={p.severity} />
                    <span className="truncate text-slate-200">{p.title}</span>
                    <span className="hidden min-w-0 flex-1 truncate text-slate-500 lg:block">{p.detail}</span>
                    {p.line && <span className="shrink-0 tabular-nums text-slate-500">{L(`${p.line} 行`, `Ln ${p.line}`)}</span>}
                  </button>
                  {p.fixable && (
                    <button type="button" onClick={() => actions.quickFix(p)} className="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-indigo-300 hover:bg-line-strong hover:text-indigo-100">
                      <Wrench className="h-3 w-3" />
                      {L('修正差分', 'Preview fix')}
                    </button>
                  )}
                  {actions.aiAvailable && (
                    <button
                      type="button"
                      onClick={() =>
                        composerIntent.set({
                          nonce: Date.now(),
                          send: true,
                          files: p.path ? [p.path] : [],
                          text: `${L('この指摘を直してください', 'Fix this finding')}: ${p.path}${p.line ? `:${p.line}` : ''} ${p.title}\n${p.detail}`,
                        })
                      }
                      className="flex shrink-0 items-center gap-1 rounded px-1.5 py-0.5 text-slate-400 hover:bg-line-strong hover:text-slate-100"
                    >
                      <Sparkles className="h-3 w-3" />
                      {L('AI で直す', 'Fix with AI')}
                    </button>
                  )}
                </div>
              ))}
          </div>
        ))}
      </div>
    </div>
  );
}

function PlanReview({
  plan,
  initialView,
  drafts,
  onDismiss,
  onApply,
  onCreatePr,
  applying,
}: {
  plan: TransactionPlan;
  initialView: PlanView;
  drafts: string[];
  onDismiss: () => void;
  onApply: (plan: TransactionPlan, paths: string[]) => void;
  onCreatePr: (plan: TransactionPlan, paths: string[]) => void;
  applying: boolean;
}) {
  const L = useL();
  // MCP Sync は適用時に選択とハッシュを照合するため、一部だけの適用はファイル単位でのみ選べる
  const isMcp = !!plan.mcp || plan.id.startsWith('mcp-');
  const hunks = useMemo(() => plan.changes.map((c) => parseHunks(c.unified_diff)), [plan]);
  const splittable = (i: number) => !isMcp && plan.changes[i].operation === 'update' && hunks[i].length > 1;
  const [picked, setPicked] = useState<boolean[][]>(() => hunks.map((h) => (h.length ? h.map(() => true) : [true])));
  const [index, setIndex] = useState(0);
  const change = plan.changes[index] ?? plan.changes[0];
  const paths = plan.changes.filter((_, i) => picked[i].some(Boolean)).map((c) => c.rel_path);

  const chosen = (): TransactionPlan => ({
    ...plan,
    changes: plan.changes.map((c, i) =>
      splittable(i) && picked[i].some((x) => !x) && picked[i].some(Boolean)
        ? { ...c, new_content: applyHunks(c.old_content ?? '', c.new_content, hunks[i], picked[i]) }
        : c,
    ),
  });
  const apply = () => !applying && paths.length && onApply(chosen(), paths);
  // 採用する変更だけを適用したときの挙動を比べる。MCP の定義は Hook のテストと関係しない
  const behavior = useBehaviorDiff(
    isMcp || !paths.length ? null : () => ({ ...chosen(), changes: chosen().changes.filter((c) => paths.includes(c.rel_path)) }),
    JSON.stringify(picked),
  );
  const [view, setView] = useState<PlanView>(isMcp ? 'files' : initialView);
  const actions = useActions();
  // 下書きから作った案なのに、その後でエディタの内容が進んでいる
  const outdated = useWorkbench((s) => plan.changes.some((c) => drafts.includes(c.rel_path) && s.docs[c.rel_path]?.content !== c.new_content));
  const rebuild = async () => {
    const dirty = workbench.dirtyPaths().filter((p) => drafts.includes(p));
    if (!dirty.length) return onDismiss();
    try {
      actions.stage(await workbench.planFor(dirty, plan.title), view);
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    }
  };
  const notable = behavior.diff ? summarize(behavior.diff) : null;
  const applyRef = useMemo(() => ({ run: apply }), []);
  applyRef.run = apply;
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || !matches(e, KEYS.apply)) return;
      if ((e.target as HTMLElement).closest?.('[data-composer], [role="dialog"], textarea, .cm-editor')) return;
      e.preventDefault();
      applyRef.run();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [applyRef]);

  const setFile = (i: number, on: boolean) => setPicked(picked.map((x, k) => (k === i ? x.map(() => on) : x)));
  const partial = plan.changes.some((_, i) => picked[i].some((x) => !x) && picked[i].some(Boolean));
  return (
    <div className="@container flex h-full flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2">
        <div className="min-w-24 flex-1">
          <div title={plan.title} className="truncate text-xs font-semibold text-slate-100">{plan.title}</div>
          {plan.description && (
            <div className="truncate text-[11px] text-slate-400" title={plan.description}>
              {plan.description}
            </div>
          )}
        </div>
        {!isMcp && (
          <div role="tablist" aria-label={L('差分の種類', 'Diff type')} className="flex h-7 shrink-0 items-center gap-0.5 rounded-md bg-base p-0.5 text-xs">
            {(
              [
                ['files', L('ファイル差分', 'Files')],
                ['behavior', L('挙動の差分', 'Behavior')],
              ] as const
            ).map(([id, name]) => (
              <button
                key={id}
                type="button"
                role="tab"
                aria-selected={view === id}
                onClick={() => setView(id)}
                className={`flex h-6 items-center gap-1.5 rounded px-2.5 ${view === id ? 'bg-hover text-slate-100' : 'text-slate-400 hover:text-slate-100'}`}
              >
                {name}
                {id === 'behavior' && !!notable?.notable && !behavior.stale && (
                  <span className={`rounded-full px-1.5 tabular-nums ${notable.broken ? 'bg-rose-500/25 text-rose-200' : 'bg-amber-400/20 text-amber-200'}`}>{notable.notable}</span>
                )}
              </button>
            ))}
          </div>
        )}
        <button type="button" title={L('取り下げ', 'Dismiss')} aria-label={L('取り下げ', 'Dismiss')} onClick={onDismiss} className="flex h-7 items-center gap-1 rounded-md px-2.5 text-xs text-slate-300 hover:bg-hover">
          <X className="h-3.5 w-3.5" />
          <span className="hidden @3xl:inline">{L('取り下げ', 'Dismiss')}</span>
        </button>
        {!isMcp && (
          <button
            type="button"
            disabled={applying || !paths.length}
            onClick={() => onCreatePr(chosen(), paths)}
            className="flex h-7 items-center gap-1.5 rounded-md border border-line-strong px-2.5 text-xs text-slate-200 hover:bg-hover disabled:opacity-40"
          >
            <GitPullRequest className="h-3.5 w-3.5" />
            {L('PR として出す', 'Open a PR')}
          </button>
        )}
        <button
          type="button"
          disabled={applying || !paths.length}
          onClick={apply}
          className="flex h-7 items-center gap-1.5 rounded-md bg-emerald-600 px-3 text-xs font-medium text-white hover:bg-emerald-500 disabled:opacity-40"
        >
          {applying && <Loader2 className="h-3 w-3 animate-spin" />}
          {partial
            ? L('選んだ変更だけ適用', 'Apply selected')
            : paths.length === plan.changes.length
              ? L(`${paths.length} 件を適用`, `Apply ${paths.length} file${paths.length > 1 ? 's' : ''}`)
              : L(`${paths.length}/${plan.changes.length} 件を適用`, `Apply ${paths.length} of ${plan.changes.length}`)}
          <span className="text-emerald-100/80">{label(KEYS.apply)}</span>
        </button>
      </div>
      {outdated && (
        <div role="status" className="flex shrink-0 items-center gap-2 border-t border-amber-400/30 bg-amber-400/10 px-3 py-1 text-xs text-amber-100">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-300" />
          <span className="min-w-0 flex-1">{L('この差分を作った後に、エディタの下書きが変わりました。', 'The draft in the editor changed after this diff was made.')}</span>
          <button type="button" onClick={() => void rebuild()} className="shrink-0 rounded bg-amber-400/20 px-2 py-0.5 font-medium hover:bg-amber-400/30">
            {L('いまの下書きで比べ直す', 'Compare the current draft')}
          </button>
        </div>
      )}
      {view === 'behavior' && (
        <div role="tabpanel" className="flex min-h-0 flex-1 border-t border-line">
          {paths.length ? (
            <BehaviorPanel state={behavior} partial={partial || paths.length < plan.changes.length} />
          ) : (
            <Empty text={L('適用する変更が選ばれていません。「ファイル差分」で選ぶと、その内容で比べます。', 'No changes selected. Pick some under Files to compare them.')} />
          )}
        </div>
      )}
      <div className={`min-h-0 flex-1 border-t border-line ${view === 'files' ? 'flex' : 'hidden'}`}>
        <div className="w-64 shrink-0 overflow-y-auto border-r border-line py-1">
          {plan.changes.map((c, i) => {
            const n = countChanges(hunks[i]);
            const on = picked[i].every(Boolean);
            const some = picked[i].some(Boolean);
            return (
              <div key={c.rel_path} className={`flex items-center gap-2 px-2 text-xs ${i === index ? 'bg-hover' : 'hover:bg-hover/60'}`}>
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={on ? true : some ? 'mixed' : false}
                  aria-label={L(`${c.rel_path} を適用に含める`, `Include ${c.rel_path}`)}
                  onClick={() => setFile(i, !on)}
                  className={`grid h-4 w-4 shrink-0 place-items-center rounded border ${some ? 'border-emerald-500 bg-emerald-600 text-white' : 'border-slate-500'}`}
                >
                  {on ? <Check className="h-3 w-3" /> : some ? <Minus className="h-3 w-3" /> : null}
                </button>
                <button type="button" title={c.rel_path} onClick={() => setIndex(i)} className="flex min-w-0 flex-1 items-center gap-2 py-1.5 text-left">
                  <span className={`truncate ${c.operation === 'delete' ? 'text-rose-300 line-through' : some ? 'text-slate-200' : 'text-slate-500'}`}>{c.rel_path.slice(c.rel_path.lastIndexOf('/') + 1)}</span>
                  <span className="min-w-0 truncate text-[11px] text-slate-500">{c.rel_path.slice(0, Math.max(0, c.rel_path.lastIndexOf('/')))}</span>
                  <span className="ml-auto shrink-0 tabular-nums text-[11px]">
                    {n.add > 0 && <span className="text-emerald-300">+{n.add} </span>}
                    {n.del > 0 && <span className="text-rose-300">−{n.del}</span>}
                  </span>
                </button>
              </div>
            );
          })}
        </div>
        <DiffView
          key={change.rel_path}
          change={change}
          hunks={hunks[index]}
          picked={splittable(index) ? picked[index] : null}
          onPick={(k) => setPicked(picked.map((x, i) => (i === index ? x.map((v, j) => (j === k ? !v : v)) : x)))}
        />
      </div>
    </div>
  );
}

function DiffView({ change, hunks, picked, onPick }: { change: PlannedFileChange; hunks: Hunk[]; picked: boolean[] | null; onPick: (k: number) => void }) {
  const L = useL();
  return (
    <div className="min-w-0 flex-1 overflow-auto bg-base pb-3 font-mono text-[11.5px] leading-[1.6]">
      <div className="sticky left-0 border-b border-line px-3 py-1.5 font-sans text-[11.5px] text-slate-300">{change.rel_path}</div>
      {change.validation_warnings.map((w) => (
        <div key={w} className="flex gap-2 border-b border-amber-400/20 bg-amber-400/10 px-3 py-1.5 font-sans text-xs text-amber-200">
          <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
          {w}
        </div>
      ))}
      {hunks.length === 0 && (
        <p className="px-3 py-2 font-sans text-xs text-slate-400">
          {change.operation === 'create' ? L('空のファイルを作成します。', 'Creates an empty file.') : L('表示できる差分はありません。', 'No textual diff.')}
        </p>
      )}
      {hunks.map((h, k) => {
        const off = picked ? !picked[k] : false;
        return (
          <div key={k} className={off ? 'opacity-45' : ''}>
            <div className="sticky left-0 flex items-center gap-2 bg-raise px-3 py-1 font-sans text-[11px] text-slate-400">
              {picked && (
                <button
                  type="button"
                  role="checkbox"
                  aria-checked={!off}
                  aria-label={L(`変更 ${k + 1} を適用に含める`, `Include change ${k + 1}`)}
                  onClick={() => onPick(k)}
                  className={`grid h-3.5 w-3.5 place-items-center rounded border ${off ? 'border-slate-500' : 'border-emerald-500 bg-emerald-600 text-white'}`}
                >
                  {!off && <Check className="h-2.5 w-2.5" />}
                </button>
              )}
              {L(`${h.newStart} 行目から`, `From line ${h.newStart}`)}
            </div>
            <div className="w-max min-w-full">
              {h.lines.map((l, i) => {
                // 1 行だけの書き換えは、行の中の変わった部分も強調する
                const prev = h.lines[i - 1];
                const next = h.lines[i + 1];
                let mark: [number, number] | null = null;
                if (l.kind === 'del' && next?.kind === 'add' && prev?.kind !== 'del' && h.lines[i + 2]?.kind !== 'add') mark = inlineRange(l.text, next.text).a;
                if (l.kind === 'add' && prev?.kind === 'del' && next?.kind !== 'add' && h.lines[i - 2]?.kind !== 'del') mark = inlineRange(prev.text, l.text).b;
                return (
                  <div key={i} className={`flex ${l.kind === 'add' ? 'bg-emerald-500/12' : l.kind === 'del' ? 'bg-rose-500/12' : ''}`}>
                    <span className="w-10 shrink-0 select-none pr-2 text-right tabular-nums text-slate-600">{l.oldNo ?? ''}</span>
                    <span className="w-10 shrink-0 select-none pr-2 text-right tabular-nums text-slate-600">{l.newNo ?? ''}</span>
                    <span className={`w-4 shrink-0 select-none ${l.kind === 'add' ? 'text-emerald-400' : 'text-rose-400'}`}>
                      {l.kind === 'add' ? '+' : l.kind === 'del' ? '−' : ''}
                    </span>
                    <span className={`whitespace-pre pr-6 ${l.kind === 'ctx' ? 'text-slate-400' : 'text-slate-100'}`}>
                      {mark ? (
                        <>
                          {l.text.slice(0, mark[0])}
                          <span className={`rounded-sm ${l.kind === 'add' ? 'bg-emerald-400/30' : 'bg-rose-400/30'}`}>{l.text.slice(...mark)}</span>
                          {l.text.slice(mark[1])}
                        </>
                      ) : (
                        l.text || ' '
                      )}
                    </span>
                  </div>
                );
              })}
            </div>
          </div>
        );
      })}
    </div>
  );
}

function Trace({ events }: { events: TraceEvent[] }) {
  const { t } = useI18n();
  if (!events.length) return <Empty text={t('drawer.trace.empty')} />;
  return (
    <div className="h-full overflow-y-auto py-1">
      {events.map((ev) => (
        <div key={ev.id} className="flex items-start gap-2.5 px-3 py-1.5 text-xs hover:bg-hover/50">
          <span className="mt-0.5 shrink-0">
            {ev.status === 'ok' ? (
              <CheckCircle2 className="h-3.5 w-3.5 text-emerald-400" />
            ) : ev.status === 'blocked' ? (
              <AlertTriangle className="h-3.5 w-3.5 text-amber-400" />
            ) : ev.status === 'error' ? (
              <XCircle className="h-3.5 w-3.5 text-rose-400" />
            ) : (
              <Terminal className="h-3.5 w-3.5 text-sky-400" />
            )}
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-x-2">
              <span className="font-medium text-slate-100">{ev.title}</span>
              <span className="text-slate-500">{ev.phase}</span>
              {ev.exit_code !== null && (
                <span className={ev.exit_code === 0 ? 'text-emerald-300' : ev.exit_code === 2 ? 'text-amber-300' : 'text-rose-300'}>exit {ev.exit_code}</span>
              )}
              {ev.duration_ms !== null && <span className="tabular-nums text-slate-500">{ev.duration_ms}ms</span>}
            </div>
            {ev.detail && <pre className="mt-0.5 whitespace-pre-wrap break-words text-[11px] text-slate-400">{ev.detail}</pre>}
          </div>
        </div>
      ))}
    </div>
  );
}

function Snapshots({ list, busy, onRollback }: { list: SnapshotMeta[]; busy: string | null; onRollback: (id: string) => void }) {
  const { t, locale } = useI18n();
  const L = useL();
  if (!list.length) return <Empty text={t('drawer.snapshots.empty')} />;
  const when = (iso: string) => {
    const d = new Date(iso);
    return Number.isNaN(d.getTime()) ? iso : d.toLocaleString(locale, { month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit' });
  };
  return (
    <div className="h-full overflow-y-auto py-1">
      {list.map((s) => (
        <div key={s.id} className="flex items-center gap-3 px-3 py-1.5 text-xs hover:bg-hover/60" title={s.id}>
          <span className="w-24 shrink-0 tabular-nums text-slate-400">{when(s.created_at)}</span>
          <div className="min-w-0 flex-1">
            <div className="truncate text-slate-100">{s.title}</div>
            <div className="truncate text-[11px] text-slate-500">{s.files.join(', ')}</div>
          </div>
          <button
            type="button"
            disabled={!!busy}
            onClick={() => onRollback(s.id)}
            title={L('この変更を適用する前の内容に戻します', 'Restore these files to how they were before this change')}
            className="flex shrink-0 items-center gap-1.5 rounded-md border border-line-strong px-2.5 py-1 text-slate-200 hover:bg-hover disabled:opacity-40"
          >
            {busy === s.id ? <Loader2 className="h-3 w-3 animate-spin" /> : <RotateCcw className="h-3 w-3" />}
            {L('この前に戻す', 'Restore')}
          </button>
        </div>
      ))}
    </div>
  );
}
