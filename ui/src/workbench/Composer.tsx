import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowUp,
  Check,
  ChevronRight,
  Copy,
  FilePlus2,
  FileText,
  History,
  Loader2,
  Pencil,
  Plus,
  RotateCcw,
  Square,
  TextSelect,
  Trash2,
  X,
} from 'lucide-react';
import { copyText } from '../clipboard';
import { useL } from '../i18n/useL';
import { useSettings } from '../settings/SettingsContext';
import { useActions } from './actions';
import { chatDraft, EMPTY_DRAFT, sendChat, stopChat } from './chat';
import { fuzzy } from './fuzzy';
import { KEYS, label } from './keys';
import { Markdown } from './Markdown';
import { composerIntent, selectionSignal } from './signal';
import { type EditCard, isDirty, type Message, useWorkbench, workbench } from './store';
import type { Problem, Selection } from './types';
import { IconButton, Kbd, MenuItem, Popover, ROLE_META } from './ui';

const base = (p: string) => p.slice(p.lastIndexOf('/') + 1);
const rangeOf = (s: Selection) => `${base(s.path)}:${s.from_line}${s.to_line > s.from_line ? `-${s.to_line}` : ''}`;
const openAt = (path: string, line?: number) => workbench.openFile(path, { line });

let lastIntent = 0;

