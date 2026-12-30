import { request } from '../api';
import { getCurrentLocale } from '../i18n';
import type { TransactionPlan } from '../types';
import type { RefactorAction, Refactoring, RefactorOptions, RefactorTarget } from './refactor';
import type { TestEdit, TrialEvent, TrialJob, TriggerReport } from './skillLab';
import type { ComposerEvent, ComposerRequest, FileListing, FileView, FileWrite, SearchHit } from './types';

const post = <T>(url: string, body: unknown) => request<T>(url, { method: 'POST', body: JSON.stringify(body) });
const stateUrl = (repoRoot?: string) =>
  repoRoot ? `/api/ui-state?repo_root=${encodeURIComponent(repoRoot)}` : '/api/ui-state';

export const workbenchApi = {
  list: () => request<FileListing>('/api/files'),
  read: (path: string) => post<FileView>('/api/files/read', { path }),
  search: (query: string, regex: boolean, case_sensitive: boolean) =>
    post<{ hits: SearchHit[]; truncated: boolean }>('/api/files/search', { query, regex, case_sensitive }),
  plan: (payload: {
    repo_root: string;
    title: string;
    description?: string;
    writes?: FileWrite[];
    deletes?: string[];
  }) => post<TransactionPlan>('/api/files/plan', payload),
  refactorOptions: (repo_root: string, target: RefactorTarget) => post<RefactorOptions>('/api/refactor/options', { repo_root, target }),
  /** 変更案を作るだけで、書き込まない */
  refactor: (repo_root: string, target: RefactorTarget, action: RefactorAction) =>
    post<Refactoring>('/api/refactor/plan', { repo_root, target, action }),
  /** 下書きを当てた内容で候補を調べるだけで、モデルは呼ばず、書き込みもしない */
  skillLab: (repo_root: string, skill: string | null, plan: TransactionPlan | null) => post<TriggerReport>('/api/skill-lab/report', { repo_root, skill, plan }),
  editSkillTests: (content: string, skill: string, edit: TestEdit) => post<string>('/api/skill-lab/edit', { content, skill, edit }),
  loadState: <T>(repoRoot?: string) => request<T | null>(stateUrl(repoRoot)),
  saveState: (state: unknown, repoRoot?: string) =>
    request<null>(stateUrl(repoRoot), { method: 'PUT', body: JSON.stringify(state) }),
};

/** AI の応答を 1 イベントずつ受け取る。`signal` で中断すると、サーバー側の `claude` も止まる。 */
export const runComposer = (req: ComposerRequest, onEvent: (ev: ComposerEvent) => void, signal: AbortSignal) =>
  streamEvents<ComposerEvent>('/api/composer/run', req, onEvent, signal);

/** Skill の選択をモデルで評価し、結果を 1 回ずつ受け取る。 */
export const runSkillTrials = (
  req: { repo_root: string; skill: string; plan: TransactionPlan | null; model: string; jobs: TrialJob[] },
  onEvent: (ev: TrialEvent) => void,
  signal: AbortSignal,
) => streamEvents<TrialEvent>('/api/skill-lab/run', req, onEvent, signal);

/** 1 行 1 JSON の応答を読む。`done` か `error` が届かずに切れたら、`error` を補う。 */
async function streamEvents<E extends { type: string }>(
  url: string,
  req: unknown,
  onEvent: (ev: E | { type: 'error'; message: string }) => void,
  signal: AbortSignal,
): Promise<void> {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json', 'Accept-Language': getCurrentLocale() },
    body: JSON.stringify(req),
    signal,
  });
  if (!res.ok || !res.body) {
    const data = await res.json().catch(() => ({}));
    throw new Error(data.error || `HTTP ${res.status}`);
  }
  const reader = res.body.getReader();
  const decoder = new TextDecoder();
  let buf = '';
  let finished = false;
  for (;;) {
    const { done, value } = await reader.read();
    buf += decoder.decode(value, { stream: !done });
    const lines = buf.split('\n');
    buf = lines.pop() ?? '';
    for (const line of lines) {
      if (!line) continue;
      const ev = JSON.parse(line) as E;
      if (ev.type === 'done' || ev.type === 'error') finished = true;
      onEvent(ev);
    }
    if (done) break;
  }
  if (!finished) onEvent({ type: 'error', message: 'connection closed' });
}
