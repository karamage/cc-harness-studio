// リファクタリングのメニュー（⌘.）と入力画面。結果は変更案として下のパネルに出し、ここでは書き込まない。

import { useEffect, useRef, useState } from 'react';
import { AlertTriangle, Bot, Clipboard, FlaskConical, Loader2, Package, PencilLine, Ruler, Shield, Sparkles, X } from 'lucide-react';
import { copyText } from '../clipboard';
import { useL } from '../i18n/useL';
import { useActions } from './actions';
import { runComposer, workbenchApi } from './api';
import {
  type AgentAccess,
  ciStep,
  type FormKind,
  NAME_RE,
  parseNaming,
  type RefactorAction,
  type RefactorForm,
  type Refactoring,
  type RefactorOptions,
  type RefactorTarget,
  toAction,
} from './refactor';
import { isDirty, workbench } from './store';
import { MenuItem, Popover } from './ui';

const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));
const PREVIEW_DELAY = 300;

type L = (ja: string, en: string) => string;

/** 変更案を作り、ほかの下書きを巻き戻さないことを確かめる。 */
async function build(target: RefactorTarget, action: RefactorAction, L: L): Promise<Refactoring> {
  const { repoRoot } = workbench.get();
  const result = await workbenchApi.refactor(repoRoot ?? '', target, action);
  const dirty = result.plan.changes.map((c) => c.rel_path).filter((p) => isDirty(workbench.get().docs[p]));
  if (dirty.length) {
    throw new Error(L(`${dirty.join(', ')} に未保存の変更があります。先に適用するか破棄してください`, `${dirty.join(', ')} has unsaved changes. Apply or discard them first`));
  }
  return result;
}

interface MenuProps {
  target: RefactorTarget;
  style: React.CSSProperties;
  onClose: () => void;
}