export default function Composer({
  onClose,
  onOpenSettings,
  onShowEditor,
  problems,
}: {
  onClose: () => void;
  onOpenSettings: () => void;
  /** 提案やファイルを開いたとき、エディタ画面へ移る */
  onShowEditor: () => void;
  problems: Problem[];
}) {
  const L = useL();
  const { aiAvailable } = useActions();
  const { settings } = useSettings();
  const threads = useWorkbench((s) => s.threads);
  const threadId = useWorkbench((s) => s.threadId);
  const active = useWorkbench((s) => s.active);
  const thread = threads.find((t) => t.id === threadId) ?? null;
  const [historyOpen, setHistoryOpen] = useState(false);
  const draft = chatDraft.use();
  const intent = composerIntent.use();
  const input = useRef<HTMLTextAreaElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const stick = useRef(true);
  const messages = thread?.messages ?? [];
  const last = messages[messages.length - 1];
  const busy = last?.status === 'running';

  const patch = useCallback((p: Partial<typeof draft>) => chatDraft.set({ ...chatDraft.get(), ...p }), []);

  const send = useCallback(
    (over: Partial<typeof draft> = {}) => {
      const d = { ...chatDraft.get(), ...over };
      if (!d.text.trim()) return;
      const files = [...new Set([...(workbench.get().active ? [workbench.get().active!] : []), ...d.files])];
      chatDraft.set({ ...EMPTY_DRAFT, mode: chatDraft.get().mode });
      stick.current = true;
      void sendChat({ ...d, text: d.text.trim(), files });
    },
    [],
  );

  // エディタや指摘の一覧からの依頼を受け取る
  useEffect(() => {
    if (!intent || intent.nonce === lastIntent) return;
    lastIntent = intent.nonce;
    if (intent.send && intent.text) {
      send({ text: intent.text, files: intent.files ?? [], selection: intent.selection ?? null, mode: 'edit', replaceId: null });
    } else {
      const d = chatDraft.get();
      patch({
        text: intent.text ?? d.text,
        files: [...new Set([...d.files, ...(intent.files ?? [])])],
        selection: intent.selection ?? d.selection,
      });
    }
    input.current?.focus();
  }, [intent, patch, send]);

  // 末尾を見ているときだけ、新しい文章に合わせてスクロールする
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el && stick.current) el.scrollTop = el.scrollHeight;
  }, [messages]);
  useEffect(() => {
    stick.current = true;
    const el = scroller.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [threadId]);

  const openFile = useCallback(
    (path: string, line?: number) => {
      openAt(path, line);
      onShowEditor();
    },
    [onShowEditor],
  );

  return (
    <section
      data-composer
      aria-label={L('AI パネル', 'AI panel')}
      className="flex h-full min-h-0 flex-col bg-panel"
      onKeyDown={(e) => {
        if (e.key === 'Escape' && busy && threadId) stopChat(threadId);
      }}
    >
      <header className="relative flex h-9 shrink-0 items-center gap-1 border-b border-line px-2">
        <h2 className="min-w-0 flex-1 truncate px-1 text-[12px] font-medium text-slate-200">{thread?.title || L('新しい会話', 'New chat')}</h2>
        <IconButton title={L('新しい会話', 'New chat')} onClick={() => (workbench.newThread(), input.current?.focus())}>
          <Plus className="h-3.5 w-3.5" />
        </IconButton>
        <IconButton title={L('過去の会話', 'Past chats')} active={historyOpen} onClick={() => setHistoryOpen((v) => !v)}>
          <History className="h-3.5 w-3.5" />
        </IconButton>
        <IconButton title={`${L('閉じる', 'Close')} (${label(KEYS.chat)})`} onClick={onClose}>
          <X className="h-3.5 w-3.5" />
        </IconButton>
        {historyOpen && (
          <Popover onClose={() => setHistoryOpen(false)} className="absolute right-2 top-9 max-h-80 w-72 overflow-y-auto">
            {threads.filter((t) => t.messages.length).length === 0 && (
              <p className="px-2.5 py-2 text-xs text-slate-400">{L('会話はまだありません', 'No chats yet')}</p>
            )}
            {threads
              .filter((t) => t.messages.length)
              .map((t) => (
                <div key={t.id} className="flex items-center">
                  <div className="min-w-0 flex-1">
                    <MenuItem
                      onClick={() => {
                        workbench.selectThread(t.id);
                        setHistoryOpen(false);
                      }}
                    >
                      <span className={`truncate ${t.id === threadId ? 'text-indigo-200' : ''}`}>{t.title}</span>
                    </MenuItem>
                  </div>
                  <IconButton
                    title={L('この会話を削除', 'Delete this chat')}
                    onClick={() => {
                      stopChat(t.id);
                      workbench.deleteThread(t.id);
                    }}
                  >
                    <Trash2 className="h-3 w-3" />
                  </IconButton>
                </div>
              ))}
          </Popover>
        )}
      </header>

      <div
        ref={scroller}
        className="min-h-0 flex-1 overflow-y-auto px-3 py-3"
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        {messages.length === 0 ? (
          <Starters aiAvailable={aiAvailable} problems={problems} onPick={(text, files) => send({ text, files, mode: 'edit', selection: null, replaceId: null })} />
        ) : (
          <div className="space-y-4" aria-live="polite" aria-busy={busy}>
            {messages.map((m, i) =>
              m.role === 'user' ? (
                <UserMessage key={m.id} m={m} disabled={busy} onEdit={() => {
                  patch({ text: m.text, files: m.files ?? [], selection: m.selection ?? null, mode: m.mode ?? 'edit', replaceId: m.id });
                  input.current?.focus();
                }} />
              ) : (
                <Answer
                  key={m.id}
                  m={m}
                  openFile={openFile}
                  onRetry={
                    i === messages.length - 1 && messages[i - 1]
                      ? () => {
                          const u = messages[i - 1];
                          send({ text: u.text, files: u.files ?? [], selection: u.selection ?? null, mode: u.mode ?? 'edit', replaceId: u.id });
                        }
                      : undefined
                  }
                  onState={(n, state) =>
                    threadId &&
                    workbench.patchMessage(threadId, m.id, (x) => ({
                      ...x,
                      edits: x.edits?.map((e, k) => (k === n ? { ...e, state } : e)),
                    }))
                  }
                />
              ),
            )}
          </div>
        )}
      </div>

      <InputBox
        input={input}
        draft={draft}
        patch={patch}
        active={active}
        busy={busy}
        disabled={!aiAvailable}
        onSend={() => send()}
        onStop={() => threadId && stopChat(threadId)}
        model={settings?.models.composer ?? 'default'}
        onOpenSettings={onOpenSettings}
      />
    </section>
  );
}

