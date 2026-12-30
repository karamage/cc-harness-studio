import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ChevronRight,
  Files,
  GitPullRequest,
  Loader2,
  Lock,
  PencilLine,
  Search,
  Undo2,
  X,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { useL } from '../i18n/useL';
import { useActions } from './actions';
import { summarize } from './behavior';
import { Explorer } from './Explorer';
import { HarnessEditor } from './HarnessEditor';
import { estimateTokens } from './harness';
import { KEYS, label, matches } from './keys';
import { SearchPanel } from './SearchPanel';
import { composerIntent } from './signal';
import { type Doc, isDirty, useWorkbench, workbench } from './store';
import type { TransactionPlan } from '../types';
import type { HarnessContext } from './extensions';
import type { Problem } from './types';
import { IconButton, Kbd, Resizer, ROLE_META } from './ui';
import { useBehaviorDiff } from './useBehaviorDiff';
import { openSkillLab } from './useSkillLab';

export type SideTab = 'files' | 'search' | 'changes';

interface Props {
  visible: boolean;
  side: SideTab;
  onSide: (s: SideTab) => void;
  sideOpen: boolean;
  sideWidth: number;
  onSideWidth: (w: number) => void;
  searchNonce: number;
  problems: Problem[];
}

export default function WorkbenchView({ visible, side, onSide, sideOpen, sideWidth, onSideWidth, searchNonce, problems }: Props) {
  const L = useL();
  const active = useWorkbench((s) => s.active);
  const doc = useWorkbench((s) => (s.active ? s.docs[s.active] : undefined));
  const docs = useWorkbench((s) => s.docs);
  const dirtyCount = useMemo(() => Object.values(docs).filter(isDirty).length, [docs]);

  return (
    <div className="flex h-full min-h-0">
      {sideOpen && (
        <>
          <aside className="flex shrink-0 flex-col bg-panel" style={{ width: sideWidth }}>
            <div role="tablist" className="flex h-9 shrink-0 items-center gap-0.5 px-2">
              {(
                [
                  ['files', Files, L('ファイル', 'Files'), label(KEYS.explorer)],
                  ['search', Search, L('検索', 'Search'), label(KEYS.search)],
                  ['changes', PencilLine, L('変更', 'Changes'), ''],
                ] as const
              ).map(([id, Icon, name, key]) => (
                <button
                  key={id}
                  type="button"
                  role="tab"
                  aria-selected={side === id}
                  title={key ? `${name} (${key})` : name}
                  onClick={() => onSide(id)}
                  className={`flex h-7 items-center gap-1.5 rounded-md px-2 text-[11.5px] font-medium transition-colors ${
                    side === id ? 'bg-hover text-slate-100' : 'text-slate-400 hover:text-slate-100'
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  {name}
                  {id === 'changes' && dirtyCount > 0 && (
                    <span className="rounded-full bg-indigo-500 px-1.5 text-[10px] font-semibold tabular-nums text-white">{dirtyCount}</span>
                  )}
                </button>
              ))}
            </div>
            <div className="min-h-0 flex-1">
              {side === 'files' && <Explorer problems={problems} />}
              {side === 'search' && <SearchPanel focusNonce={searchNonce} />}
              {side === 'changes' && <ChangesPanel />}
            </div>
          </aside>
          <Resizer side="left" value={sideWidth} min={180} max={520} initial={256} onChange={onSideWidth} label={L('サイドバーの幅', 'Sidebar width')} />
        </>
      )}
      <section className="flex min-w-0 flex-1 flex-col bg-base">
        <Tabs problems={problems} />
        {active && doc ? <DocPane key="pane" doc={doc} problems={problems} visible={visible} /> : <EmptyState problems={problems} />}
      </section>
    </div>
  );
}

function Tabs({ problems }: { problems: Problem[] }) {
  const L = useL();
  const tabs = useWorkbench((s) => s.tabs);
  const active = useWorkbench((s) => s.active);
  const docs = useWorkbench((s) => s.docs);
  const listing = useWorkbench((s) => s.listing);
  const strip = useRef<HTMLDivElement>(null);
  const drag = useRef<string | null>(null);
  useEffect(() => {
    strip.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  }, [active, tabs.length]);
  if (!tabs.length) return null;
  const roleOf = new Map(listing?.files.map((f) => [f.path, f.role]));
  const name = (p: string) => p.slice(p.lastIndexOf('/') + 1);
  const clash = (p: string) => tabs.filter((t) => name(t.path) === name(p)).length > 1 || name(p) === 'SKILL.md';
  const errors = new Set(problems.filter((p) => p.severity === 'error').map((p) => p.path));
  return (
    <div ref={strip} role="tablist" aria-label={L('開いているファイル', 'Open files')} className="flex h-9 shrink-0 overflow-x-auto bg-panel [scrollbar-width:none]">
      {tabs.map((t) => {
        const on = t.path === active;
        const role = roleOf.get(t.path);
        const Icon = ROLE_META[role ?? 'harness'].icon;
        const dirty = isDirty(docs[t.path]);
        return (
          <div
            key={t.path}
            role="tab"
            tabIndex={on ? 0 : -1}
            aria-selected={on}
            title={t.path}
            draggable
            onDragStart={() => (drag.current = t.path)}
            onDragOver={(e) => e.preventDefault()}
            onDrop={() => drag.current && workbench.moveTab(drag.current, t.path)}
            onMouseDown={(e) => {
              if (e.button === 0) workbench.openFile(t.path, { preview: t.preview });
              if (e.button === 1) e.preventDefault();
            }}
            onAuxClick={(e) => e.button === 1 && workbench.close(t.path)}
            onDoubleClick={() => workbench.pin(t.path)}
            onKeyDown={(e) => {
              if (e.key === 'ArrowRight') workbench.cycle(1);
              if (e.key === 'ArrowLeft') workbench.cycle(-1);
              if (e.key === 'Delete') workbench.close(t.path);
            }}
            className={`group flex max-w-56 shrink-0 cursor-pointer items-center gap-1.5 border-r border-line pl-3 pr-1.5 text-[12px] ${
              on ? 'bg-base text-slate-100 shadow-[inset_0_2px_0_#818cf8]' : 'border-b border-b-line text-slate-400 hover:bg-hover hover:text-slate-200'
            }`}
          >
            <Icon className={`h-3 w-3 shrink-0 ${ROLE_META[role ?? 'harness'].color}`} />
            <span className={`truncate ${t.preview ? 'italic' : ''} ${errors.has(t.path) ? 'text-rose-300' : ''}`}>{name(t.path)}</span>
            {clash(t.path) && <span className="truncate text-[10.5px] text-slate-500">{t.path.split('/').slice(-2, -1)[0] ?? ''}</span>}
            <button
              type="button"
              tabIndex={-1}
              aria-label={L(`${name(t.path)} を閉じる`, `Close ${name(t.path)}`)}
              onMouseDown={(e) => e.stopPropagation()}
              onClick={() => workbench.close(t.path)}
              className="relative grid h-5 w-5 shrink-0 place-items-center rounded hover:bg-line-strong"
            >
              {dirty && <span className="h-2 w-2 rounded-full bg-indigo-400 group-hover:hidden" />}
              <X className={`h-3 w-3 ${dirty ? 'hidden group-hover:block' : on ? '' : 'opacity-0 group-hover:opacity-100'}`} />
            </button>
          </div>
        );
      })}
      <div className="flex-1 border-b border-line" />
    </div>
  );
}

function DocPane({ doc, problems, visible }: { doc: Doc; problems: Problem[]; visible: boolean }) {
  const { locale } = useI18n();
  const L = useL();
  const actions = useActions();
  const listing = useWorkbench((s) => s.listing);
  const reveal = useWorkbench((s) => s.reveal);
  const [busy, setBusy] = useState(false);
  const file = listing?.files.find((f) => f.path === doc.path);
  const role = file?.role ?? null;
  const mine = useMemo(() => problems.filter((p) => p.path === doc.path), [problems, doc.path]);
  const dirty = isDirty(doc);
  const ready = doc.status === 'ready';

  const ctx: HarnessContext = {
    path: doc.path,
    role,
    listing,
    ja: locale === 'ja',
    base: doc.base,
    problems: mine,
    openFile: (path, line) => workbench.openFile(path, { line }),
    createFile: (raw) => {
      const path = raw.replace(/^\.\//, '');
      void workbench.propose(path, null, `# ${path.slice(path.lastIndexOf('/') + 1).replace(/\.\w+$/, '')}\n\n`, true, false, 'create').then((ok) => {
        if (!ok) actions.notify('err', L(`${path} は作成できませんでした`, `Could not create ${path}`));
      });
    },
    quickFix: actions.quickFix,
    askAi: (text) => composerIntent.set({ nonce: Date.now(), text, files: [doc.path], send: actions.aiAvailable }),
  };

  const apply = useCallback(async () => {
    const d = workbench.get().docs[doc.path];
    if (!isDirty(d) || busy) return;
    if (d.review?.source === 'ai' && d.review.original !== (d.base ?? '')) {
      // AI の提案より前からあった下書きは、まだ差分として見せていない。書き込む前に全体を出す
      workbench.review(doc.path, { original: d.base ?? '', source: 'save' });
      actions.notify('ok', L('提案の前に編集していた変更も含まれます。確認してから適用してください', 'This also includes your earlier edits. Review them, then apply'));
      return;
    }
    setBusy(true);
    try {
      const plan = await workbench.planFor([doc.path], L(`編集: ${doc.path}`, `Edit ${doc.path}`));
      await actions.apply(plan, [doc.path]);
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  }, [doc.path, busy, actions, L]);

  /** 1 回目は差分を見せ、見えている状態でもう一度押すと書き込む。 */
  const save = useCallback(() => {
    const d = workbench.get().docs[doc.path];
    if (!isDirty(d)) return;
    if (d.review) void apply();
    else workbench.review(doc.path, { original: d.base ?? '', source: 'save' });
  }, [doc.path, apply]);

  useEffect(() => {
    if (!visible) return;
    const onKey = (e: KeyboardEvent) => {
      const d = workbench.get().docs[doc.path];
      if (matches(e, KEYS.save)) {
        e.preventDefault();
        e.stopPropagation();
        save();
      } else if (d?.review && !(e.target as HTMLElement).closest?.('[data-composer], [role="dialog"]')) {
        if (matches(e, KEYS.apply)) {
          e.preventDefault();
          e.stopPropagation();
          void apply();
        } else if (matches(e, KEYS.reject) && d.review.source === 'ai') {
          e.preventDefault();
          e.stopPropagation();
          reject(doc.path);
        }
      }
    };
    window.addEventListener('keydown', onKey, true);
    return () => window.removeEventListener('keydown', onKey, true);
  }, [visible, doc.path, save, apply]);

  const tokens = useMemo(() => estimateTokens(doc.content), [doc.content]);
  const before = useMemo(() => estimateTokens(doc.base ?? ''), [doc.base]);
  const unplaced = mine.filter((p) => !p.line);

  return (
    <>
      <div className="flex h-8 shrink-0 items-center gap-2 border-b border-line px-3 text-[11.5px] text-slate-400">
        <div className="flex min-w-0 items-center gap-1 overflow-hidden">
          {doc.path.split('/').map((seg, i, all) => (
            <span key={i} className="flex min-w-0 items-center gap-1">
              {i > 0 && <ChevronRight className="h-3 w-3 shrink-0 text-slate-600" />}
              <span className={`truncate ${i === all.length - 1 ? 'text-slate-200' : ''}`}>{seg}</span>
            </span>
          ))}
        </div>
        {role && <span className={`shrink-0 ${ROLE_META[role].color}`}>{L(ROLE_META[role].ja, ROLE_META[role].en)}</span>}
        {ready && !doc.writable && (
          <span className="flex shrink-0 items-center gap-1 text-slate-400">
            <Lock className="h-3 w-3" />
            {L('読み取り専用', 'Read-only')}
          </span>
        )}
        {doc.path.endsWith('/SKILL.md') && (
          <button type="button" onClick={() => openSkillLab(doc.path)} title={L('どんな依頼でこの Skill が選ばれるかを試す', 'Try which requests choose this skill')} className="ml-auto shrink-0 text-indigo-300 hover:text-indigo-200">
            {L('選択を試す', 'Try triggers')}
          </button>
        )}
        <span className={`${doc.path.endsWith('/SKILL.md') ? '' : 'ml-auto '}shrink-0 tabular-nums`} title={L('このファイルの推定トークン数', 'Estimated tokens in this file')}>
          {tokens.toLocaleString()} tokens
          {tokens !== before && dirty && (
            <span className={tokens > before ? 'text-amber-300' : 'text-emerald-300'}>
              {' '}
              ({tokens > before ? '+' : '−'}
              {Math.abs(tokens - before).toLocaleString()})
            </span>
          )}
        </span>
      </div>

      {doc.disk && (
        <div role="alert" className="flex shrink-0 flex-wrap items-center gap-2 border-b border-amber-400/30 bg-amber-400/10 px-3 py-1.5 text-xs text-amber-100">
          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-amber-300" />
          <span className="flex-1">
            {doc.disk.content === null
              ? L('編集中に、ディスク上のファイルが削除されました。', 'This file was deleted on disk while you were editing.')
              : L('編集中に、ディスク上のファイルが変わりました。', 'This file changed on disk while you were editing.')}
          </span>
          <button type="button" onClick={() => workbench.resolveDisk(doc.path, 'mine')} className="rounded bg-amber-400/20 px-2 py-1 font-medium hover:bg-amber-400/30">
            {L('自分の編集を残して差分を見る', 'Keep my edits and compare')}
          </button>
          <button type="button" onClick={() => workbench.resolveDisk(doc.path, 'disk')} className="rounded px-2 py-1 hover:bg-amber-400/20">
            {L('編集を捨てて読み込む', 'Discard and reload')}
          </button>
        </div>
      )}

      {unplaced.length > 0 && !dirty && (
        <div className="shrink-0 space-y-1 border-b border-line bg-panel px-3 py-1.5 text-xs">
          {unplaced.slice(0, 3).map((p) => (
            <div key={p.key} className="flex items-center gap-2">
              <span className={`h-2 w-2 shrink-0 rounded-full ${p.severity === 'error' ? 'bg-rose-400' : p.severity === 'warning' ? 'bg-amber-400' : 'bg-sky-400'}`} />
              <span className="min-w-0 flex-1 truncate text-slate-300" title={p.detail}>
                {p.title}
              </span>
              {p.fixable && (
                <button type="button" onClick={() => actions.quickFix(p)} className="shrink-0 text-indigo-300 hover:text-indigo-200">
                  {L('修正差分を見る', 'Preview fix')}
                </button>
              )}
              <button
                type="button"
                onClick={() => ctx.askAi(L(`${doc.path} の指摘を直して: ${p.title}\n${p.detail}`, `Fix this finding in ${doc.path}: ${p.title}\n${p.detail}`))}
                className="shrink-0 text-indigo-300 hover:text-indigo-200"
              >
                {L('AI で直す', 'Fix with AI')}
              </button>
            </div>
          ))}
        </div>
      )}

      <div className="@container relative min-h-0 flex-1">
        {doc.status === 'error' ? (
          <div role="alert" className="grid h-full place-items-center px-8 text-center text-xs text-slate-400">
            {doc.error}
          </div>
        ) : ready ? (
          <HarnessEditor doc={doc} ctx={ctx} reveal={reveal} aiAvailable={actions.aiAvailable} onSave={save} />
        ) : (
          <div className="grid h-full place-items-center">
            <Loader2 className="h-4 w-4 animate-spin text-slate-500" />
          </div>
        )}
        {ready && dirty && <ReviewBar doc={doc} busy={busy || actions.applying} onApply={() => void apply()} onSave={save} />}
      </div>
    </>
  );
}

/** AI の提案を取り下げ、提案前の内容に戻す。 */
export function reject(path: string) {
  const d = workbench.get().docs[path];
  if (!d?.review) return;
  if (d.base === null && d.review.original === '') workbench.revert(path);
  else workbench.setContent(path, d.review.original);
}

function ReviewBar({ doc, busy, onApply, onSave }: { doc: Doc; busy: boolean; onApply: () => void; onSave: () => void }) {
  const L = useL();
  const actions = useActions();
  const ai = doc.review?.source === 'ai';
  const makePlan = () => workbench.planFor([doc.path], L(`編集: ${doc.path}`, `Edit ${doc.path}`));
  // 差分を見ている間だけ、書き込んだときに変わる挙動を調べておく
  const behavior = useBehaviorDiff(doc.review && !doc.disk ? makePlan : null, `${doc.path}\0${doc.base}\0${doc.content}`);
  const found = behavior.diff && !behavior.stale ? summarize(behavior.diff) : null;
  const withPlan = async (use: (plan: TransactionPlan) => void) => {
    try {
      use(await makePlan());
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    }
  };
  const quiet = 'flex h-7 items-center gap-1.5 rounded-md px-2.5 text-slate-300 hover:bg-hover hover:text-white';
  return (
    <div className="absolute bottom-4 left-1/2 z-30 flex -translate-x-1/2 items-center gap-1 whitespace-nowrap rounded-xl border border-line-strong bg-float p-1.5 text-xs shadow-2xl shadow-black/60">
      {/* 幅が足りないときは、ボタンを優先して残す */}
      <span className={`px-2 text-slate-300 ${doc.review ? 'hidden @xl:inline' : ''}`}>
        {ai && !doc.review?.by
          ? L('AI の提案', 'AI suggestion')
          : doc.review?.by === 'replace'
            ? L('置換案', 'Replacement')
            : doc.base === null
            ? L('新しいファイル', 'New file')
            : doc.review
              ? L('変更を確認中', 'Reviewing changes')
              : L('未保存の変更', 'Unsaved changes')}
      </span>
      {ai ? (
        <button type="button" onClick={() => reject(doc.path)} className={quiet}>
          {L('却下', 'Reject')} <Kbd>{label(KEYS.reject)}</Kbd>
        </button>
      ) : (
        <button type="button" onClick={() => workbench.revert(doc.path)} className={quiet} title={L('編集前の内容に戻す', 'Go back to the saved content')}>
          <Undo2 className="h-3.5 w-3.5" />
          {L('破棄', 'Discard')}
        </button>
      )}
      {doc.review ? (
        <>
          <button type="button" onClick={() => workbench.review(doc.path, null)} className={quiet}>
            {ai ? L('下書きに残す', 'Keep as draft') : L('差分を閉じる', 'Hide diff')}
          </button>
          <button
            type="button"
            disabled={!!doc.disk}
            onClick={() => void withPlan((plan) => actions.stage(plan, 'behavior'))}
            title={L('この変更で、どの操作の扱いや読み込む指示が変わるかを見る', 'See which actions and loaded instructions this change affects')}
            className={`${quiet} disabled:opacity-50 ${found?.broken ? 'text-rose-300!' : found?.notable ? 'text-amber-200!' : ''}`}
          >
            {found?.notable ? L(`挙動 ${found.notable} 件が変化`, `${found.notable} behavior change${found.notable > 1 ? 's' : ''}`) : L('挙動の差分', 'Behavior')}
          </button>
          <IconButton title={L('PR として出す', 'Open as a pull request')} onClick={() => void withPlan((plan) => actions.createPr(plan, [doc.path]))}>
            <GitPullRequest className="h-3.5 w-3.5" />
          </IconButton>
          <button
            type="button"
            disabled={busy || !!doc.disk}
            onClick={onApply}
            className="flex h-7 items-center gap-1.5 rounded-md bg-emerald-600 px-3 font-medium text-white hover:bg-emerald-500 disabled:opacity-50"
          >
            {busy && <Loader2 className="h-3 w-3 animate-spin" />}
            {L('適用', 'Apply')} <span className="hidden text-emerald-100/80 @xl:inline">{label(KEYS.apply)}</span>
          </button>
        </>
      ) : (
        <button type="button" onClick={onSave} className="flex h-7 items-center gap-1.5 rounded-md bg-indigo-600 px-3 font-medium text-white hover:bg-indigo-500">
          {L('変更を確認', 'Review changes')} <span className="text-indigo-200">{label(KEYS.save)}</span>
        </button>
      )}
    </div>
  );
}

function ChangesPanel() {
  const L = useL();
  const actions = useActions();
  const docs = useWorkbench((s) => s.docs);
  const active = useWorkbench((s) => s.active);
  const dirty = useMemo(
    () => Object.values(docs).filter(isDirty).sort((a, b) => a.path.localeCompare(b.path)),
    [docs],
  );
  const all = async () => {
    try {
      actions.stage(await workbench.planFor(dirty.map((d) => d.path), L(`${dirty.length} 件のファイルを編集`, `Edit ${dirty.length} files`)));
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    }
  };
  if (!dirty.length) {
    return (
      <p className="px-3 py-2 text-xs leading-relaxed text-slate-400">
        {L('まだ書き込んでいない編集と、AI の提案がここに並びます。', 'Edits you have not written yet and AI suggestions appear here.')}
      </p>
    );
  }
  return (
    <div className="flex h-full flex-col">
      <div className="px-2 pb-2">
        <button type="button" onClick={() => void all()} className="h-7 w-full rounded-md bg-indigo-600 text-xs font-medium text-white hover:bg-indigo-500">
          {L(`${dirty.length} 件をまとめて確認`, `Review all ${dirty.length}`)}
        </button>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto">
        {dirty.map((d) => (
          <div key={d.path} className={`group flex h-8 items-center gap-2 px-3 text-[12px] hover:bg-hover ${d.path === active ? 'bg-indigo-500/20' : ''}`}>
            <button
              type="button"
              title={d.path}
              onClick={() => {
                workbench.openFile(d.path);
                if (!d.review) workbench.review(d.path, { original: d.base ?? '', source: 'save' });
              }}
              className="flex min-w-0 flex-1 items-center gap-2 text-left"
            >
              <span className="truncate text-slate-200">{d.path.slice(d.path.lastIndexOf('/') + 1)}</span>
              <span className="truncate text-[11px] text-slate-500">{d.path.slice(0, Math.max(0, d.path.lastIndexOf('/')))}</span>
            </button>
            <button
              type="button"
              aria-label={L(`${d.path} の変更を破棄`, `Discard changes in ${d.path}`)}
              title={L('破棄', 'Discard')}
              onClick={() => workbench.revert(d.path)}
              className="hidden shrink-0 text-slate-400 hover:text-slate-100 group-focus-within:block group-hover:block"
            >
              <Undo2 className="h-3.5 w-3.5" />
            </button>
            {d.disk && <AlertTriangle className="h-3 w-3 shrink-0 text-amber-300" />}
            <span className="shrink-0 text-[10.5px] text-indigo-300">{d.review?.by === 'replace' ? L('置換', 'Replace') : d.review?.source === 'ai' && !d.review.by ? 'AI' : d.base === null ? L('新規', 'New') : ''}</span>
          </div>
        ))}
      </div>
    </div>
  );
}

function EmptyState({ problems }: { problems: Problem[] }) {
  const L = useL();
  const listing = useWorkbench((s) => s.listing);
  const main = listing?.files.filter((f) => f.role === 'instruction' && !f.path.includes('/')) ?? [];
  const errors = problems.filter((p) => p.severity !== 'info').slice(0, 4);
  return (
    <div className="grid min-h-0 flex-1 place-items-center overflow-y-auto p-8">
      <div className="w-full max-w-md space-y-7 text-xs">
        {main.length > 0 && (
          <div>
            <h2 className="mb-2 text-[13px] font-semibold text-slate-200">{L('ルートの指示書', 'Root instructions')}</h2>
            {main.map((f) => (
              <button
                key={f.path}
                type="button"
                onClick={() => workbench.openFile(f.path)}
                className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-slate-300 hover:bg-hover"
              >
                {f.path}
                <span className="tabular-nums text-slate-500">{f.tokens.toLocaleString()} tokens</span>
              </button>
            ))}
          </div>
        )}
        {errors.length > 0 && (
          <div>
            <h2 className="mb-2 text-[13px] font-semibold text-slate-200">{L('先に直したいところ', 'Worth fixing first')}</h2>
            {errors.map((p) => (
              <button
                key={p.key}
                type="button"
                onClick={() => workbench.openFile(p.path, { line: p.line })}
                className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left hover:bg-hover"
              >
                <span className={`h-2 w-2 shrink-0 rounded-full ${p.severity === 'error' ? 'bg-rose-400' : 'bg-amber-400'}`} />
                <span className="min-w-0 flex-1 truncate text-slate-300">{p.title}</span>
                <span className="shrink-0 text-slate-500">{p.path.slice(p.path.lastIndexOf('/') + 1)}</span>
              </button>
            ))}
          </div>
        )}
        <dl className="grid grid-cols-[1fr_auto] gap-y-2 px-2 text-slate-400">
          {(
            [
              [L('ファイルを開く', 'Open a file'), KEYS.quickOpen],
              [L('コマンドを実行', 'Run a command'), KEYS.commands],
              [L('AI に相談', 'Ask AI'), KEYS.chat],
              [L('ハーネス全体を検索', 'Search the harness'), KEYS.search],
              [L('すべてのショートカット', 'All shortcuts'), KEYS.help],
            ] as const
          ).map(([name, key]) => (
            <div key={name} className="contents">
              <dt>{name}</dt>
              <dd>
                <Kbd>{label(key)}</Kbd>
              </dd>
            </div>
          ))}
        </dl>
      </div>
    </div>
  );
}