export function RefactorMenu({ target, style, onClose }: MenuProps) {
  const L = useL();
  const actions = useActions();
  const [options, setOptions] = useState<RefactorOptions | null>(null);
  const [error, setError] = useState('');
  const [form, setForm] = useState<FormKind | null>(null);
  const [busy, setBusy] = useState(false);
  const menu = useRef<HTMLDivElement>(null);
  const alive = useRef(true);

  useEffect(() => {
    alive.current = true;
    workbenchApi
      .refactorOptions(workbench.get().repoRoot ?? '', target)
      .then((o) => alive.current && setOptions(o))
      .catch((e) => alive.current && setError(errorText(e)));
    return () => {
      alive.current = false;
    };
  }, [target]);

  // 候補が届いてから、最初の操作へフォーカスを移す。それまでも Esc が届くよう、枠自体に置いておく
  useEffect(() => {
    (menu.current?.querySelector<HTMLElement>('button') ?? menu.current)?.focus();
  }, [options]);

  const direct = async (action: RefactorAction) => {
    // ボタンを無効にするとフォーカスが外れ、Esc で閉じられなくなるので、押せるまま無視する
    if (busy) return;
    setBusy(true);
    setError('');
    try {
      const r = await build(target, action, L);
      if (!alive.current) return;
      actions.stage(r.plan);
      if (r.notes.length) actions.notify('ok', r.notes.join('\n'));
      onClose();
    } catch (e) {
      if (!alive.current) return;
      setError(errorText(e));
      setBusy(false);
    }
  };

  if (form && options) return <RefactorDialog kind={form} target={target} options={options} onClose={onClose} />;

  const ex = options?.extract;
  const lines = ex && (ex.from_line === ex.to_line ? L(`${ex.from_line} 行目`, `Ln ${ex.from_line}`) : L(`${ex.from_line}–${ex.to_line} 行目`, `Ln ${ex.from_line}–${ex.to_line}`));
  const empty = options && !ex && !options.skill && options.rules.every((r) => !r.can_guard && !r.can_test && !r.ci_command);
  return (
    <Popover onClose={onClose} className="absolute max-h-80 w-80 overflow-y-auto" style={style}>
      <div ref={menu} role="group" aria-label={L('リファクタリング', 'Refactor')} tabIndex={-1} className="outline-none">
        {error ? (
          <p role="alert" className="px-2.5 py-1.5 text-xs text-rose-300">
            {error}
          </p>
        ) : !options || busy ? (
          <p className="flex items-center gap-2 px-2.5 py-1.5 text-xs text-slate-400">
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
            {busy ? L('変更案を作っています…', 'Preparing changes…') : L('できる操作を調べています…', 'Checking what can be done…')}
          </p>
        ) : null}
        {ex && (
          <>
            <div className="truncate px-2.5 pb-1 pt-1.5 text-[11px] text-slate-400" title={ex.title}>
              {lines} · {ex.title}
            </div>
            <MenuItem onClick={() => setForm('extract_skill')}>
              <Package className="h-3.5 w-3.5 text-emerald-300" />
              {L('Skill に切り出す', 'Extract to a skill')}
            </MenuItem>
            {ex.to_rule && (
              <MenuItem onClick={() => setForm('move_to_rule')}>
                <Ruler className="h-3.5 w-3.5 text-indigo-300" />
                {L('パス別ルールに移す', 'Move to a path rule')}
              </MenuItem>
            )}
            <MenuItem onClick={() => setForm('extract_agent')}>
              <Bot className="h-3.5 w-3.5 text-violet-300" />
              {L('サブエージェントに分ける', 'Extract to a subagent')}
            </MenuItem>
          </>
        )}
        {options?.rules.map((r) => (
          <div key={r.line} className="mt-1 border-t border-line pt-1">
            <div className="truncate px-2.5 pb-1 pt-0.5 text-[11px] text-slate-400" title={r.text}>
              {L(`${r.line} 行目`, `Ln ${r.line}`)} · {r.text}
            </div>
            {r.can_guard && (
              <MenuItem onClick={() => void direct({ kind: 'add_guard', line: r.line })}>
                <Shield className="h-3.5 w-3.5 text-rose-300" />
                {r.kind === 'forbid_read_secret'
                  ? L('permissions で禁止する', 'Deny with permissions')
                  : r.kind === 'forbid_edit_path'
                    ? L('Hook に変換し、テストも作る', 'Convert to a hook with tests')
                    : L('Hook に変換する', 'Convert to a hook')}
              </MenuItem>
            )}
            {r.can_test && (
              <MenuItem onClick={() => void direct({ kind: 'add_tests', line: r.line })}>
                <FlaskConical className="h-3.5 w-3.5 text-amber-300" />
                {L('回帰テストを作る', 'Create regression tests')}
              </MenuItem>
            )}
            {r.ci_command && (
              <MenuItem
                onClick={() => {
                  copyText(ciStep(r.ci_command!)).then(
                    () => actions.notify('ok', L('コピーしました。.github/workflows の steps に貼り付けてください', 'Copied. Paste it into steps in .github/workflows')),
                    (e) => actions.notify('err', errorText(e)),
                  );
                  onClose();
                }}
              >
                <Clipboard className="h-3.5 w-3.5 text-sky-300" />
                {L('CI のチェックとしてコピー', 'Copy as a CI check')}
              </MenuItem>
            )}
            {r.enforced_by && (
              <div className="truncate px-2.5 py-1 text-[11px] text-slate-500" title={r.enforced_by}>
                {L('強制済み', 'Enforced')}: {r.enforced_by}
              </div>
            )}
          </div>
        ))}
        {options?.skill && (
          <div className={ex || options.rules.length ? 'mt-1 border-t border-line pt-1' : ''}>
            <MenuItem onClick={() => setForm('rename_skill')}>
              <PencilLine className="h-3.5 w-3.5 text-slate-300" />
              {L(`Skill「${options.skill}」の名前を変える`, `Rename skill “${options.skill}”`)}
            </MenuItem>
          </div>
        )}
        {empty && (
          <p className="px-2.5 py-1.5 text-xs text-slate-400">
            {L('ここでできる操作はありません。指示書の節や箇条書きを選んでください。', 'Nothing to refactor here. Select a section or list in an instruction file.')}
          </p>
        )}
      </div>
    </Popover>
  );
}

const input = 'w-full rounded-md border border-line-strong bg-base px-2.5 py-1.5 text-xs text-slate-100 outline-none placeholder:text-slate-500 focus:border-indigo-400';