function Starters({ aiAvailable, problems, onPick }: { aiAvailable: boolean; problems: Problem[]; onPick: (text: string, files: string[]) => void }) {
  const L = useL();
  const active = useWorkbench((s) => s.active);
  const listing = useWorkbench((s) => s.listing);
  if (!aiAvailable) {
    return (
      <div className="space-y-2 rounded-lg border border-line-strong p-3 text-xs leading-relaxed text-slate-300">
        <p className="font-semibold text-slate-100">{L('AI を使うには claude CLI が必要です', 'AI features need the claude CLI')}</p>
        <p>
          {L(
            'インストールしてログインし、アプリを開き直してください。ファイルの編集、検索、診断は AI なしでも使えます。',
            'Install it, log in, and reopen the app. Editing, search and diagnostics work without AI.',
          )}
        </p>
        <pre className="overflow-x-auto rounded bg-base p-2 text-[11px] text-slate-200">npm install -g @anthropic-ai/claude-code{'\n'}claude</pre>
      </div>
    );
  }
  const top = problems.filter((p) => p.severity !== 'info').slice(0, 5);
  const root = listing?.files.filter((f) => f.role === 'instruction' && !f.path.includes('/')).map((f) => f.path) ?? [];
  const ideas: { text: string; prompt: string; files: string[] }[] = [];
  if (top.length) {
    ideas.push({
      text: L(`見つかっている指摘を ${top.length} 件直す`, `Fix the top ${top.length} findings`),
      prompt: L('次の指摘を直してください。\n', 'Fix these findings.\n') + top.map((p) => `- ${p.path}${p.line ? `:${p.line}` : ''} ${p.title}`).join('\n'),
      files: [...new Set(top.map((p) => p.path).filter(Boolean))],
    });
  }
  if (active) {
    ideas.push({
      text: L(`${base(active)} を短く、守りやすくする`, `Make ${base(active)} shorter and easier to follow`),
      prompt: L(
        `${active} を見直して、重複や曖昧な指示をなくし、短く、守りやすい書き方に直してください。意味は変えないでください。`,
        `Tighten ${active}: remove duplicated or vague instructions and make each rule short and actionable. Keep the meaning.`,
      ),
      files: [active],
    });
  }
  ideas.push(
    {
      text: L('このリポジトリに足りないスキルを作る', 'Create a skill this repository is missing'),
      prompt: L(
        'リポジトリを読んで、繰り返し行う作業のうちスキルにすると効果が大きいものを 1 つ選び、SKILL.md を作ってください。選んだ理由も教えてください。',
        'Read the repository, pick the one recurring task that would benefit most from a skill, and create its SKILL.md. Explain why you picked it.',
      ),
      files: root,
    },
    {
      text: L('口約束のルールをフックで強制する', 'Turn a written rule into an enforced hook'),
      prompt: L(
        '指示書に文章で書かれているだけのルールから、フックや権限設定で機械的に強制できるものを 1 つ選び、設定とスクリプトを提案してください。',
        'Pick one rule that is only written as prose and can be enforced mechanically with a hook or permission, then propose the settings and script.',
      ),
      files: root,
    },
  );
  return (
    <div className="flex min-h-full flex-col justify-end gap-1">
      <p className="mb-2 px-2 text-[12.5px] leading-relaxed text-slate-400">
        {L(
          'ハーネスについて聞く、または変更を頼めます。提案は差分で届き、適用するまでファイルは変わりません。',
          'Ask about this harness or request a change. Suggestions arrive as diffs, and no file changes until you apply them.',
        )}
      </p>
      {ideas.map((x) => (
        <button
          key={x.text}
          type="button"
          onClick={() => onPick(x.prompt, x.files)}
          className="flex items-center gap-2 rounded-md px-2 py-2 text-left text-[12.5px] text-slate-200 hover:bg-hover"
        >
          <span className="min-w-0 flex-1">{x.text}</span>
          <ChevronRight className="h-3.5 w-3.5 shrink-0 text-slate-500" />
        </button>
      ))}
    </div>
  );
}

function UserMessage({ m, onEdit, disabled }: { m: Message; onEdit: () => void; disabled: boolean }) {
  const L = useL();
  return (
    <div className="group rounded-lg border border-line-strong bg-raise px-3 py-2">
      <div className="flex items-start gap-2">
        <p className="min-w-0 flex-1 whitespace-pre-wrap break-words text-[13px] leading-relaxed text-slate-100">{m.text}</p>
        <button
          type="button"
          disabled={disabled}
          onClick={onEdit}
          title={L('書き直して送り直す', 'Edit and resend')}
          aria-label={L('書き直して送り直す', 'Edit and resend')}
          className="shrink-0 pt-0.5 text-slate-400 opacity-0 hover:text-slate-100 focus-visible:opacity-100 disabled:hidden group-hover:opacity-100"
        >
          <Pencil className="h-3 w-3" />
        </button>
      </div>
      {(!!m.files?.length || m.selection) && (
        <p className="mt-1 truncate text-[11px] text-slate-500">
          {[m.selection && rangeOf(m.selection), ...(m.files ?? []).map(base)].filter(Boolean).join(', ')}
        </p>
      )}
    </div>
  );
}

