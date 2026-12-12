import { CheckCircle2, CircleDashed, GitFork, Sigma, Table2, XCircle, Timer, ShieldCheck } from 'lucide-react';
import type { SpecAnalysis, ProofView, MachineProof, SpecRange } from '../types';
import { Badge, Card, EmptyState, SectionTitle, Stat, useTx } from '../ui';

interface Props {
  analysis: SpecAnalysis | null;
  /** 現在の解析がエラーのとき、最後に成功した証明を薄く表示する */
  lastProof: ProofView | null;
  onJump: (r: SpecRange) => void;
  onOpenMachine: (name: string) => void;
  onOpenTable: (name: string) => void;
}

export function ProofPanel({ analysis, lastProof, onJump, onOpenMachine, onOpenTable }: Props) {
  const { tx } = useTx();
  if (!analysis) return <EmptyState title={tx('解析中…', 'Analyzing…')} />;
  const proof = analysis.proof ?? lastProof;
  const stale = !analysis.proof && !!lastProof;
  const errors = analysis.diagnostics.filter((d) => d.severity === 'error');

  return (
    <div className="p-3 space-y-4">
      {/* 検証ステータスのヒーロー */}
      <Card className={`p-3 ${analysis.ok ? 'border-emerald-500/30' : 'border-rose-500/35'}`}>
        <div className="flex items-start gap-3">
          {analysis.ok ? (
            <ShieldCheck className="w-8 h-8 text-emerald-400 shrink-0" />
          ) : (
            <XCircle className="w-8 h-8 text-rose-400 shrink-0" />
          )}
          <div className="min-w-0 flex-1">
            <div className={`text-sm font-semibold ${analysis.ok ? 'text-emerald-200' : 'text-rose-200'}`}>
              {analysis.ok
                ? tx('仕様は形式的に検証されました', 'Specification formally verified')
                : tx(`検証失敗 — エラー ${errors.length} 件`, `Verification failed — ${errors.length} error(s)`)}
            </div>
            <div className="text-[11.5px] text-slate-400 mt-0.5 leading-relaxed">
              {proof ? proof.summary : tx('エラーを解消すると証明証明書が生成されます。', 'Fix the errors to produce a proof certificate.')}
            </div>
            {!analysis.ok && errors[0] && (
              <button
                onClick={() => onJump(errors[0].range)}
                className="mt-2 text-left w-full rounded-md bg-rose-500/8 border border-rose-500/25 px-2 py-1.5 hover:bg-rose-500/12"
              >
                <div className="text-[11px] font-mono text-rose-300">
                  {errors[0].code} · L{errors[0].range.line}
                </div>
                <div className="text-[11.5px] text-rose-100">{errors[0].message}</div>
                {errors[0].notes?.map((n) => (
                  <div key={n} className="text-[11px] font-mono text-rose-200/80 mt-0.5">
                    {n}
                  </div>
                ))}
              </button>
            )}
          </div>
        </div>
        {proof && (
          <div className="grid grid-cols-4 gap-2 mt-3 pt-3 border-t border-[#1a2232]">
            <Stat label={tx('型', 'Types')} value={proof.types_checked} />
            <Stat label={tx('決定表', 'Tables')} value={proof.decisions.length} />
            <Stat label={tx('状態機械', 'Machines')} value={proof.machines.length} />
            <Stat
              label={tx('検証時間', 'Proof time')}
              value={`${(proof.duration_us / 1000).toFixed(1)}ms`}
              tone="text-cyan-300"
            />
          </div>
        )}
      </Card>

      {stale && (
        <div className="text-[11px] text-amber-300/90 bg-amber-500/8 border border-amber-500/25 rounded-md px-2.5 py-1.5">
          {tx('最後に検証に成功した時点の証明を表示しています。', 'Showing the last successfully verified proof.')}
        </div>
      )}

      {proof && proof.machines.length > 0 && (
        <section className={stale ? 'opacity-60' : ''}>
          <SectionTitle>
            <span className="inline-flex items-center gap-1.5">
              <GitFork className="w-3.5 h-3.5" /> {tx('状態機械', 'State machines')}
            </span>
          </SectionTitle>
          <div className="space-y-2">
            {proof.machines.map((m) => (
              <MachineCard key={m.name} m={m} onJump={onJump} onOpen={() => onOpenMachine(m.name)} />
            ))}
          </div>
        </section>
      )}

      {proof && proof.decisions.length > 0 && (
        <section className={stale ? 'opacity-60' : ''}>
          <SectionTitle>
            <span className="inline-flex items-center gap-1.5">
              <Table2 className="w-3.5 h-3.5" /> {tx('決定表', 'Decision tables')}
            </span>
          </SectionTitle>
          <div className="space-y-2">
            {proof.decisions.map((d) => (
              <Card key={d.name} className="p-2.5">
                <div className="flex items-center gap-2">
                  <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
                  <button
                    onClick={() => onJump(d.range)}
                    className="font-mono text-[12.5px] text-amber-200 hover:underline truncate"
                  >
                    {d.name}({d.params.map(([n, t]) => `${n}: ${t}`).join(', ')}) → {d.ret_ty}
                  </button>
                  <div className="flex-1" />
                  <button
                    onClick={() => onOpenTable(d.name)}
                    className="shrink-0 whitespace-nowrap text-[11px] px-2 py-0.5 rounded bg-[#172036] hover:bg-[#1e2944] text-indigo-200 border border-[#283657]"
                  >
                    {tx('グリッドで編集', 'Edit as grid')}
                  </button>
                </div>
                <div className="flex flex-wrap gap-1.5 mt-2">
                  <Badge tone="green">{tx('網羅的', 'complete')}</Badge>
                  <Badge tone="green">{d.policy === 'first_match' ? 'first_match' : tx('無矛盾', 'consistent')}</Badge>
                  <Badge tone="green">{tx('死に行なし', 'no dead rows')}</Badge>
                  <Badge tone="slate">
                    {d.row_count} rows · {d.combinations_proved.toLocaleString()} {tx('分割', 'partitions')}
                  </Badge>
                  <Badge tone="cyan">
                    {d.vectors.length} {tx('テストベクトル', 'test vectors')}
                  </Badge>
                </div>
              </Card>
            ))}
          </div>
        </section>
      )}

      {proof && proof.laws.length > 0 && (
        <section className={stale ? 'opacity-60' : ''}>
          <SectionTitle>
            <span className="inline-flex items-center gap-1.5">
              <Sigma className="w-3.5 h-3.5" /> {tx('代数法則', 'Laws')}
            </span>
          </SectionTitle>
          <div className="space-y-1.5">
            {proof.laws.map((l) => (
              <Card key={l.name} className="px-2.5 py-2 flex items-center gap-2">
                {l.exhaustive ? (
                  <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
                ) : (
                  <CircleDashed className="w-3.5 h-3.5 text-amber-400" />
                )}
                <span className="font-mono text-[12px] text-slate-100">{l.name}</span>
                {l.title && <span className="text-[11.5px] text-slate-400 truncate">{l.title}</span>}
                <div className="flex-1" />
                <Badge tone={l.exhaustive ? 'green' : 'amber'}>
                  {l.instances_checked.toLocaleString()} {l.exhaustive ? tx('件を全列挙', 'enumerated') : tx('件を境界検査', 'boundary-checked')}
                </Badge>
              </Card>
            ))}
          </div>
        </section>
      )}

      {proof && proof.machines.length === 0 && proof.decisions.length === 0 && proof.laws.length === 0 && (
        <div className="text-xs text-slate-500 leading-relaxed">
          {tx(
            'この仕様には形式モデル（machine / decision / law）がまだありません。エディタで「machine」や「decision」と入力すると、スニペットから追加できます。',
            'This spec has no formal models (machine / decision / law) yet. Type “machine” or “decision” in the editor to insert one from a snippet.',
          )}
        </div>
      )}
    </div>
  );
}

