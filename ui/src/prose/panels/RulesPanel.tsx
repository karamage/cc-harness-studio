import { useEffect, useMemo, useState } from 'react';
import { BookOpen, Search } from 'lucide-react';
import { proseApi } from '../api';
import type { ProseAnalysis, RuleInfo } from '../types';
import { Badge, useTx } from '../../spec/ui';
import { FAMILIES } from './HealthPanel';

interface Props {
  analysis: ProseAnalysis | null;
  focusRule: string | null;
  onFocusRule: (code: string | null) => void;
  onJumpLine: (line: number) => void;
}

export function RulesPanel({ analysis, focusRule, onFocusRule, onJumpLine }: Props) {
  const { tx, locale } = useTx();
  const ja = locale !== 'en';
  const [rules, setRules] = useState<RuleInfo[]>([]);
  const [q, setQ] = useState('');
  const [onlyHits, setOnlyHits] = useState(false);

  useEffect(() => {
    void proseApi.rules().then(setRules).catch(() => {});
  }, []);

  const hits = useMemo(() => {
    const m = new Map<string, number[]>();
    for (const d of analysis?.diagnostics ?? []) m.set(d.code, [...(m.get(d.code) ?? []), d.range.line]);
    return m;
  }, [analysis]);

  const ql = q.trim().toLowerCase();
  const shown = rules.filter(
    (r) =>
      (!onlyHits || hits.has(r.code)) &&
      (!ql || `${r.code} ${r.title_en} ${r.title_ja} ${r.why_en} ${r.why_ja}`.toLowerCase().includes(ql)),
  );
  const sel = rules.find((r) => r.code === focusRule);

  return (
    <div className="h-full flex flex-col min-h-0">
      <div className="px-3 py-2 border-b border-[#161d2b] flex items-center gap-2">
        <div className="flex-1 relative">
          <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2 top-1.5" />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder={tx(`${rules.length} ルールを検索`, `Search ${rules.length} rules`)}
            className="w-full bg-[#0a0e16] border border-[#232e46] rounded-md pl-7 pr-2 py-1 text-[11.5px] text-slate-100 outline-none focus:border-indigo-500"
          />
        </div>
        <label className="text-[11px] text-slate-400 inline-flex items-center gap-1 whitespace-nowrap">
          <input type="checkbox" checked={onlyHits} onChange={(e) => setOnlyHits(e.target.checked)} className="accent-indigo-500" />
          {tx('検出のみ', 'Hits only')}
        </label>
      </div>
      {sel && (
        <div className="px-3 py-3 border-b border-[#161d2b] bg-[#0c111b]">
          <div className="flex items-center gap-2">
            <BookOpen className="w-4 h-4 text-indigo-300" />
            <span className="font-mono text-[12px] text-slate-400">{sel.code}</span>
            <span className="text-[13px] font-semibold text-slate-100">{ja ? sel.title_ja : sel.title_en}</span>
            <Badge tone={sel.severity === 'error' ? 'rose' : sel.severity === 'warning' ? 'amber' : 'slate'}>{sel.severity}</Badge>
            <button onClick={() => onFocusRule(null)} className="ml-auto text-[11px] text-slate-500 hover:text-slate-200">
              ✕
            </button>
          </div>
          <p className="text-[11.5px] text-slate-300 mt-1.5 leading-relaxed">{ja ? sel.why_ja : sel.why_en}</p>
          {(sel.bad || sel.good) && (
            <div className="grid grid-cols-1 gap-1.5 mt-2">
              {sel.bad && (
                <div>
                  <div className="text-[10px] uppercase tracking-wider text-rose-300/80 font-semibold">{tx('検出される例', 'Flagged')}</div>
                  <pre className="mt-0.5 text-[11px] font-mono text-rose-100/90 bg-rose-500/8 border border-rose-500/20 rounded px-2 py-1 whitespace-pre-wrap">{sel.bad}</pre>
                </div>
              )}
              {sel.good && (
                <div>
                  <div className="text-[10px] uppercase tracking-wider text-emerald-300/80 font-semibold">{tx('直し方', 'Instead')}</div>
                  <pre className="mt-0.5 text-[11px] font-mono text-emerald-100/90 bg-emerald-500/8 border border-emerald-500/20 rounded px-2 py-1 whitespace-pre-wrap">{sel.good}</pre>
                </div>
              )}
            </div>
          )}
          {hits.get(sel.code) && (
            <div className="mt-2 flex flex-wrap gap-1">
              {hits.get(sel.code)!.map((l, i) => (
                <button key={i} onClick={() => onJumpLine(l)} className="text-[10.5px] font-mono text-indigo-300 hover:underline">
                  L{l}
                </button>
              ))}
            </div>
          )}
          <div className="text-[10.5px] text-slate-500 mt-2">
            {tx('この行だけ無視:', 'Silence one line:')} <code className="text-slate-300">{`<!-- rubicon-disable-next-line ${sel.code} -->`}</code>
            <br />
            {tx('ファイル全体で無視: front matter に', 'For the whole file, in the front matter:')} <code className="text-slate-300">{`disable: [${sel.code}]`}</code>
          </div>
        </div>
      )}
      <div className="flex-1 min-h-0 overflow-auto py-1">
        {Object.entries(FAMILIES).map(([fam, [jaL, enL]]) => {
          const xs = shown.filter((r) => r.code.startsWith(fam));
          if (xs.length === 0) return null;
          return (
            <div key={fam} className="mb-1">
              <div className="px-3 pt-2 pb-0.5 text-[10px] uppercase tracking-wider text-slate-500 font-semibold">
                {fam} · {ja ? jaL : enL}
              </div>
              {xs.map((r) => {
                const n = hits.get(r.code)?.length ?? 0;
                return (
                  <button
                    key={r.code}
                    onClick={() => onFocusRule(r.code)}
                    className={`w-full text-left px-3 py-1 flex items-center gap-2 hover:bg-[#111827] ${focusRule === r.code ? 'bg-[#141d30]' : ''}`}
                  >
                    <span className={`w-1.5 h-1.5 rounded-full shrink-0 ${r.severity === 'error' ? 'bg-rose-400' : r.severity === 'warning' ? 'bg-amber-400' : 'bg-slate-500'}`} />
                    <span className="font-mono text-[11px] text-slate-500">{r.code}</span>
                    <span className="text-[11.5px] text-slate-200 truncate">{ja ? r.title_ja : r.title_en}</span>
                    {n > 0 && <span className="ml-auto text-[10.5px] font-mono px-1.5 rounded bg-[#1b2438] text-slate-200">{n}</span>}
                  </button>
                );
              })}
            </div>
          );
        })}
      </div>
    </div>
  );
}
