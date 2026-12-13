import { useMemo, useState } from 'react';
import { AlertCircle, AlertTriangle, ClipboardCopy, Info, Sparkles } from 'lucide-react';
import type { ProseAnalysis, ProseDiagnostic, Severity } from '../types';
import { Badge, Card, EmptyState, SectionTitle, useTx } from '../../spec/ui';

interface Props {
  analysis: ProseAnalysis | null;
  onJumpLine: (line: number) => void;
  onJumpDiag: (d: ProseDiagnostic) => void;
  onOpenDecision: (index: number) => void;
  onOpenMachine: (index: number) => void;
  onCopyAgentReport: () => void;
}

export const FAMILIES: Record<string, [string, string]> = {
  RB01: ['構造', 'Structure'],
  RB02: ['要件', 'Requirements'],
  RB03: ['言語', 'Language'],
  RB04: ['用語', 'Terms'],
  RB05: ['判定表', 'Decision tables'],
  RB06: ['状態機械', 'State machines'],
  RB07: ['数値制約', 'Constraints'],
  RB08: ['シナリオ', 'Scenarios'],
  RB09: ['形式', 'Formal'],
  RB10: ['カバレッジ', 'Coverage'],
};

export function SeverityIcon({ s, className = 'w-3.5 h-3.5' }: { s: Severity; className?: string }) {
  if (s === 'error') return <AlertCircle className={`${className} text-rose-400 shrink-0`} />;
  if (s === 'warning') return <AlertTriangle className={`${className} text-amber-400 shrink-0`} />;
  return <Info className={`${className} text-slate-500 shrink-0`} />;
}

/** 形式化カバレッジのリング */
function CoverageRing({ value, min }: { value: number; min?: number }) {
  const r = 34;
  const c = 2 * Math.PI * r;
  const ok = min == null || value >= min;
  const color = value >= 80 && ok ? '#34d399' : value >= 50 && ok ? '#fbbf24' : '#fb7185';
  return (
    <svg width="92" height="92" viewBox="0 0 92 92" className="shrink-0">
      <circle cx="46" cy="46" r={r} fill="none" stroke="#182033" strokeWidth="9" />
      <circle
        cx="46"
        cy="46"
        r={r}
        fill="none"
        stroke={color}
        strokeWidth="9"
        strokeLinecap="round"
        strokeDasharray={`${(c * value) / 100} ${c}`}
        transform="rotate(-90 46 46)"
        style={{ transition: 'stroke-dasharray 0.5s ease' }}
      />
      {min != null && (
        <line
          x1="46"
          y1="7"
          x2="46"
          y2="16"
          stroke="#cbd5e1"
          strokeWidth="2"
          transform={`rotate(${(min / 100) * 360} 46 46)`}
        />
      )}
      <text x="46" y="50" textAnchor="middle" className="fill-slate-50" style={{ fontSize: 19, fontWeight: 700, fontFamily: 'ui-monospace, Menlo, monospace' }}>
        {value}%
      </text>
    </svg>
  );
}