function MachineCard({ m, onJump, onOpen }: { m: MachineProof; onJump: (r: SpecRange) => void; onOpen: () => void }) {
  const { tx } = useTx();
  const unreachable = m.actions_declared.filter((a) => !m.actions_reachable.includes(a));
  return (
    <Card className="p-2.5">
      <div className="flex items-center gap-2">
        {m.exhaustive ? (
          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400 shrink-0" />
        ) : (
          <CircleDashed className="w-3.5 h-3.5 text-amber-400 shrink-0" />
        )}
        <button onClick={() => onJump(m.range)} className="font-mono text-[12.5px] text-amber-200 hover:underline">
          machine {m.name}
        </button>
        <Badge tone={m.exhaustive ? 'green' : 'amber'}>
          {m.exhaustive ? tx('全状態空間で証明', 'proved over full state space') : tx('有界検査', 'bounded')}
        </Badge>
        <div className="flex-1" />
        <button
          onClick={onOpen}
          className="shrink-0 whitespace-nowrap text-[11px] px-2 py-0.5 rounded bg-[#172036] hover:bg-[#1e2944] text-indigo-200 border border-[#283657]"
        >
          {tx('状態空間を探索', 'Explore states')}
        </button>
      </div>
      <div className="grid grid-cols-4 gap-2 mt-2.5">
        <Stat label={tx('到達状態', 'States')} value={m.reachable_states.toLocaleString()} />
        <Stat label={tx('遷移', 'Transitions')} value={m.transitions_explored.toLocaleString()} />
        <Stat label={tx('最大深さ', 'Max depth')} value={m.max_depth_reached} />
        <Stat label={tx('トレース', 'Traces')} value={m.traces.length} tone="text-cyan-300" />
      </div>
      <div className="flex flex-wrap gap-1.5 mt-2.5">
        {m.invariants.map((i) => (
          <Badge key={i} tone="green" title={tx('不変条件', 'invariant')}>
            □ {i}
          </Badge>
        ))}
        {m.liveness.map((i) => (
          <Badge key={i} tone="violet" title={tx('活性（LTL）', 'liveness (LTL)')}>
            ◇ {i}
          </Badge>
        ))}
        {m.transitions.map((i) => (
          <Badge key={i} tone="cyan" title={tx('遷移規則', 'transition rule')}>
            → {i}
          </Badge>
        ))}
        {m.reachables.map((r) => (
          <Badge key={r.name} tone="indigo" title={tx('到達可能性ゴール', 'reachability goal')}>
            ∃ {r.name} · {r.steps} {tx('手', 'steps')}
          </Badge>
        ))}
        {m.deadlocks_checked && <Badge tone="green">{tx('デッドロックなし', 'deadlock-free')}</Badge>}
        {m.symmetry_reduced && <Badge tone="slate">{tx('対称性縮約', 'symmetry reduced')}</Badge>}
        {m.threads != null && <Badge tone="slate">{m.threads} threads</Badge>}
        {m.crashes && <Badge tone="amber">{tx('クラッシュ注入', 'crash injection')}</Badge>}
        {m.bounds.map((b) => (
          <Badge key={b} tone="amber">
            {b}
          </Badge>
        ))}
      </div>
      {unreachable.length > 0 && (
        <div className="mt-2 text-[11px] text-amber-300">
          {tx('到達不能アクション', 'Unreachable actions')}: <span className="font-mono">{unreachable.join(', ')}</span>
        </div>
      )}
      {m.markov && (
        <div className="mt-2.5 pt-2.5 border-t border-[#1a2232] space-y-1.5">
          <div className="text-[10.5px] uppercase tracking-wider text-slate-500 flex items-center gap-1">
            <Timer className="w-3 h-3" /> Markov SLA
          </div>
          {m.markov.terminal_probs.map(([label, p]) => (
            <div key={label} className="flex items-center gap-2 text-[11px]">
              <span className="w-40 truncate font-mono text-slate-300" title={label}>
                {label}
              </span>
              <div className="flex-1 h-1.5 rounded-full bg-[#0a0e16] overflow-hidden">
                <div className="h-full bg-violet-400/80" style={{ width: `${Math.max(1, p * 100)}%` }} />
              </div>
              <span className="w-14 text-right font-mono text-slate-200">{(p * 100).toFixed(2)}%</span>
            </div>
          ))}
          {m.markov.costs.map((c) => (
            <div key={c.name} className="text-[11px] font-mono text-slate-300">
              {c.name}: mean {c.mean.toFixed(2)}
              {c.p50 != null && ` · p50 ${c.p50} · p95 ${c.p95} · p99 ${c.p99}`}
            </div>
          ))}
          {m.markov.expects_proved.map((e) => (
            <Badge key={e} tone="green">
              ✓ {e}
            </Badge>
          ))}
        </div>
      )}
    </Card>
  );
}