function RefactorDialog({ kind, target, options, onClose }: { kind: FormKind; target: RefactorTarget; options: RefactorOptions; onClose: () => void }) {
  const L = useL();
  const actions = useActions();
  const ex = options.extract;
  const [form, setForm] = useState<RefactorForm>({
    name: kind === 'rename_skill' ? (options.skill ?? '') : (ex?.name ?? ''),
    description: ex?.description ?? '',
    paths: ex?.paths.join('\n') ?? '',
    access: 'read',
  });
  const [preview, setPreview] = useState<{ key: string; result: Refactoring | null; error: string } | null>(null);
  const [asking, setAsking] = useState(false);
  const [askError, setAskError] = useState('');
  const abort = useRef<AbortController | null>(null);
  useEffect(() => () => abort.current?.abort(), []);

  const action = toAction(kind, form);
  const unchanged = kind === 'rename_skill' && form.name.trim() === options.skill;
  const key = action && !unchanged ? JSON.stringify(action) : '';
  // 入力が止まってから作り直す。古い入力の結果は、いまの入力のものとして見せない
  useEffect(() => {
    if (!key) return;
    let current = true;
    const timer = window.setTimeout(() => {
      build(target, JSON.parse(key) as RefactorAction, L).then(
        (result) => current && setPreview({ key, result, error: '' }),
        (e) => current && setPreview({ key, result: null, error: errorText(e) }),
      );
    }, PREVIEW_DELAY);
    return () => {
      current = false;
      window.clearTimeout(timer);
    };
  }, [key, target, L]);
  const shown = key && preview?.key === key ? preview : null;
  const result = shown?.result ?? null;

  const ask = async () => {
    if (!ex || asking) return;
    setAsking(true);
    setAskError('');
    const ac = new AbortController();
    abort.current = ac;
    let text = '';
    let failed = '';
    const lines = target.content.split('\n').slice(ex.from_line - 1, ex.to_line).join('\n');
    const what = kind === 'extract_agent' ? 'Claude Code subagent' : 'Claude Code skill';
    try {
      await runComposer(
        {
          mode: 'inline',
          prompt: `The selection will be moved to a new ${what}. Do not rewrite it. Instead, return exactly two lines as the replacement text:\nname: <short kebab-case name in lowercase ASCII>\ndescription: <one or two sentences: what it does and when to use it, with the words a user would type. Same language as the selection>`,
          selection: { path: target.path, from_line: ex.from_line, to_line: ex.to_line, text: lines },
          files: [],
        },
        (ev) => {
          if (ev.type === 'replacement') text = ev.text;
          if (ev.type === 'error') failed = ev.message;
        },
        ac.signal,
      );
    } catch (e) {
      failed = errorText(e);
    }
    if (ac.signal.aborted) return;
    setAsking(false);
    const named = parseNaming(text);
    if (failed || !named) return setAskError(failed || L('案を受け取れませんでした。もう一度試すか、直接書いてください', 'No usable suggestion. Try again or write it yourself'));
    // 先に自分で付けた名前は残す
    setForm((f) => ({ ...f, name: f.name.trim() && f.name !== ex.name ? f.name : named.name, description: named.description }));
  };

  const title = {
    extract_skill: L('Skill に切り出す', 'Extract to a skill'),
    extract_agent: L('サブエージェントに分ける', 'Extract to a subagent'),
    move_to_rule: L('パス別ルールに移す', 'Move to a path rule'),
    rename_skill: L('Skill の名前を変える', 'Rename skill'),
  }[kind];
  const describes = kind === 'extract_skill' || kind === 'extract_agent';
  const badName = !!form.name.trim() && !NAME_RE.test(form.name.trim());
  const delta = result ? result.after_tokens - result.before_tokens : 0;

  return (
    <div className="no-print fixed inset-0 z-50 flex items-start justify-center bg-black/60 px-4 pt-20" onMouseDown={onClose}>
      <form
        role="dialog"
        aria-modal="true"
        aria-label={title}
        className="flex max-h-[80vh] w-full max-w-xl flex-col rounded-xl border border-line-strong bg-float shadow-2xl shadow-black/60"
        onMouseDown={(e) => e.stopPropagation()}
        onKeyDown={(e) => {
          if (e.key !== 'Escape' || e.nativeEvent.isComposing) return;
          e.stopPropagation();
          onClose();
        }}
        onSubmit={(e) => {
          e.preventDefault();
          if (!result) return;
          actions.stage(result.plan, 'files', true);
          onClose();
        }}
      >
        <div className="flex items-start justify-between gap-3 px-5 pt-4">
          <div className="min-w-0">
            <h2 className="text-sm font-semibold text-slate-50">{title}</h2>
            <p className="truncate text-[11.5px] text-slate-400">
              {kind === 'rename_skill' || !ex ? target.path : `${target.path}:${ex.from_line}-${ex.to_line} · ${ex.title}`}
            </p>
          </div>
          <button type="button" onClick={onClose} aria-label={L('閉じる', 'Close')} className="rounded p-1 text-slate-400 hover:bg-hover hover:text-slate-100">
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="min-h-0 flex-1 space-y-3 overflow-y-auto px-5 py-4">
          <label className="block text-xs text-slate-300">
            {L('名前', 'Name')}
            <input
              autoFocus
              spellCheck={false}
              value={form.name}
              onFocus={(e) => e.target.select()}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
              placeholder={L('例: release-check', 'e.g. release-check')}
              aria-invalid={badName}
              className={`${input} mt-1`}
            />
            {badName && <span className="mt-1 block text-rose-300">{L('英小文字と数字を - でつないでください', 'Use lowercase letters and digits joined by hyphens')}</span>}
          </label>

          {describes && (
            <div>
              <div className="flex items-center justify-between">
                <label htmlFor="refactor-description" className="text-xs text-slate-300">
                  {kind === 'extract_skill' ? L('いつ使うか', 'When to use it') : L('いつ任せるか', 'When to delegate to it')}
                </label>
                {actions.aiAvailable && (
                  <button type="button" onClick={() => void ask()} disabled={asking} className="flex items-center gap-1 rounded px-1.5 py-0.5 text-xs text-indigo-300 hover:bg-hover disabled:opacity-60">
                    {asking ? <Loader2 className="h-3 w-3 animate-spin" /> : <Sparkles className="h-3 w-3" />}
                    {asking ? L('考えています…', 'Thinking…') : L('AI に名前と説明を書いてもらう', 'Suggest with AI')}
                  </button>
                )}
              </div>
              <textarea
                id="refactor-description"
                rows={3}
                value={form.description}
                onChange={(e) => setForm({ ...form, description: e.target.value })}
                className={`${input} mt-1 resize-y`}
              />
              {askError && (
                <p role="alert" className="mt-1 text-xs text-rose-300">
                  {askError}
                </p>
              )}
            </div>
          )}

          {kind === 'extract_agent' && (
            <label className="block text-xs text-slate-300">
              {L('使えるツール', 'Tools')}
              <select value={form.access} onChange={(e) => setForm({ ...form, access: e.target.value as AgentAccess })} className={`${input} mt-1`}>
                <option value="read">{L('読み取りだけ（Read, Grep, Glob）', 'Read only (Read, Grep, Glob)')}</option>
                <option value="run">{L('読み取りとコマンドの実行（+ Bash）', 'Read and run commands (+ Bash)')}</option>
                <option value="all">{L('制限しない', 'No restriction')}</option>
              </select>
            </label>
          )}

          {kind === 'move_to_rule' && (
            <label className="block text-xs text-slate-300">
              {L('対象のパス（1 行に 1 つ）', 'Paths (one per line)')}
              <textarea
                rows={2}
                spellCheck={false}
                value={form.paths}
                onChange={(e) => setForm({ ...form, paths: e.target.value })}
                placeholder={L('例: packages/api/**', 'e.g. packages/api/**')}
                className={`${input} mt-1 resize-y`}
              />
            </label>
          )}

          <div aria-live="polite" className="min-h-24 rounded-md border border-line bg-base px-3 py-2 text-xs text-slate-300">
            {!key ? (
              <p className="text-slate-400">{unchanged ? L('新しい名前を入れると、変わるファイルを表示します。', 'Enter a new name to see which files change.') : L('項目を埋めると、変わるファイルを表示します。', 'Fill in the fields to see which files change.')}</p>
            ) : !shown ? (
              <p className="flex items-center gap-2 text-slate-400">
                <Loader2 className="h-3 w-3 animate-spin" />
                {L('変更案を作っています…', 'Preparing changes…')}
              </p>
            ) : shown.error ? (
              <p role="alert" className="text-rose-300">
                {shown.error}
              </p>
            ) : (
              result && (
                <>
                  <div className="flex items-baseline justify-between gap-3">
                    <span>{L('常に読み込む推定トークン数', 'Estimated always-on tokens')}</span>
                    <span className="shrink-0 tabular-nums">
                      {result.before_tokens.toLocaleString()} → {result.after_tokens.toLocaleString()}{' '}
                      <b className={delta < 0 ? 'text-emerald-300' : delta > 0 ? 'text-amber-300' : 'text-slate-400'}>
                        {delta < 0 ? '−' : delta > 0 ? '+' : '±'}
                        {Math.abs(delta).toLocaleString()}
                      </b>
                    </span>
                  </div>
                  <ul className="mt-2 space-y-0.5 border-t border-line pt-2">
                    {result.plan.changes.map((c) => (
                      <li key={c.rel_path} className="flex gap-2">
                        <span className={`w-8 shrink-0 ${c.operation === 'create' ? 'text-emerald-300' : c.operation === 'delete' ? 'text-rose-300' : 'text-slate-400'}`}>
                          {c.operation === 'create' ? L('新規', 'New') : c.operation === 'delete' ? L('削除', 'Del') : L('変更', 'Edit')}
                        </span>
                        <span className="min-w-0 break-all">{c.rel_path}</span>
                      </li>
                    ))}
                  </ul>
                  {result.notes.map((n) => (
                    <p key={n} className="mt-2 flex gap-1.5 text-amber-200">
                      <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0 text-amber-300" />
                      <span className="min-w-0 break-words">{n}</span>
                    </p>
                  ))}
                </>
              )
            )}
          </div>
        </div>

        <div className="flex justify-end gap-2 border-t border-line px-5 py-3">
          <button type="button" onClick={onClose} className="rounded-md px-3 py-1.5 text-xs text-slate-300 hover:bg-hover">
            {L('やめる', 'Cancel')}
          </button>
          <button type="submit" disabled={!result} className="rounded-md bg-indigo-600 px-4 py-1.5 text-xs font-medium text-white hover:bg-indigo-500 disabled:opacity-40">
            {L('差分を確認', 'Review changes')}
          </button>
        </div>
      </form>
    </div>
  );
}
