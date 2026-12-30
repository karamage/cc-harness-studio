// エディタの状態（タブ・下書き・会話）。画面の切り替えや再スキャンでは消えず、
// サーバー側に保存して次回の起動時にも復元する。

import { useSyncExternalStore } from 'react';
import type { TransactionPlan } from '../types';
import { workbenchApi } from './api';
import type { FileListing, HarnessFile, ProposedEdit, Selection } from './types';

export interface Review {
  /** 比べる元の内容 */
  original: string;
  /** ai: AI の提案を採用・却下する / save: 書き込む前に自分の変更を確認する */
  source: 'ai' | 'save';
  /** AI 以外が作った提案の種類 */
  by?: 'replace' | 'create';
}

export interface Doc {
  path: string;
  /** 編集を始めた時点のディスクの内容。null はまだ無いファイル */
  base: string | null;
  content: string;
  writable: boolean;
  language: string;
  status: 'loading' | 'ready' | 'error';
  error?: string;
  /** 編集中にディスク側が変わったときの新しい内容（null は削除） */
  disk?: { content: string | null };
  review: Review | null;
}

export interface Tab {
  path: string;
  /** 次に開いたファイルで置き換わる仮のタブ */
  preview: boolean;
}

export interface EditCard extends ProposedEdit {
  state: 'pending' | 'applied' | 'rejected' | 'conflict';
}

export interface Message {
  id: string;
  role: 'user' | 'assistant';
  text: string;
  mode?: 'ask' | 'edit';
  /** ユーザーの発言に付けたファイルと選択範囲 */
  files?: string[];
  selection?: Selection | null;
  steps?: { name: string; target: string }[];
  edits?: EditCard[];
  status?: 'running' | 'done' | 'error' | 'stopped';
  error?: string;
  durationMs?: number;
}

export interface Thread {
  id: string;
  title: string;
  messages: Message[];
}

export interface Reveal {
  path: string;
  line: number;
  nonce: number;
}

export interface WorkbenchState {
  repoRoot: string | null;
  listing: FileListing | null;
  listError: string | null;
  docs: Record<string, Doc>;
  tabs: Tab[];
  active: string | null;
  reveal: Reveal | null;
  threads: Thread[];
  threadId: string | null;
  /** 保存済みの状態を読み終えたか */
  hydrated: boolean;
}

interface Persisted {
  version: 1;
  tabs: Tab[];
  active: string | null;
  drafts: { path: string; base: string | null; content: string; review: Review | null }[];
  threads: Thread[];
  threadId: string | null;
}

const EMPTY: WorkbenchState = {
  repoRoot: null,
  listing: null,
  listError: null,
  docs: {},
  tabs: [],
  active: null,
  reveal: null,
  threads: [],
  threadId: null,
  hydrated: false,
};

const MAX_THREADS = 20;

export const isDirty = (d: Doc | undefined): boolean =>
  !!d && d.status === 'ready' && (d.base === null ? d.content !== '' : d.content !== d.base);

export const newId = () => Math.random().toString(36).slice(2, 10) + Date.now().toString(36);

class WorkbenchStore {
  private state: WorkbenchState = EMPTY;
  private listeners = new Set<() => void>();
  private saveTimer: number | undefined;
  private closed: string[] = [];
  private nonce = 0;
  private listGen = 0;