export function HealthPanel({ analysis, onJumpLine, onJumpDiag, onOpenDecision, onOpenMachine, onCopyAgentReport }: Props) {
  const { tx } = useTx();
  const [sev, setSev] = useState<'all' | Severity>('all');
  const [family, setFamily] = useState<string | null>(null);

  const byFamily = useMemo(() => {
    const m = new Map<string, { e: number; w: number; n: number }>();
    for (const d of analysis?.diagnostics ?? []) {
      const x = m.get(d.family) ?? { e: 0, w: 0, n: 0 };
      if (d.severity === 'error') x.e++;
      else if (d.severity === 'warning') x.w++;
      else x.n++;
      m.set(d.family, x);
    }
    return m;
  }, [analysis]);

  if (!analysis) return <EmptyState title={tx('解析中…', 'Analyzing…')} />;
  const { spec, counts } = analysis;
  const m = spec.metrics;
  const v = m.verification;
  const total = Math.max(1, v.proved + v.checked + v.traced + v.none);
  const ungated = spec.requirements.filter((r) => r.verification === 'none' && (r.strength === 'must' || r.strength === 'must_not'));
  const shown = analysis.diagnostics.filter((d) => (sev === 'all' || d.severity === sev) && (!family || d.family === family));
  const maxFam = Math.max(1, ...[...byFamily.values()].map((x) => x.e + x.w + x.n));

  return (
    <div className="p-3 space-y-3">
      {/* 判定 */}
      <Card className="p-3">
        <div className="flex items-center gap-4">
          <CoverageRing value={m.coverage} min={spec.meta.min_coverage} />
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              {analysis.ok ? <Badge tone="green">PASS</Badge> : <Badge tone="rose">FAIL</Badge>}
              <span className="text-[13px] font-semibold text-slate-100 truncate">{spec.meta.title ?? spec.meta.name}</span>
            </div>
            <div className="text-[11.5px] text-slate-400 mt-1 leading-relaxed">
              {tx('形式化カバレッジ', 'Formalization coverage')}: {tx('規範文', 'normative statements')} {m.normative}{' '}
              {tx('件中', '·')} {v.proved + v.checked + v.traced} {tx('件が決定論的な検査で守られています', 'are backed by a deterministic check')}
              {spec.meta.min_coverage != null && (
                <span className="text-slate-500">
                  {' '}
                  ({tx('下限', 'min')} {spec.meta.min_coverage}%)
                </span>
              )}
            </div>
            <div className="flex items-center gap-3 mt-2 text-[11.5px] font-mono">
              <span className={counts.errors ? 'text-rose-300' : 'text-slate-500'}>✕ {counts.errors}</span>
              <span className={counts.warnings ? 'text-amber-300' : 'text-slate-500'}>⚠ {counts.warnings}</span>
              <span className="text-slate-500">ⓘ {counts.notes}</span>
              {analysis.suppressed > 0 && (
                <span className="text-slate-600">
                  {analysis.suppressed} {tx('件抑制', 'suppressed')}
                </span>
              )}
            </div>
          </div>
        </div>
        {/* 検証レベルの内訳 */}
        <div className="mt-3">
          <div className="flex h-2 rounded-full overflow-hidden bg-[#141b2a]">
            <div className="bg-emerald-400" style={{ width: `${(v.proved / total) * 100}%` }} title={`proved ${v.proved}`} />
            <div className="bg-sky-400" style={{ width: `${(v.checked / total) * 100}%` }} title={`checked ${v.checked}`} />
            <div className="bg-violet-400" style={{ width: `${(v.traced / total) * 100}%` }} title={`traced ${v.traced}`} />
            <div className="bg-rose-400/70" style={{ width: `${(v.none / total) * 100}%` }} title={`none ${v.none}`} />
          </div>
          <div className="flex flex-wrap gap-x-3 gap-y-1 mt-1.5 text-[10.5px] text-slate-400">
            <Legend color="bg-emerald-400" label={tx('証明', 'proved')} n={v.proved} />
            <Legend color="bg-sky-400" label={tx('ゲート検査', 'checked')} n={v.checked} />
            <Legend color="bg-violet-400" label={tx('テスト追跡', 'traced')} n={v.traced} />
            <Legend color="bg-rose-400/70" label={tx('検査なし', 'none')} n={v.none} />
            <span className="ml-auto font-mono text-slate-500">
              {Object.entries(m.by_strength)
                .map(([k, n]) => `${k} ${n}`)
                .join(' · ')}
            </span>
          </div>
        </div>
      </Card>

      {/* 形式モデル */}
      {(spec.decisions.length > 0 || spec.machines.length > 0) && (
        <div>
          <SectionTitle>{tx('証明されたモデル', 'Proved models')}</SectionTitle>
          <div className="space-y-1.5">
            {spec.decisions.map((d, i) => (
              <ModelRow
                key={`d${i}`}
                icon="▦"
                name={d.name}
                status={d.verdict?.status}
                detail={d.verdict?.detail}
                extra={
                  analysis.decisions[i]?.missing_total
                    ? tx(`欠落 ${analysis.decisions[i].missing_total}`, `${analysis.decisions[i].missing_total} missing`)
                    : undefined
                }
                onClick={() => onOpenDecision(i)}
              />
            ))}
            {spec.machines.map((mc, i) => (
              <ModelRow
                key={`m${i}`}
                icon="⟳"
                name={mc.name}
                status={mc.verdict?.status}
                detail={mc.verdict?.detail}
                extra={
                  analysis.machines[i] && analysis.machines[i].unreachable.length + analysis.machines[i].dead_ends.length > 0
                    ? tx(
                        `到達不能 ${analysis.machines[i].unreachable.length} · 行き止まり ${analysis.machines[i].dead_ends.length}`,
                        `${analysis.machines[i].unreachable.length} unreachable · ${analysis.machines[i].dead_ends.length} dead end`,
                      )
                    : undefined
                }
                onClick={() => onOpenMachine(i)}
              />
            ))}
          </div>
        </div>
      )}

      {/* 未ゲートの必須要件 */}
      {ungated.length > 0 && (
        <div>
          <SectionTitle>{tx('検査で守られていない必須要件', 'Mandatory requirements with no check')}</SectionTitle>
          <div className="flex flex-wrap gap-1.5">
            {ungated.map((r) => (
              <button
                key={`${r.id}:${r.line}`}
                onClick={() => onJumpLine(r.line)}
                title={r.text}
                className="px-1.5 py-0.5 rounded border border-rose-500/30 bg-rose-500/8 text-[11px] font-mono text-rose-200 hover:bg-rose-500/15"
              >
                {r.id}
              </button>
            ))}
          </div>
          <p className="text-[10.5px] text-slate-500 mt-1.5 leading-relaxed">
            {tx(
              '`検証:`・判定表・遷移表・`テスト:` のいずれかを付けると、破ったときにゲートで落とせるようになります。',
              'Attach a `Verify:` check, a decision table, a state machine or a `Trace:` so the gate can fail when it is broken.',
            )}
          </p>
        </div>
      )}

      {/* ルール群ごとの内訳 */}
      <div>
        <SectionTitle
          right={
            <button
              onClick={onCopyAgentReport}
              className="inline-flex items-center gap-1 text-[11px] text-indigo-300 hover:text-indigo-200"
              title={tx('コーディングエージェントにそのまま渡せる修正リスト', 'A fix list you can hand to a coding agent')}
            >
              <ClipboardCopy className="w-3.5 h-3.5" /> {tx('エージェント用にコピー', 'Copy for agent')}
            </button>
          }
        >
          {tx('検出結果', 'Findings')}
        </SectionTitle>
        <div className="grid grid-cols-2 gap-x-3 gap-y-1 mb-2">
          {Object.entries(FAMILIES).map(([code, [jaL, enL]]) => {
            const x = byFamily.get(code) ?? { e: 0, w: 0, n: 0 };
            const n = x.e + x.w + x.n;
            const active = family === code;
            return (
              <button
                key={code}
                onClick={() => setFamily(active ? null : code)}
                className={`text-left rounded px-1.5 py-1 ${active ? 'bg-[#172036]' : 'hover:bg-[#121a2a]'} ${n === 0 ? 'opacity-50' : ''}`}
              >
                <div className="flex items-center justify-between text-[10.5px]">
                  <span className="text-slate-300">
                    <span className="font-mono text-slate-500 mr-1">{code}</span>
                    {tx(jaL, enL)}
                  </span>
                  <span className="font-mono text-slate-500">{n}</span>
                </div>
                <div className="flex h-1 mt-1 rounded-full overflow-hidden bg-[#141b2a]">
                  <div className="bg-rose-400" style={{ width: `${(x.e / maxFam) * 100}%` }} />
                  <div className="bg-amber-400" style={{ width: `${(x.w / maxFam) * 100}%` }} />
                  <div className="bg-slate-500" style={{ width: `${(x.n / maxFam) * 100}%` }} />
                </div>
              </button>
            );
          })}
        </div>
        <div className="flex items-center gap-1 mb-1.5">
          {(['all', 'error', 'warning', 'note'] as const).map((s) => (
            <button
              key={s}
              onClick={() => setSev(s)}
              className={`px-2 py-0.5 rounded text-[10.5px] ${sev === s ? 'bg-[#1b2540] text-slate-100' : 'text-slate-500 hover:text-slate-200'}`}
            >
              {s === 'all' ? tx('すべて', 'All') : s === 'error' ? tx('エラー', 'Errors') : s === 'warning' ? tx('警告', 'Warnings') : tx('注記', 'Notes')}
            </button>
          ))}
          {family && (
            <button onClick={() => setFamily(null)} className="ml-auto text-[10.5px] text-indigo-300">
              {family} ✕
            </button>
          )}
        </div>
        {shown.length === 0 ? (
          <div className="px-1 py-3 text-[11.5px] text-emerald-300/80 flex items-center gap-1.5">
            <Sparkles className="w-3.5 h-3.5" /> {tx('該当する検出はありません。', 'Nothing to report.')}
          </div>
        ) : (
          <div className="space-y-0.5">
            {shown.map((d, i) => (
              <button key={i} onClick={() => onJumpDiag(d)} className="w-full text-left px-1.5 py-1 rounded hover:bg-[#111827] flex items-start gap-2">
                <SeverityIcon s={d.severity} className="w-3.5 h-3.5 mt-0.5" />
                <div className="min-w-0">
                  <div className="text-[11.5px] text-slate-100 leading-snug">
                    <span className="font-mono text-slate-500 mr-1.5">{d.code}</span>
                    {d.message}
                  </div>
                  <div className="text-[10.5px] text-slate-500 font-mono">
                    L{d.range.line}
                    {d.requirement ? ` · ${d.requirement}` : ''}
                    {d.title ? ` · ${d.title}` : ''}
                  </div>
                </div>
              </button>
            ))}
          </div>
        )}
      </div>
    </div>
  );
}

