import { ListChecks } from 'lucide-react';
import type { ProseAnalysis, Scenario } from '../types';
import { Badge, EmptyState, useTx } from '../../spec/ui';
import { SeverityIcon } from './HealthPanel';

interface Props {
  analysis: ProseAnalysis | null;
  onJumpLine: (line: number) => void;
}

export function ScenariosPanel({ analysis, onJumpLine }: Props) {
  const { tx } = useTx();
  if (!analysis) return <EmptyState title={tx('解析中…', 'Analyzing…')} />;
  const { scenarios, backgrounds } = analysis.spec as typeof analysis.spec & { backgrounds?: Array<{ name?: string; line: number; steps: string[] }> };
  if (scenarios.length === 0) {
    return (
      <EmptyState
        icon={<ListChecks className="w-8 h-8" />}
        title={tx('シナリオがありません', 'No scenarios')}
        body={tx(
          '要件の下に「受け入れ条件: 名前」と「前提 / もし / ならば」を書くか、`### Scenario Outline:` と `Examples:` の表を書くと、rubicon が判定表・状態機械と照合します。',
          'Under a requirement, write `Acceptance: name` with Given / When / Then, or a `### Scenario Outline:` with an `Examples:` table — rubicon checks every example against your tables and machines.',
        )}
      />
    );
  }
  const diags = analysis.diagnostics.filter((d) => d.family === 'RB08');
  const pickles = scenarios.reduce((n, s) => n + (s.outline ? s.examples?.reduce((m, e) => m + e.rows.length, 0) ?? 0 : 1), 0);
  return (
    <div className="p-3 space-y-2.5">
      <div className="text-[11px] text-slate-400">
        {tx(`${scenarios.length} シナリオ · 実行可能なケース ${pickles} 件`, `${scenarios.length} scenarios · ${pickles} executable cases`)}
        {diags.length > 0 && <span className="text-rose-300 ml-2">· {tx(`問題 ${diags.length} 件`, `${diags.length} issue(s)`)}</span>}
      </div>
      {backgrounds?.map((b, i) => (
        <div key={`bg${i}`} className="rounded-lg border border-[#1c2537] bg-[#0d121c] p-2.5">
          <div className="text-[11px] font-semibold text-slate-400 mb-1">{tx('背景', 'Background')}{b.name ? `: ${b.name}` : ''}</div>
          {b.steps.map((s, j) => (
            <div key={j} className="text-[11.5px] text-slate-300">
              {s}
            </div>
          ))}
        </div>
      ))}
      {scenarios.map((s, i) => (
        <ScenarioCard key={i} s={s} a={analysis} onJumpLine={onJumpLine} />
      ))}
    </div>
  );
}

function ScenarioCard({ s, a, onJumpLine }: { s: Scenario; a: ProseAnalysis; onJumpLine: (line: number) => void }) {
  const { tx } = useTx();
  const ja = a.lang === 'ja';
  const lastLine = Math.max(s.line, ...(s.examples ?? []).flatMap((e) => e.rows.map((r) => r.line)));
  const diags = a.diagnostics.filter((d) => d.family === 'RB08' && d.range.line >= s.line && d.range.line <= lastLine + 1);
  const badRows = new Set(diags.map((d) => d.range.line));
  const kw = ja ? { g: '前提', w: 'もし', t: 'ならば', and: 'かつ' } : { g: 'Given', w: 'When', t: 'Then', and: 'And' };
  const steps = (label: string, xs: string[], cls: string) =>
    xs.map((x, i) => (
      <div key={`${label}${i}`} className="text-[11.5px] leading-relaxed">
        <span className={`font-semibold mr-1.5 ${cls}`}>{i === 0 ? label : kw.and}</span>
        <span className="text-slate-200">{highlightPlaceholders(x)}</span>
      </div>
    ));
  return (
    <div className={`rounded-lg border bg-[#0d121c] p-2.5 ${diags.some((d) => d.severity === 'error') ? 'border-rose-500/40' : 'border-[#1c2537]'}`}>
      <div className="flex items-center gap-2 mb-1">
        <button onClick={() => onJumpLine(s.line)} className="text-[12.5px] font-semibold text-slate-100 hover:text-indigo-200 text-left truncate">
          {s.outline ? '❖ ' : '◆ '}
          {s.name ?? tx('（無名のシナリオ）', '(unnamed scenario)')}
        </button>
        <span className="flex-1" />
        {s.requirement && <Badge tone="indigo">{s.requirement}</Badge>}
        {s.rule && <Badge>{s.rule}</Badge>}
      </div>
      {s.tags && s.tags.length > 0 && (
        <div className="flex flex-wrap gap-1 mb-1">
          {s.tags.map((t) => (
            <span key={t} className={`text-[10px] font-mono px-1 rounded ${/negative|invalid|異常/.test(t) ? 'bg-rose-500/12 text-rose-200' : 'bg-[#151c2b] text-cyan-200'}`}>
              {t}
            </span>
          ))}
        </div>
      )}
      {steps(kw.g, s.given, 'text-sky-300')}
      {steps(kw.w, s.when, 'text-violet-300')}
      {steps(kw.t, s.then, 'text-emerald-300')}
      {s.then.length === 0 && <div className="text-[11px] text-rose-300 mt-0.5">{tx('期待結果（ならば）がありません', 'No expected outcome (Then)')}</div>}
      {s.examples?.map((ex, k) => (
        <div key={k} className="mt-2 overflow-x-auto">
          <div className="text-[10.5px] text-slate-500 mb-0.5">
            Examples{ex.name ? `: ${ex.name}` : ''} {ex.tags?.join(' ')}
          </div>
          <table className="text-[11px] font-mono border border-[#1c2537] rounded">
            <thead className="bg-[#0f1522]">
              <tr>
                {ex.headers.map((h) => (
                  <th key={h} className="px-2 py-0.5 text-left text-slate-300 font-semibold">
                    {h}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {ex.rows.map((r) => (
                <tr
                  key={r.line}
                  onClick={() => onJumpLine(r.line)}
                  className={`border-t border-[#151d2c] cursor-pointer ${badRows.has(r.line) ? 'bg-rose-500/12 text-rose-100' : 'text-slate-200 hover:bg-[#101726]'}`}
                >
                  {r.cells.map((c, ci) => (
                    <td key={ci} className="px-2 py-0.5 whitespace-nowrap">
                      {c}
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ))}
      {diags.length > 0 && (
        <div className="mt-2 space-y-0.5">
          {diags.map((d, i) => (
            <button key={i} onClick={() => onJumpLine(d.range.line)} className="w-full text-left flex items-start gap-1.5 text-[11px] hover:bg-[#111827] rounded px-1">
              <SeverityIcon s={d.severity} className="w-3 h-3 mt-0.5" />
              <span className="text-slate-200">
                <span className="font-mono text-slate-500 mr-1">{d.code}</span>
                {d.message}
              </span>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}

/** `<placeholder>` を強調する */
function highlightPlaceholders(s: string) {
  const parts = s.split(/(<[^<>]+>)/g);
  return parts.map((p, i) =>
    /^<[^<>]+>$/.test(p) ? (
      <span key={i} className="text-amber-200 font-mono">
        {p}
      </span>
    ) : (
      <span key={i}>{p}</span>
    ),
  );
}