  get = () => this.state;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };

  private set(patch: Partial<WorkbenchState>, persist = true) {
    this.state = { ...this.state, ...patch };
    this.listeners.forEach((l) => l());
    if (persist) this.scheduleSave();
  }

  private setDoc(path: string, patch: Partial<Doc>, persist = true) {
    const cur = this.state.docs[path];
    if (!cur) return;
    const next = { ...cur, ...patch };
    // 比べる元と同じ内容になったら、確認することは残っていない
    if (next.review && next.status === 'ready' && next.review.original === next.content) next.review = null;
    this.set({ docs: { ...this.state.docs, [path]: next } }, persist);
  }

  // ── 保存と復元 ──

  private scheduleSave() {
    if (!this.state.hydrated) return;
    window.clearTimeout(this.saveTimer);
    this.saveTimer = window.setTimeout(() => void this.flush(), 600);
  }

  private snapshot(): Persisted {
    const { docs, tabs, active, threads, threadId } = this.state;
    return {
      version: 1,
      tabs,
      active,
      drafts: Object.values(docs)
        .filter(isDirty)
        .map(({ path, base, content, review }) => ({ path, base, content, review })),
      threads: threads.filter((t) => t.messages.length).slice(0, MAX_THREADS),
      threadId,
    };
  }

  async flush() {
    window.clearTimeout(this.saveTimer);
    const { repoRoot, hydrated } = this.state;
    if (!repoRoot || !hydrated) return;
    await workbenchApi.saveState(this.snapshot(), repoRoot).catch((e) => console.warn('画面の状態を保存できませんでした', e));
  }

  /** 画面を閉じる直前に、待ち時間なしで保存する。 */
  flushOnExit = () => {
    const { repoRoot, hydrated } = this.state;
    if (!repoRoot || !hydrated) return;
    const body = JSON.stringify(this.snapshot());
    // keepalive の送信は 64 KiB までなので、大きいときは通常の送信に任せる
    void fetch(`/api/ui-state?repo_root=${encodeURIComponent(repoRoot)}`, {
      method: 'PUT',
      headers: { 'Content-Type': 'application/json' },
      body,
      keepalive: body.length < 20_000,
    }).catch(() => {});
  };

  /** リポジトリを開く。前のリポジトリの状態は保存してから切り替える。 */
  async open(repoRoot: string) {
    if (this.state.repoRoot === repoRoot) return this.refresh();
    void this.flush();
    this.closed = [];
    this.set({ ...EMPTY, repoRoot }, false);
    const saved = await workbenchApi.loadState<Persisted>(repoRoot).catch(() => null);
    if (this.state.repoRoot !== repoRoot) return;
    if (saved?.version === 1) {
      const docs: Record<string, Doc> = {};
      for (const d of saved.drafts ?? []) {
        docs[d.path] = {
          ...d,
          writable: true,
          language: languageOf(d.path),
          status: 'ready',
        };
      }
      // 復元の完了を待つ間に開かれたタブがあれば残す
      const extra = this.state.tabs.filter((t) => !saved.tabs.some((s) => s.path === t.path));
      this.set(
        {
          docs: { ...this.state.docs, ...docs },
          tabs: [...saved.tabs, ...extra],
          active: this.state.active ?? saved.active,
          threads: (saved.threads ?? []).map(settle),
          threadId: saved.threadId,
        },
        false,
      );
    }
    this.set({ hydrated: true }, false);
    await this.refresh();
    if (this.state.repoRoot !== repoRoot) return;
    for (const t of this.state.tabs) void this.load(t.path);
  }

  // ── ファイル ──

  /** 一覧を取り直し、開いているファイルへディスク側の変更を取り込む。 */
  async refresh() {
    const gen = ++this.listGen;
    const repo = this.state.repoRoot;
    if (!repo) return;
    try {
      const listing = await workbenchApi.list();
      if (gen !== this.listGen || repo !== this.state.repoRoot) return;
      this.set({ listing, listError: null }, false);
    } catch (e) {
      if (gen === this.listGen) this.set({ listError: msg(e) }, false);
    }
    await Promise.all(
      Object.values(this.state.docs)
        .filter((d) => d.status === 'ready')
        .map((d) => this.syncDisk(d.path, repo)),
    );
  }

  private async syncDisk(path: string, repo: string) {
    const view = await workbenchApi.read(path).catch(() => null);
    const cur = this.state.docs[path];
    if (!view || !cur || cur.status !== 'ready' || this.state.repoRoot !== repo) return;
    const disk = view.exists ? view.content : null;
    if (disk === cur.base) {
      if (cur.disk || cur.writable !== view.writable) this.setDoc(path, { disk: undefined, writable: view.writable });
    } else if (cur.content === (disk ?? '')) {
      this.setDoc(path, { base: disk, disk: undefined, review: null });
    } else if (!isDirty(cur)) {
      if (disk === null) this.close(path, true);
      else this.setDoc(path, { base: disk, content: disk, disk: undefined, review: null });
    } else {
      this.setDoc(path, { disk: { content: disk } });
    }
  }

  async load(path: string): Promise<Doc | null> {
    const cur = this.state.docs[path];
    if (cur && cur.status === 'ready') return cur;
    const repo = this.state.repoRoot;
    if (!cur) {
      const doc: Doc = {
        path,
        base: null,
        content: '',
        writable: false,
        language: languageOf(path),
        status: 'loading',
        review: null,
      };
      this.set({ docs: { ...this.state.docs, [path]: doc } }, false);
    }
    try {
      const v = await workbenchApi.read(path);
      if (repo !== this.state.repoRoot || !this.state.docs[path]) return null;
      if (this.state.docs[path].status === 'ready') return this.state.docs[path];
      this.setDoc(
        path,
        {
          base: v.exists ? v.content : null,
          content: v.content,
          writable: v.writable,
          language: v.language === 'text' ? languageOf(path) : v.language,
          status: 'ready',
        },
        false,
      );
    } catch (e) {
      if (repo === this.state.repoRoot) this.setDoc(path, { status: 'error', error: msg(e) }, false);
    }
    return this.state.docs[path] ?? null;
  }

  file(path: string): HarnessFile | undefined {
    return this.state.listing?.files.find((f) => f.path === path);
  }

  // ── タブ ──

  openFile(path: string, opts: { line?: number | null; preview?: boolean } = {}) {
    // シンボリックリンクは実体を開く。リンクのまま保存するとリンクが切れるため
    const target = this.file(path)?.link_to ?? path;
    let tabs = this.state.tabs;
    const i = tabs.findIndex((t) => t.path === target);
    if (i >= 0) {
      if (tabs[i].preview && !opts.preview) tabs = tabs.map((t, k) => (k === i ? { ...t, preview: false } : t));
    } else {
      const tab = { path: target, preview: !!opts.preview };
      const p = opts.preview ? tabs.findIndex((t) => t.preview) : -1;
      if (p >= 0) {
        this.dropDoc(tabs[p].path);
        tabs = tabs.map((t, k) => (k === p ? tab : t));
      } else {
        const at = tabs.findIndex((t) => t.path === this.state.active);
        tabs = [...tabs.slice(0, at + 1), tab, ...tabs.slice(at + 1)];
      }
    }
    this.set({
      tabs,
      active: target,
      reveal: opts.line ? { path: target, line: opts.line, nonce: ++this.nonce } : this.state.reveal,
    });
    void this.load(target);
  }

  pin(path: string) {
    if (!this.state.tabs.some((t) => t.path === path && t.preview)) return;
    this.set({ tabs: this.state.tabs.map((t) => (t.path === path ? { ...t, preview: false } : t)) });
  }

  /** 変更のない文書だけをメモリから外す。下書きはタブを閉じても残す。 */
  private dropDoc(path: string) {
    if (isDirty(this.state.docs[path])) return;
    const { [path]: _, ...docs } = this.state.docs;
    this.set({ docs }, false);
  }

  close(path: string, silent = false) {
    const { tabs, active } = this.state;
    const i = tabs.findIndex((t) => t.path === path);
    if (i < 0) return;
    const next = tabs.filter((t) => t.path !== path);
    if (!silent) this.closed = [...this.closed.filter((p) => p !== path), path].slice(-20);
    this.set({ tabs: next, active: active === path ? (next[Math.min(i, next.length - 1)]?.path ?? null) : active });
    this.dropDoc(path);
  }

  closeOthers(path: string) {
    for (const t of [...this.state.tabs]) if (t.path !== path) this.close(t.path);
  }

  reopenClosed() {
    const path = this.closed.pop();
    if (path) this.openFile(path);
  }

  cycle(step: number) {
    const { tabs, active } = this.state;
    if (tabs.length < 2) return;
    const i = tabs.findIndex((t) => t.path === active);
    this.set({ active: tabs[(i + step + tabs.length) % tabs.length].path });
  }

  moveTab(from: string, before: string) {
    if (from === before) return;
    const tab = this.state.tabs.find((t) => t.path === from);
    if (!tab) return;
    const to = this.state.tabs.findIndex((t) => t.path === before);
    const rest = this.state.tabs.filter((t) => t.path !== from);
    this.set({ tabs: [...rest.slice(0, to), tab, ...rest.slice(to)] });
  }

  // ── 下書きと確認 ──

  setContent(path: string, content: string) {
    const d = this.state.docs[path];
    if (!d || d.content === content) return;
    this.setDoc(path, { content });
    this.pin(path);
  }

  revert(path: string) {
    const d = this.state.docs[path];
    if (!d) return;
    this.setDoc(path, { content: d.base ?? '', review: null });
    if (!this.state.tabs.some((t) => t.path === path)) this.dropDoc(path);
    else if (d.base === null) this.close(path, true);
  }

  review(path: string, review: Review | null) {
    this.setDoc(path, { review });
  }

  /**
   * ハンクを採用すると比較元が動く。提案をすべて採用し終えたら、
   * そのまま適用できるよう、ディスクの内容との差分に切り替える。
   */
  setReviewOriginal(path: string, original: string) {
    const d = this.state.docs[path];
    if (!d?.review || d.review.original === original) return;
    if (d.review.source === 'ai' && original === d.content && isDirty(d)) {
      this.setDoc(path, { review: { original: d.base ?? '', source: 'save' } });
      return;
    }
    this.setDoc(path, { review: { ...d.review, original } });
  }

  /** ディスク側の変更との食い違いを、どちらかに決めて解消する。 */
  resolveDisk(path: string, keep: 'mine' | 'disk') {
    const d = this.state.docs[path];
    if (!d?.disk) return;
    const disk = d.disk.content;
    if (keep === 'mine') {
      // 残した下書きと新しいディスクの内容との差を、そのまま確認できるようにする
      this.setDoc(path, { base: disk, disk: undefined, review: { original: disk ?? '', source: 'save' } });
    } else if (disk === null) {
      this.setDoc(path, { base: null, content: '', disk: undefined, review: null });
      this.close(path, true);
    } else {
      this.setDoc(path, { base: disk, content: disk, disk: undefined, review: null });
    }
  }

  /** 新しい内容を下書きとして開く。画面上の内容が元と違っていれば何もしない。 */
  async propose(path: string, old: string | null, content: string, focus: boolean, force = false, by?: Review['by']): Promise<boolean> {
    const d = await this.load(path);
    if (!d || d.status !== 'ready') return false;
    if (!force && d.content !== (old ?? '')) return false;
    const original = d.review?.source === 'ai' ? d.review.original : d.content;
    this.setDoc(path, { content, review: { original, source: 'ai', by }, writable: true });
    if (focus || !this.state.tabs.some((t) => t.path === path)) {
      const active = this.state.active;
      this.openFile(path);
      if (!focus) this.set({ active });
    }
    return true;
  }

  /** タブを開かずに下書きを置く。画面上の内容が `old` から変わっていれば何もしない。 */
  draft(path: string, old: string, content: string): boolean {
    const d = this.state.docs[path];
    if (d?.status !== 'ready' || d.content !== old) return false;
    this.setDoc(path, { content, writable: true });
    if (!this.state.tabs.some((t) => t.path === path)) this.dropDoc(path);
    return true;
  }

  dirtyPaths(): string[] {
    return Object.values(this.state.docs)
      .filter(isDirty)
      .map((d) => d.path)
      .sort();
  }

  async planFor(paths: string[], title: string): Promise<TransactionPlan> {
    const { docs, repoRoot } = this.state;
    const writes = paths
      .map((p) => docs[p])
      .filter(isDirty)
      .map((d) => ({ path: d.path, content: d.content, base: d.base }));
    return workbenchApi.plan({ repo_root: repoRoot ?? '', title, writes });
  }

  /** 適用が終わった変更を、開いている文書の基準に反映する。 */
  applied(plan: TransactionPlan, paths: string[]) {
    for (const c of plan.changes) {
      if (!paths.includes(c.rel_path)) continue;
      const d = this.state.docs[c.rel_path];
      if (c.operation === 'delete') {
        if (d) this.setDoc(c.rel_path, { base: null, content: '', review: null });
        this.close(c.rel_path, true);
        this.dropDoc(c.rel_path);
      } else if (d?.status === 'ready') {
        // 適用前の内容から始めた下書きだけ基準を進める。それ以外は食い違いとして知らせる
        if (d.base !== c.old_content) continue;
        const clean = !isDirty(d);
        const content = clean ? c.new_content : d.content;
        this.setDoc(c.rel_path, {
          base: c.new_content,
          content,
          review: content === c.new_content ? null : d.review,
        });
      }
    }
  }

  // ── 会話 ──

  thread(): Thread | null {
    return this.state.threads.find((t) => t.id === this.state.threadId) ?? null;
  }

  newThread(): string {
    const id = newId();
    this.set({
      threads: [{ id, title: '', messages: [] }, ...this.state.threads.filter((t) => t.messages.length)],
      threadId: id,
    });
    return id;
  }

  selectThread(id: string) {
    this.set({ threadId: id });
  }

  deleteThread(id: string) {
    const threads = this.state.threads.filter((t) => t.id !== id);
    this.set({ threads, threadId: this.state.threadId === id ? (threads[0]?.id ?? null) : this.state.threadId });
  }

  addMessages(threadId: string, messages: Message[]) {
    this.patchThread(threadId, (t) => ({
      ...t,
      title: t.title || messages[0].text.split('\n')[0].slice(0, 60),
      messages: [...t.messages, ...messages],
    }));
  }

  patchMessage(threadId: string, id: string, fn: (m: Message) => Message) {
    this.patchThread(threadId, (t) => ({ ...t, messages: t.messages.map((m) => (m.id === id ? fn(m) : m)) }));
  }

  /** やり直し用に、指定した発言以降を取り除く。 */
  truncateThread(threadId: string, messageId: string) {
    this.patchThread(threadId, (t) => {
      const i = t.messages.findIndex((m) => m.id === messageId);
      return i < 0 ? t : { ...t, messages: t.messages.slice(0, i) };
    });
  }

  private patchThread(id: string, fn: (t: Thread) => Thread) {
    this.set({ threads: this.state.threads.map((t) => (t.id === id ? fn(t) : t)) });
  }
}

/** 実行中のまま保存された応答は、復元時に中断として扱う。 */
function settle(t: Thread): Thread {
  return {
    ...t,
    messages: t.messages.map((m) => (m.status === 'running' ? { ...m, status: 'stopped' as const } : m)),
  };
}

const msg = (e: unknown) => (e instanceof Error ? e.message : String(e));

export function languageOf(path: string): string {
  const p = path.toLowerCase();
  if (/\.jsonc?$/.test(p)) return 'json';
  if (/\.ya?ml$/.test(p)) return 'yaml';
  if (/\.(sh|bash|zsh)$/.test(p)) return 'shell';
  if (p.endsWith('.py')) return 'python';
  if (p.endsWith('.toml')) return 'toml';
  if (/\.(md|mdc|markdown|feature)$/.test(p)) return 'markdown';
  return 'text';
}

export const workbench = new WorkbenchStore();

export function useWorkbench<T>(select: (s: WorkbenchState) => T): T {
  return useSyncExternalStore(workbench.subscribe, () => select(workbench.get()));
}