function Legend({ color, label, n }: { color: string; label: string; n: number }) {
  return (
    <span className="inline-flex items-center gap-1">
      <span className={`w-2 h-2 rounded-sm ${color}`} />
      {label} <span className="font-mono text-slate-500">{n}</span>
    </span>
  );
}

function ModelRow({
  icon,
  name,
  status,
  detail,
  extra,
  onClick,
}: {
  icon: string;
  name: string;
  status?: string;
  detail?: string;
  extra?: string;
  onClick: () => void;
}) {
  const tone = status === 'proved' ? 'green' : status === 'failed' ? 'rose' : status === 'bounded' ? 'amber' : 'slate';
  return (
    <button onClick={onClick} className="w-full text-left rounded-md border border-[#1c2537] bg-[#0d121c] hover:border-[#2c3a58] px-2.5 py-1.5">
      <div className="flex items-center gap-2">
        <span className="text-amber-300 text-[12px] w-3.5 text-center">{icon}</span>
        <span className="text-[12px] text-slate-100 truncate">{name}</span>
        <span className="flex-1" />
        {extra && <Badge tone="rose">{extra}</Badge>}
        <Badge tone={tone}>{status ?? 'skipped'}</Badge>
      </div>
      {detail && <div className="text-[10.5px] text-slate-500 mt-0.5 pl-5.5 truncate">{detail}</div>}
    </button>
  );
}
