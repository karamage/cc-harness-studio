import { request } from '../api';
import { getCurrentLocale } from '../i18n';
import type { TransactionPlan } from '../types';
import type { RefactorAction, Refactoring, RefactorOptions, RefactorTarget } from './refactor';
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
  loadState: <T>(repoRoot?: string) => request<T | null>(stateUrl(repoRoot)),
  saveState: (state: unknown, repoRoot?: string) =>
    request<null>(stateUrl(repoRoot), { method: 'PUT', body: JSON.stringify(state) }),
};

/** AI の応答を 1 イベントずつ受け取る。`signal` で中断すると、サーバー側の `claude` も止まる。 */
export async function runComposer(
  req: ComposerRequest,
  onEvent: (ev: ComposerEvent) => void,
  signal: AbortSignal,
): Promise<void> {
  const res = await fetch('/api/composer/run', {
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
      const ev = JSON.parse(line) as ComposerEvent;
      if (ev.type === 'done' || ev.type === 'error') finished = true;
      onEvent(ev);
    }
    if (done) break;
  }
  if (!finished) onEvent({ type: 'error', message: 'connection closed' });
}