function Answer({
  m,
  openFile,
  onRetry,
  onState,
}: {
  m: Message;
  openFile: (path: string, line?: number) => void;
  onRetry?: () => void;
  onState: (index: number, state: EditCard['state']) => void;
}) {
  const L = useL();
  const [open, setOpen] = useState(false);
  const [copied, setCopied] = useState(false);
  const steps = m.steps ?? [];
  const running = m.status === 'running';
  const now = steps[steps.length - 1];
  const verb = (name: string) =>
    name === 'Edit' ? L('変更案を作成', 'Drafting') : name === 'Read' ? L('読み込み', 'Reading') : L('検索', 'Searching');
  return (
    <div className="group/answer px-1">
      {steps.length > 0 && (
        <div className="mb-2 text-[11.5px] text-slate-400">
          <button type="button" aria-expanded={open} onClick={() => setOpen((v) => !v)} className="flex max-w-full items-center gap-1 hover:text-slate-200">
            <ChevronRight className={`h-3 w-3 shrink-0 transition-transform ${open ? 'rotate-90' : ''}`} />
            <span className="truncate">
              {running && now
                ? `${verb(now.name)}: ${now.target}`
                : L(`${steps.length} 件の操作`, `${steps.length} step${steps.length > 1 ? 's' : ''}`)}
            </span>
          </button>
          {open && (
            <ul className="ml-1.5 mt-1 space-y-0.5 border-l border-line-strong pl-3">
              {steps.map((s, i) => (
                <li key={i} className="truncate" title={s.target}>
                  {verb(s.name)} <span className="text-slate-300">{s.target}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
      {m.text.trim() && <Markdown text={m.text.trim()} onOpen={openFile} />}
      {running && (
        <div className="mt-2 flex items-center gap-2 text-[11.5px] text-slate-400" role="status">
          <Loader2 className="h-3 w-3 animate-spin" />
          {m.text ? L('続きを書いています', 'Still writing') : L('考えています', 'Thinking')}
        </div>
      )}
      {!!m.edits?.length && <Edits edits={m.edits} openFile={openFile} onState={onState} />}
      {m.status === 'error' && (
        <div role="alert" className="mt-2 rounded-md border border-rose-400/40 bg-rose-400/10 px-3 py-2 text-xs text-rose-100">
          <div className="whitespace-pre-wrap break-words">{m.error}</div>
          {/log ?in|auth|api key/i.test(m.error ?? '') && (
            <p className="mt-1 text-rose-200/90">
              {L('ターミナルで claude を起動してログインしてから、もう一度送ってください。', 'Run claude in a terminal, log in, then send this again.')}
            </p>
          )}
        </div>
      )}
      {m.status === 'stopped' && <p className="mt-2 text-[11.5px] text-slate-400">{L('途中で停止しました', 'Stopped')}</p>}
      {!running && (
        <div className="mt-1.5 flex items-center gap-1 opacity-0 transition-opacity focus-within:opacity-100 group-hover/answer:opacity-100">
          {m.text && (
            <IconButton
              title={L('回答をコピー', 'Copy answer')}
              onClick={() =>
                void copyText(m.text).then(() => {
                  setCopied(true);
                  window.setTimeout(() => setCopied(false), 1400);
                })
              }
            >
              {copied ? <Check className="h-3 w-3 text-emerald-300" /> : <Copy className="h-3 w-3" />}
            </IconButton>
          )}
          {onRetry && (
            <IconButton title={L('もう一度答えてもらう', 'Try again')} onClick={onRetry}>
              <RotateCcw className="h-3 w-3" />
            </IconButton>
          )}
          {m.durationMs !== undefined && <span className="text-[11px] tabular-nums text-slate-500">{(m.durationMs / 1000).toFixed(1)}s</span>}
        </div>
      )}
    </div>
  );
}

type Live = EditCard['state'] | 'draft' | 'closed' | 'undone';

function Edits({ edits, openFile, onState }: { edits: EditCard[]; openFile: (p: string) => void; onState: (i: number, s: EditCard['state']) => void }) {
  const L = useL();
  const actions = useActions();
  const docs = useWorkbench((s) => s.docs);
  const [busy, setBusy] = useState(false);
  const live = (e: EditCard): Live => {
    const d = docs[e.path];
    // 適用したあとに「元に戻す」で取り消された
    if (e.state === 'applied' && d?.status === 'ready' && !isDirty(d) && d.base === e.old_content) return 'undone';
    if (e.state !== 'pending') return e.state;
    if (!d || d.status !== 'ready') return 'closed';
    if (isDirty(d)) return d.review?.source === 'ai' ? 'pending' : 'draft';
    return d.base === e.old_content ? 'rejected' : 'applied';
  };
  // 決着した提案は記録しておき、後の編集に影響されないようにする
  useEffect(() => {
    edits.forEach((e, i) => {
      if (e.state !== 'pending' || (e.error && !docs[e.path])) return;
      const s = live(e);
      if (s === 'applied' || s === 'rejected') onState(i, s);
    });
  });
  const open = edits.filter((e) => ['pending', 'draft'].includes(live(e)) && !docs[e.path]?.disk);
  const paths = open.map((e) => e.path);
  const all = async () => {
    setBusy(true);
    try {
      const plan = await workbench.planFor(paths, L(`AI の提案（${paths.length} 件）`, `AI suggestions (${paths.length})`));
      // 複数のファイルは、まとめて差分を見せてから書き込む
      actions.stage(plan);
    } catch (e) {
      actions.notify('err', e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };
  const stateText: Record<Live, string> = {
    pending: L('確認待ち', 'To review'),
    draft: L('下書き', 'Draft'),
    applied: L('適用済み', 'Applied'),
    rejected: L('却下', 'Rejected'),
    undone: L('元に戻した', 'Undone'),
    conflict: L('内容が変わっています', 'File has changed'),
    closed: L('未適用', 'Not applied'),
  };
  return (
    <div className="mt-3 overflow-hidden rounded-lg border border-line-strong">
      {edits.map((e, i) => {
        const s = live(e);
        const broken = !!e.error && s === 'closed';
        return (
          <div key={e.path} className="border-b border-line last:border-b-0">
            <button
              type="button"
              disabled={broken}
              onClick={() => {
                if (s === 'closed' || s === 'conflict' || s === 'undone' || s === 'rejected') {
                  // 現在の内容との差として開き直すので、間の編集が黙って消えることはない
                  void workbench.propose(e.path, null, e.new_content, true, true).then((ok) => {
                    if (ok) onState(i, 'pending');
                    onOpen();
                  });
                } else onOpen();
                function onOpen() {
                  openFile(e.path);
                }
              }}
              className="flex w-full items-center gap-2 px-3 py-2 text-left text-[12px] hover:bg-hover disabled:cursor-default disabled:hover:bg-transparent"
            >
              {e.old_content === null ? <FilePlus2 className="h-3.5 w-3.5 shrink-0 text-emerald-300" /> : <FileText className="h-3.5 w-3.5 shrink-0 text-slate-400" />}
              <span className="min-w-0 flex-1 truncate text-slate-100" title={e.path}>
                {e.path}
              </span>
              <span
                className={`shrink-0 text-[11px] ${
                  s === 'applied' ? 'text-emerald-300' : s === 'pending' || s === 'draft' ? 'text-indigo-300' : s === 'conflict' || broken ? 'text-amber-300' : 'text-slate-400'
                }`}
              >
                {broken ? L('提案できません', 'Unusable') : stateText[s]}
              </span>
            </button>
            {e.error && s !== 'applied' && s !== 'rejected' && (
              <p className="flex gap-1.5 px-3 pb-2 text-[11.5px] text-amber-200">
                <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
                <span className="min-w-0 break-words">{e.error}</span>
              </p>
            )}
          </div>
        );
      })}
      {paths.length > 1 && (
        <button
          type="button"
          disabled={busy}
          onClick={() => void all()}
          className="flex w-full items-center justify-center gap-2 border-t border-line bg-raise py-1.5 text-xs font-medium text-slate-100 hover:bg-hover disabled:opacity-50"
        >
          {busy && <Loader2 className="h-3 w-3 animate-spin" />}
          {L(`${paths.length} 件をまとめて確認`, `Review all ${paths.length}`)}
        </button>
      )}
    </div>
  );
}

function InputBox({
  input,
  draft,
  patch,
  active,
  busy,
  disabled,
  onSend,
  onStop,
  model,
  onOpenSettings,
}: {
  input: React.RefObject<HTMLTextAreaElement | null>;
  draft: ReturnType<typeof chatDraft.get>;
  patch: (p: Partial<ReturnType<typeof chatDraft.get>>) => void;
  active: string | null;
  busy: boolean;
  disabled: boolean;
  onSend: () => void;
  onStop: () => void;
  model: string;
  onOpenSettings: () => void;
}) {
  const L = useL();
  const listing = useWorkbench((s) => s.listing);
  const selection = selectionSignal.use();
  const [mention, setMention] = useState<{ from: number; query: string } | null>(null);
  const [pick, setPick] = useState(0);

  // 行数に合わせて入力欄を伸ばす
  useLayoutEffect(() => {
    const el = input.current;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = `${Math.min(220, el.scrollHeight)}px`;
  }, [draft.text, input]);

  const found = useMemo(() => {
    if (!mention || !listing) return [];
    return listing.files
      .map((f) => ({ f, m: fuzzy(mention.query, f.path) }))
      .filter((x) => x.m)
      .sort((a, b) => b.m!.score - a.m!.score)
      .slice(0, 8)
      .map((x) => x.f);
  }, [mention, listing]);

  const readMention = (el: HTMLTextAreaElement) => {
    const m = /(?:^|\s)@([^\s@]*)$/.exec(el.value.slice(0, el.selectionStart));
    setMention(m ? { from: el.selectionStart - m[1].length - 1, query: m[1] } : null);
    setPick(0);
  };
  const choose = (path: string) => {
    if (!mention) return;
    const el = input.current!;
    const text = `${draft.text.slice(0, mention.from)}@${path} ${draft.text.slice(el.selectionStart)}`;
    const at = mention.from + path.length + 2;
    patch({ text, files: [...new Set([...draft.files, path])] });
    setMention(null);
    requestAnimationFrame(() => {
      el.focus();
      el.setSelectionRange(at, at);
    });
  };

  const chips = draft.files.filter((f) => f !== active);
  const chip = 'flex h-6 max-w-full items-center gap-1 rounded border border-line-strong bg-raise pl-1.5 pr-1 text-[11px] text-slate-300';
  return (
    <div className="shrink-0 p-2">
      <div className="relative rounded-lg border border-line-strong bg-base focus-within:border-indigo-400/70">
        {mention && found.length > 0 && (
          <div role="listbox" aria-label={L('ファイルの候補', 'File suggestions')} className="absolute bottom-full left-0 z-40 mb-1 w-full overflow-hidden rounded-lg border border-line-strong bg-float p-1 shadow-2xl shadow-black/60">
            {found.map((f, i) => {
              const Icon = ROLE_META[f.role].icon;
              return (
                <button
                  key={f.path}
                  type="button"
                  role="option"
                  aria-selected={i === pick}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    choose(f.path);
                  }}
                  onMouseMove={() => setPick(i)}
                  className={`flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-xs ${i === pick ? 'bg-hover text-slate-50' : 'text-slate-300'}`}
                >
                  <Icon className={`h-3 w-3 shrink-0 ${ROLE_META[f.role].color}`} />
                  <span className="truncate">{f.path}</span>
                </button>
              );
            })}
          </div>
        )}
        <div className="flex flex-wrap gap-1 px-2 pt-2 empty:hidden">
          {active && (
            <span className={`${chip} pr-1.5`} title={L('開いているファイルは自動で渡します', 'The open file is included automatically')}>
              <FileText className="h-3 w-3 shrink-0 text-slate-500" />
              <span className="truncate">{base(active)}</span>
            </span>
          )}
          {draft.selection ? (
            <span className={chip} title={draft.selection.text.slice(0, 400)}>
              <TextSelect className="h-3 w-3 shrink-0 text-indigo-300" />
              <span className="truncate">{rangeOf(draft.selection)}</span>
              <button type="button" aria-label={L('選択範囲を外す', 'Remove selection')} onClick={() => patch({ selection: null })} className="hover:text-white">
                <X className="h-3 w-3" />
              </button>
            </span>
          ) : (
            selection && (
              <button type="button" onClick={() => patch({ selection })} className={`${chip} border-dashed pr-1.5 hover:text-white`}>
                <Plus className="h-3 w-3 shrink-0" />
                <span className="truncate">{L(`選択中の ${rangeOf(selection)}`, `Add ${rangeOf(selection)}`)}</span>
              </button>
            )
          )}
          {chips.map((f) => (
            <span key={f} className={chip} title={f}>
              <FileText className="h-3 w-3 shrink-0 text-slate-500" />
              <span className="truncate">{base(f)}</span>
              <button type="button" aria-label={L(`${f} を外す`, `Remove ${f}`)} onClick={() => patch({ files: draft.files.filter((x) => x !== f) })} className="hover:text-white">
                <X className="h-3 w-3" />
              </button>
            </span>
          ))}
        </div>
        <textarea
          ref={input}
          rows={2}
          value={draft.text}
          disabled={disabled}
          aria-label={L('AI への指示', 'Message to AI')}
          placeholder={
            draft.mode === 'edit'
              ? L('変更したいこと、知りたいことを書く。@ でファイルを追加', 'Ask or request a change. @ adds a file')
              : L('知りたいことを書く。@ でファイルを追加', 'Ask a question. @ adds a file')
          }
          onChange={(e) => {
            patch({ text: e.target.value });
            readMention(e.target);
          }}
          onSelect={(e) => mention && readMention(e.currentTarget)}
          onBlur={() => setMention(null)}
          onKeyDown={(e) => {
            // 変換中の Enter で送らない
            if (e.nativeEvent.isComposing || e.keyCode === 229) return;
            if (mention && found.length) {
              if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                e.preventDefault();
                setPick((pick + (e.key === 'ArrowDown' ? 1 : -1) + found.length) % found.length);
                return;
              }
              if (e.key === 'Enter' || e.key === 'Tab') {
                e.preventDefault();
                choose(found[pick].path);
                return;
              }
              if (e.key === 'Escape') {
                e.stopPropagation();
                setMention(null);
                return;
              }
            }
            if (e.key === 'Enter' && !e.shiftKey) {
              e.preventDefault();
              if (!busy) onSend();
            }
          }}
          className="block max-h-56 w-full resize-none bg-transparent px-3 py-2 text-[13px] leading-relaxed text-slate-100 outline-none placeholder:text-slate-500 disabled:opacity-50"
        />
        <div className="flex items-center gap-1 px-2 pb-2">
          <div role="radiogroup" aria-label={L('AI の動き方', 'AI mode')} className="flex rounded-md bg-raise p-0.5 text-[11.5px]">
            {(
              [
                ['edit', L('編集', 'Edit'), L('必要なら変更を提案する', 'Suggests changes when needed')],
                ['ask', L('質問', 'Ask'), L('答えるだけで、変更は提案しない', 'Answers only, never suggests changes')],
              ] as const
            ).map(([id, name, tip]) => (
              <button
                key={id}
                type="button"
                role="radio"
                aria-checked={draft.mode === id}
                title={tip}
                onClick={() => patch({ mode: id })}
                className={`rounded px-2 py-0.5 ${draft.mode === id ? 'bg-line-strong text-slate-50' : 'text-slate-400 hover:text-slate-200'}`}
              >
                {name}
              </button>
            ))}
          </div>
          <button type="button" onClick={onOpenSettings} title={L('モデルを変える', 'Change model')} className="min-w-0 truncate rounded px-2 py-1 text-[11.5px] text-slate-400 hover:bg-hover hover:text-slate-200">
            {model === 'default' ? L('既定のモデル', 'Default model') : model}
          </button>
          {draft.replaceId && (
            <button type="button" onClick={() => chatDraft.set({ ...EMPTY_DRAFT, mode: draft.mode })} className="text-[11.5px] text-amber-300 hover:text-amber-200">
              {L('書き直しをやめる', 'Cancel edit')}
            </button>
          )}
          <span className="flex-1" />
          {busy ? (
            <button type="button" onClick={onStop} className="flex h-7 items-center gap-1.5 rounded-md bg-raise px-2.5 text-xs text-slate-100 hover:bg-hover">
              <Square className="h-2.5 w-2.5 fill-current" />
              {L('停止', 'Stop')} <Kbd>Esc</Kbd>
            </button>
          ) : (
            <button
              type="button"
              disabled={disabled || !draft.text.trim()}
              onClick={onSend}
              aria-label={L('送信', 'Send')}
              title={L('送信 (Enter)', 'Send (Enter)')}
              className="grid h-7 w-7 place-items-center rounded-md bg-indigo-600 text-white hover:bg-indigo-500 disabled:bg-raise disabled:text-slate-500"
            >
              <ArrowUp className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>
    </div>
  );
}
