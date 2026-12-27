// AI との会話の実行。パネルを閉じても、別の画面へ移っても続くよう、画面の部品の外で動かす。

import { runComposer, workbenchApi } from './api';
import { type EditCard, isDirty, type Message, newId, type Thread, workbench } from './store';
import { createSignal } from './signal';
import type { Selection } from './types';

const running = new Map<string, AbortController>();

/** 入力途中の内容。パネルを閉じても消さない。 */
export interface ChatDraft {
  text: string;
  files: string[];
  selection: Selection | null;
  mode: 'ask' | 'edit';
  /** 送り直す元の発言 */
  replaceId: string | null;
}
export const EMPTY_DRAFT: ChatDraft = { text: '', files: [], selection: null, mode: 'edit', replaceId: null };
export const chatDraft = createSignal<ChatDraft>(EMPTY_DRAFT);

/** 過去の応答に付いていた提案が、その後どうなったかを次の質問に引き継ぐ。 */
function historyText(m: Message): string {
  if (!m.edits?.length) return m.text;
  const list = m.edits.map((e) => `- ${e.path}: ${e.error ? 'failed' : e.state}`).join('\n');
  return `${m.text}\n\n[edits proposed in this turn]\n${list}`;
}

async function currentContent(path: string): Promise<string | null> {
  const d = workbench.get().docs[path];
  if (d?.status === 'ready') return d.content;
  const v = await workbenchApi.read(path).catch(() => null);
  return v?.exists ? v.content : null;
}

export function stopChat(threadId: string) {
  running.get(threadId)?.abort();
}

export async function sendChat(req: {
  text: string;
  mode: 'ask' | 'edit';
  files: string[];
  selection: Selection | null;
  replaceId?: string | null;
}): Promise<void> {
  const repo = workbench.get().repoRoot;
  let threadId = workbench.get().threadId;
  // 実行中の会話には割り込まず、新しい会話で始める
  if (!threadId || !workbench.thread() || running.has(threadId)) threadId = workbench.newThread();
  const id = threadId;
  if (req.replaceId) workbench.truncateThread(id, req.replaceId);
  const thread = workbench.get().threads.find((t) => t.id === id) as Thread;
  const history = thread.messages
    .filter((m) => m.text || m.edits?.length)
    .map((m) => ({ role: m.role, text: historyText(m) }));

  const answer: Message = { id: newId(), role: 'assistant', text: '', status: 'running', mode: req.mode, steps: [] };
  workbench.addMessages(id, [
    { id: newId(), role: 'user', text: req.text, mode: req.mode, files: req.files, selection: req.selection },
    answer,
  ]);
  const patch = (fn: (m: Message) => Message) => {
    if (workbench.get().repoRoot === repo) workbench.patchMessage(id, answer.id, fn);
  };

  const ac = new AbortController();
  running.set(id, ac);
  // 1 文字ずつ描き直さないよう、届いた文章を短い間隔でまとめる
  let pending = '';
  let timer: number | undefined;
  const flush = () => {
    window.clearTimeout(timer);
    timer = undefined;
    if (!pending) return;
    const text = pending;
    pending = '';
    patch((m) => ({ ...m, text: m.text + text }));
  };

  try {
    // 未保存の下書きは AI からは読めないため、添付していなくても渡す
    const drafts = Object.values(workbench.get().docs).filter(isDirty).map((d) => d.path);
    const paths = [...new Set([...req.files, ...drafts])];
    const files = (await Promise.all(paths.map(async (path) => ({ path, content: await currentContent(path) })))).filter(
      (f): f is { path: string; content: string } => f.content !== null,
    );
    await runComposer(
      { mode: req.mode, prompt: req.text, history, files, selection: req.selection },
      (ev) => {
        if (ev.type === 'text') {
          pending += ev.text;
          timer ??= window.setTimeout(flush, 50);
          return;
        }
        flush();
        if (ev.type === 'tool') patch((m) => ({ ...m, steps: [...(m.steps ?? []), { name: ev.name, target: ev.target }] }));
        else if (ev.type === 'editing') patch((m) => ({ ...m, steps: [...(m.steps ?? []), { name: 'Edit', target: ev.path }] }));
        else if (ev.type === 'edits' && workbench.get().repoRoot === repo) void receiveEdits(ev.edits.map((e) => ({ ...e, state: 'pending' as const })), patch);
        else if (ev.type === 'done') patch((m) => ({ ...m, status: 'done', durationMs: ev.duration_ms }));
        else if (ev.type === 'error') patch((m) => ({ ...m, status: 'error', error: ev.message }));
      },
      ac.signal,
    );
  } catch (e) {
    flush();
    patch((m) =>
      ac.signal.aborted ? { ...m, status: 'stopped' } : { ...m, status: 'error', error: e instanceof Error ? e.message : String(e) },
    );
  } finally {
    flush();
    running.delete(id);
  }
}

/** 提案を下書きとして各ファイルへ入れる。ディスクには書かない。 */
async function receiveEdits(edits: EditCard[], patch: (fn: (m: Message) => Message) => void) {
  let first = true;
  const cards: EditCard[] = [];
  for (const e of edits) {
    // 構文エラーのある内容も、直せるように下書きとして開く。組み立てられなかったものは開かない
    const usable = e.new_content !== (e.old_content ?? '');
    const ok = usable && (!e.error || !!e.new_content) && (await workbench.propose(e.path, e.old_content, e.new_content, first));
    if (ok) first = false;
    cards.push({ ...e, state: ok || e.error ? 'pending' : 'conflict' });
  }
  patch((m) => ({ ...m, edits: cards }));
}
