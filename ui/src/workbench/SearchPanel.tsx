import { useEffect, useMemo, useRef, useState } from 'react';
import { CaseSensitive, Loader2, Regex, Replace, Search } from 'lucide-react';
import { useL } from '../i18n/useL';
import { useActions } from './actions';
import { workbenchApi } from './api';
import { useWorkbench, workbench } from './store';
import type { SearchHit } from './types';
import { Highlight, IconButton } from './ui';

export function SearchPanel({ focusNonce }: { focusNonce: number }) {
  const L = useL();
  const actions = useActions();
  const listing = useWorkbench((s) => s.listing);
  const [query, setQuery] = useState('');
  const [replace, setReplace] = useState('');
  const [regex, setRegex] = useState(false);
  const [cs, setCs] = useState(false);
  const [result, setResult] = useState<{ hits: SearchHit[]; truncated: boolean } | null>(null);
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);
  const input = useRef<HTMLInputElement>(null);

  useEffect(() => {
    input.current?.focus();
    input.current?.select();
  }, [focusNonce]);

  useEffect(() => {
    if (!query) {
      setResult(null);
      setError('');
      return;
    }
    let live = true;
    const timer = window.setTimeout(async () => {
      setBusy(true);
      try {
        const r = await workbenchApi.search(query, regex, cs);
        if (live) {
          setResult(r);
          setError('');
        }
      } catch (e) {
        if (live) setError(e instanceof Error ? e.message : String(e));
      } finally {
        if (live) setBusy(false);
      }
    }, 160);
    return () => {
      live = false;
      window.clearTimeout(timer);
      setBusy(false);
    };
  }, [query, regex, cs, listing]);

  const groups = useMemo(() => {
    const m = new Map<string, SearchHit[]>();
    for (const h of result?.hits ?? []) m.set(h.path, [...(m.get(h.path) ?? []), h]);
    return [...m];
  }, [result]);
  const total = result?.hits.reduce((n, h) => n + h.ranges.length, 0) ?? 0;

  /** 一致した箇所を置き換えた下書きを作る。書き込みは変更の確認後に行う。 */
  const replaceAll = async () => {
    let done = 0;
    let skipped = 0;
    for (const [path, hits] of groups) {
      const doc = await workbench.load(path);
      if (!doc?.writable) {
        skipped++;
        continue;
      }
      const lines = doc.content.split('\n');
      const stale = hits.some((h) => (lines[h.line - 1] ?? '').replace(/\r$/, '') !== h.text);
      if (stale) {
        skipped++;
        continue;
      }
      for (const h of hits) {
        let line = lines[h.line - 1];
        for (const [a, b] of [...h.ranges].reverse()) line = line.slice(0, a) + replace + line.slice(b);
        lines[h.line - 1] = line;
      }
      if (await workbench.propose(path, doc.content, lines.join('\n'), done === 0, false, 'replace')) done++;
      else skipped++;
    }
    if (skipped) {
      actions.notify('err', L(`${skipped} 件は読み取り専用か編集中のため、置換していません`, `${skipped} files were skipped (read-only or being edited)`));
    }
  };

  const field = 'flex h-7 items-center gap-1 rounded-md border border-line bg-base pl-2 focus-within:border-indigo-400/60';
  return (
    <div className="flex h-full flex-col">
      <div className="space-y-1.5 px-2 pb-2">
        <div className={field}>
          {busy ? <Loader2 className="h-3 w-3 shrink-0 animate-spin text-slate-400" /> : <Search className="h-3 w-3 shrink-0 text-slate-500" />}
          <input
            ref={input}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={L('ハーネス全体を検索', 'Search the harness')}
            aria-label={L('ハーネス全体を検索', 'Search the harness')}
            className="min-w-0 flex-1 bg-transparent text-xs text-slate-100 outline-none placeholder:text-slate-500"
          />
          <IconButton title={L('大文字と小文字を区別', 'Match case')} active={cs} onClick={() => setCs(!cs)} className="!h-6 !w-6">
            <CaseSensitive className="h-3.5 w-3.5" />
          </IconButton>
          <IconButton title={L('正規表現', 'Regular expression')} active={regex} onClick={() => setRegex(!regex)} className="!h-6 !w-6">
            <Regex className="h-3 w-3" />
          </IconButton>
        </div>
        <div className={field}>
          <Replace className="h-3 w-3 shrink-0 text-slate-500" />
          <input
            value={replace}
            onChange={(e) => setReplace(e.target.value)}
            placeholder={L('置換後の文字列', 'Replace with')}
            aria-label={L('置換後の文字列', 'Replace with')}
            className="min-w-0 flex-1 bg-transparent text-xs text-slate-100 outline-none placeholder:text-slate-500"
          />
          <button
            type="button"
            disabled={!groups.length || result?.truncated}
            onClick={() => void replaceAll()}
            className="h-full rounded-r-md px-2 text-[11px] text-indigo-300 hover:bg-hover disabled:text-slate-600"
          >
            {L('置換案を作る', 'Preview')}
          </button>
        </div>
        <div className="px-1 text-[11px] text-slate-400" aria-live="polite">
          {error ? (
            <span className="text-rose-300">{error}</span>
          ) : result ? (
            total ? (
              L(`${groups.length} ファイルに ${total} 件`, `${total} results in ${groups.length} files`) +
              (result.truncated ? L('（多すぎるため一部だけ表示）', ' (showing part of the results)') : '')
            ) : (
              L('見つかりません', 'No results')
            )
          ) : null}
        </div>
      </div>
      <div className="min-h-0 flex-1 overflow-y-auto pb-4">
        {groups.map(([path, hits]) => (
          <div key={path} className="mb-1.5">
            <div className="flex items-center gap-2 px-3 py-1 text-[12px]">
              <span className="truncate font-medium text-slate-200">{path.slice(path.lastIndexOf('/') + 1)}</span>
              <span className="min-w-0 flex-1 truncate text-[11px] text-slate-500">{path.slice(0, Math.max(0, path.lastIndexOf('/')))}</span>
              <span className="text-[10.5px] tabular-nums text-slate-500">{hits.length}</span>
            </div>
            {hits.map((h) => {
              // 長い行は、最初の一致が見える位置から表示する
              const cut = Math.max(0, h.ranges[0][0] - 10);
              const at = h.ranges.flatMap(([a, b]) => Array.from({ length: b - a }, (_, i) => a + i - cut));
              return (
                <button
                  key={h.line}
                  type="button"
                  onClick={() => workbench.openFile(h.path, { line: h.line, preview: true })}
                  className="flex w-full gap-2 py-0.5 pl-5 pr-2 text-left font-mono text-[11.5px] text-slate-400 hover:bg-hover hover:text-slate-200"
                >
                  <span className="w-7 shrink-0 text-right tabular-nums text-slate-600">{h.line}</span>
                  <span className="truncate">
                    {cut > 0 && '…'}
                    <Highlight text={h.text.slice(cut, cut + 160)} at={at} />
                  </span>
                </button>
              );
            })}
          </div>
        ))}
      </div>
    </div>
  );
}
