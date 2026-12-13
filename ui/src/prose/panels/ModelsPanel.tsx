import { memo, useEffect, useMemo, useState } from 'react';
import {
  ReactFlow,
  Background,
  Controls,
  Handle,
  Position,
  MarkerType,
  type Edge,
  type Node,
  type NodeProps,
} from '@xyflow/react';
import dagre from '@dagrejs/dagre';
import { CirclePlus, FlaskConical, GitFork, Play, RotateCcw, Table2, Undo2 } from 'lucide-react';
import type { Decision, DecisionInsight, DomainView, Machine, MachineInsight, ProseAnalysis } from '../types';
import { defaultValue, evaluate, valueFromCell, type InputValue } from '../evaluate';
import { Badge, Card, EmptyState, SectionTitle, useTx } from '../../spec/ui';

interface Props {
  analysis: ProseAnalysis | null;
  focus: { kind: 'decision' | 'machine'; index: number } | null;
  onFocus: (f: { kind: 'decision' | 'machine'; index: number }) => void;
  onJumpLine: (line: number) => void;
  onInsertRows: (afterLine: number, rows: string[]) => void;
  readOnly: boolean;
}

export function ModelsPanel({ analysis, focus, onFocus, onJumpLine, onInsertRows, readOnly }: Props) {
  const { tx } = useTx();
  if (!analysis) return <EmptyState title={tx('解析中…', 'Analyzing…')} />;
  const { spec } = analysis;
  if (spec.decisions.length === 0 && spec.machines.length === 0) {
    return (
      <EmptyState
        icon={<Table2 className="w-8 h-8" />}
        title={tx('判定表・状態機械がありません', 'No decision tables or state machines')}
        body={tx(
          '`→` 列のある表は判定表として網羅性・重複を、`現在の状態 / イベント / 次の状態` の表や Mermaid の stateDiagram は状態機械として到達可能性・行き止まりを証明します。行頭で `/判定表` `/遷移表` と打つと挿入できます。',
          'A table with a `→` column is proved complete and disjoint; a `From / Event / To` table or a Mermaid stateDiagram is proved reachable and deadlock-free. Type `/decision` or `/machine` at the start of a line.',
        )}
      />
    );
  }
  const cur = focus ?? (spec.decisions.length > 0 ? { kind: 'decision' as const, index: 0 } : { kind: 'machine' as const, index: 0 });
  return (
    <div className="h-full flex flex-col min-h-0">
      <div className="px-2 py-1.5 border-b border-[#161d2b] flex items-center gap-1 overflow-x-auto">
        {spec.decisions.map((d, i) => (
          <ModelTab
            key={`d${i}`}
            icon="▦"
            label={d.name}
            status={d.verdict?.status}
            active={cur.kind === 'decision' && cur.index === i}
            onClick={() => onFocus({ kind: 'decision', index: i })}
          />
        ))}
        {spec.machines.map((m, i) => (
          <ModelTab
            key={`m${i}`}
            icon="⟳"
            label={m.name}
            status={m.verdict?.status}
            active={cur.kind === 'machine' && cur.index === i}
            onClick={() => onFocus({ kind: 'machine', index: i })}
          />
        ))}
      </div>
      <div className="flex-1 min-h-0 overflow-auto">
        {cur.kind === 'decision' && spec.decisions[cur.index] && analysis.decisions[cur.index] && (
          <DecisionView
            key={`d${cur.index}`}
            d={spec.decisions[cur.index]}
            ins={analysis.decisions[cur.index]}
            onJumpLine={onJumpLine}
            onInsertRows={onInsertRows}
            readOnly={readOnly}
          />
        )}
        {cur.kind === 'machine' && spec.machines[cur.index] && analysis.machines[cur.index] && (
          <MachineView key={`m${cur.index}`} m={spec.machines[cur.index]} ins={analysis.machines[cur.index]} onJumpLine={onJumpLine} />
        )}
      </div>
    </div>
  );
}

function ModelTab({ icon, label, status, active, onClick }: { icon: string; label: string; status?: string; active: boolean; onClick: () => void }) {
  const dot = status === 'proved' ? 'bg-emerald-400' : status === 'failed' ? 'bg-rose-400' : status === 'bounded' ? 'bg-amber-400' : 'bg-slate-600';
  return (
    <button
      onClick={onClick}
      className={`shrink-0 px-2 py-1 rounded-md text-[11.5px] inline-flex items-center gap-1.5 max-w-[200px] ${
        active ? 'bg-[#172036] text-slate-100' : 'text-slate-400 hover:text-slate-100 hover:bg-[#121a2a]'
      }`}
    >
      <span className="text-amber-300">{icon}</span>
      <span className="truncate">{label}</span>
      <span className={`w-1.5 h-1.5 rounded-full ${dot}`} />
    </button>
  );
}

function VerdictLine({ status, detail }: { status?: string; detail?: string }) {
  const tone = status === 'proved' ? 'green' : status === 'failed' ? 'rose' : status === 'bounded' ? 'amber' : 'slate';
  return (
    <div className="flex items-start gap-2">
      <Badge tone={tone}>{status ?? 'skipped'}</Badge>
      {detail && <span className="text-[11px] text-slate-400 leading-snug">{detail}</span>}
    </div>
  );
}

// ---------------------------------------------------------------------------
// 判定表
// ---------------------------------------------------------------------------

function DecisionView({
  d,
  ins,
  onJumpLine,
  onInsertRows,
  readOnly,
}: {
  d: Decision;
  ins: DecisionInsight;
  onJumpLine: (line: number) => void;
  onInsertRows: (afterLine: number, rows: string[]) => void;
  readOnly: boolean;
}) {
  const { tx } = useTx();
  const [vals, setVals] = useState<InputValue[]>(() => ins.domains.map(defaultValue));
  // 定義域（列構成）が変わったら評価器の入力を作り直す
  const domKey = JSON.stringify(ins.domains);
  useEffect(() => {
    setVals(ins.domains.map(defaultValue));
  }, [domKey]); // eslint-disable-line react-hooks/exhaustive-deps

  const result = useMemo(() => (vals.length === d.inputs.length ? evaluate(d, vals) : null), [d, vals]);
  const hitRows = new Set(result && result.kind !== 'uncovered' ? result.rows : []);
  const ambiguousRows = new Set(ins.ambiguous.flatMap((a) => a.rows));

  return (
    <div className="p-3 space-y-3">
      <div>
        <div className="flex items-center gap-2">
          <span className="text-[13px] font-semibold text-slate-100">{d.name}</span>
          {d.requirement && <Badge tone="indigo">{d.requirement}</Badge>}
          <Badge>{d.policy === 'first_match' ? tx('先勝ち', 'first match') : tx('排他', 'disjoint')}</Badge>
          <button onClick={() => onJumpLine(d.line)} className="ml-auto text-[11px] font-mono text-indigo-300 hover:underline">
            L{d.line}
          </button>
        </div>
        <div className="mt-1.5">
          <VerdictLine status={d.verdict?.status} detail={d.verdict?.detail} />
        </div>
      </div>

      {/* 表 */}
      <div className="overflow-x-auto rounded-lg border border-[#1c2537]">
        <table className="w-full text-[11.5px]">
          <thead className="bg-[#0f1522]">
            <tr>
              {d.inputs.map((c) => (
                <th key={c.ident} className="px-2 py-1.5 text-left font-semibold text-slate-200 whitespace-nowrap">
                  {c.label}
                  <div className="text-[9.5px] font-mono font-normal text-slate-500">{c.type}</div>
                </th>
              ))}
              <th className="px-1 text-slate-600">→</th>
              {d.outputs.map((c) => (
                <th key={c.ident} className="px-2 py-1.5 text-left font-semibold text-amber-200 whitespace-nowrap">
                  {c.label}
                  <div className="text-[9.5px] font-mono font-normal text-slate-500">{c.type}</div>
                </th>
              ))}
              <th className="px-2 text-[9.5px] text-slate-500 font-normal text-right" title={tx('この行だけが担当する入力分割の数', 'Input partitions this row alone decides')}>
                {tx('担当', 'owns')}
              </th>
            </tr>
          </thead>
          <tbody>
            {d.rows.map((r, i) => {
              const hit = hitRows.has(i);
              const amb = ambiguousRows.has(r.line);
              const cov = ins.row_coverage[i] ?? 0;
              return (
                <tr
                  key={r.line}
                  onClick={() => onJumpLine(r.line)}
                  className={`border-t border-[#151d2c] cursor-pointer ${
                    hit ? (result?.kind === 'ambiguous' ? 'bg-rose-500/15' : 'bg-emerald-500/12') : amb ? 'bg-rose-500/6' : 'hover:bg-[#101726]'
                  }`}
                >
                  {/* 解釈できなかったセルは IR から落ちるので、列数に合わせて「?」で埋める */}
                  {d.inputs.map((_, ci) => (
                    <td key={ci} className="px-2 py-1 font-mono text-slate-200 whitespace-nowrap">
                      {r.inputs[ci]?.raw ?? <span className="text-rose-300" title={tx('解釈できないセル', 'Unparseable cell')}>?</span>}
                    </td>
                  ))}
                  <td className="px-1 text-slate-600">→</td>
                  {d.outputs.map((_, ci) => (
                    <td key={ci} className="px-2 py-1 font-mono text-amber-100 whitespace-nowrap">
                      {r.outputs[ci]?.raw ?? <span className="text-rose-300" title={tx('未決定または解釈できないセル', 'Undecided or unparseable cell')}>?</span>}
                    </td>
                  ))}
                  <td className={`px-2 text-right font-mono text-[10px] ${ins.evaluable && !ins.truncated && cov === 0 ? 'text-rose-300' : 'text-slate-500'}`}>
                    {ins.evaluable && !ins.truncated ? cov : '—'}
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </div>

      {/* 欠落 */}
      {ins.missing_total > 0 && (
        <Card className="p-2.5 border-rose-500/30">
          <div className="flex items-center gap-2 mb-1.5">
            <span className="text-[12px] font-semibold text-rose-200">
              {tx(`表が決めていない入力: ${ins.missing_total} 区間`, `${ins.missing_total} input region${ins.missing_total > 1 ? 's' : ''} the table never decides`)}
            </span>
            {ins.missing_rows_markdown && ins.missing_rows_markdown.length > 0 && !readOnly && (
              <button
                onClick={() => onInsertRows(ins.last_row_line, ins.missing_rows_markdown!)}
                className="ml-auto inline-flex items-center gap-1 px-2 py-0.5 rounded bg-rose-500/20 hover:bg-rose-500/30 text-[11px] text-rose-100"
              >
                <CirclePlus className="w-3.5 h-3.5" /> {tx('行を追加', 'Add rows')}
              </button>
            )}
          </div>
          <div className="space-y-0.5">
            {ins.missing.map((m, i) => (
              <button
                key={i}
                onClick={() => setVals(ins.domains.map((dom, c) => valueFromCell(m[c] ?? '-', dom)))}
                className="w-full text-left font-mono text-[11px] text-rose-100/90 hover:bg-rose-500/10 rounded px-1"
                title={tx('評価器に入れる', 'Load into the evaluator')}
              >
                ({d.inputs.map((c, ci) => `${c.label}: ${m[ci]}`).join(', ')})
              </button>
            ))}
            {ins.missing_total > ins.missing.length && <div className="text-[10.5px] text-slate-500">… +{ins.missing_total - ins.missing.length}</div>}
          </div>
          <p className="text-[10.5px] text-slate-500 mt-1.5">
            {tx(
              '追加される行の出力は「未定」です。値を決めるまで rubicon がプレースホルダとして報告します。',
              'Added rows get a `TBD` output; rubicon keeps reporting it until you decide the value.',
            )}
          </p>
        </Card>
      )}

      {/* 重なり */}
      {ins.ambiguous_total > 0 && (
        <Card className="p-2.5 border-amber-500/30">
          <div className="text-[12px] font-semibold text-amber-200 mb-1">
            {tx(`複数の行が食い違う入力: ${ins.ambiguous_total} 区間`, `${ins.ambiguous_total} input region${ins.ambiguous_total > 1 ? 's' : ''} where rows disagree`)}
          </div>
          {ins.ambiguous.map((a, i) => (
            <button
              key={i}
              onClick={() => setVals(ins.domains.map((dom, c) => valueFromCell(a.inputs[c] ?? '-', dom)))}
              className="w-full text-left font-mono text-[11px] text-amber-100/90 hover:bg-amber-500/10 rounded px-1"
            >
              ({a.inputs.join(', ')}) → L{a.rows.join(', L')}
            </button>
          ))}
        </Card>
      )}

      {/* 評価器 */}
      {ins.evaluable ? (
        <div>
          <SectionTitle>
            <span className="inline-flex items-center gap-1">
              <FlaskConical className="w-3.5 h-3.5" /> {tx('評価器', 'Evaluator')}
            </span>
          </SectionTitle>
          <div className="grid grid-cols-2 gap-2">
            {d.inputs.map((c, i) => (
              <label key={c.ident} className="block">
                <span className="text-[10.5px] text-slate-400">{c.label}</span>
                <ValueInput dom={ins.domains[i]} value={vals[i]} onChange={(v) => setVals((xs) => xs.map((x, j) => (j === i ? v : x)))} />
              </label>
            ))}
          </div>
          <div className="mt-2 rounded-md border border-[#1c2537] bg-[#0b1019] px-2.5 py-2 text-[12px]">
            {!result ? null : result.kind === 'matched' ? (
              <span className="text-emerald-200">
                → {d.outputs.map((c, i) => `${c.label} = ${result.outputs[i]}`).join(', ')}
                <span className="text-slate-500 font-mono ml-2">(L{result.rows.map((r) => d.rows[r].line).join(', L')})</span>
              </span>
            ) : result.kind === 'ambiguous' ? (
              <span className="text-rose-200">
                {tx('行が食い違います', 'Rows disagree')}: L{result.rows.map((r) => d.rows[r].line).join(', L')}
              </span>
            ) : (
              <span className="text-rose-200">{tx('どの行にも当てはまりません（未定義の振る舞い）', 'No row matches (undefined behavior)')}</span>
            )}
          </div>
          {!ins.truncated && ins.partitions > 0 && (
            <div className="text-[10.5px] text-slate-500 mt-1">
              {tx(`入力空間を ${ins.partitions} 個の分割に分けて全数評価しました。`, `Evaluated all ${ins.partitions} input partitions.`)}
            </div>
          )}
          {ins.truncated && (
            <div className="text-[10.5px] text-amber-300/80 mt-1">
              {tx('組み合わせが多すぎるため欠落区間の全列挙を省略しました（rubicon の証明は有効です）。', 'Too many combinations to enumerate gaps here (rubicon’s proof still applies).')}
            </div>
          )}
        </div>
      ) : (
        <div className="text-[11px] text-slate-500">{tx('式セルを含むため評価器は使えません。', 'The evaluator is unavailable for tables with expression cells.')}</div>
      )}
    </div>
  );
}

function ValueInput({ dom, value, onChange }: { dom: DomainView; value: InputValue | undefined; onChange: (v: InputValue) => void }) {
  const cls = 'mt-0.5 w-full bg-[#0a0e16] border border-[#25304a] rounded-md px-2 py-1 text-[12px] font-mono text-slate-100 outline-none focus:border-indigo-500';
  if (!value) return null;
  if (dom.kind === 'enum' || dom.kind === 'str') {
    const cur = value.kind === 'enum' ? value.label : value.kind === 'str' ? value.value : '';
    return (
      <select value={cur} onChange={(e) => onChange(dom.kind === 'enum' ? { kind: 'enum', label: e.target.value } : { kind: 'str', value: e.target.value })} className={cls}>
        {(dom.values ?? []).map((v) => (
          <option key={v} value={v}>
            {v}
          </option>
        ))}
      </select>
    );
  }
  if (dom.kind === 'bool') {
    return (
      <select value={String(value.kind === 'bool' ? value.value : true)} onChange={(e) => onChange({ kind: 'bool', value: e.target.value === 'true' })} className={cls}>
        <option value="true">true</option>
        <option value="false">false</option>
      </select>
    );
  }
  const n = value.kind === 'int' ? value.value : 0;
  return (
    <div>
      <input
        type="number"
        value={n}
        min={dom.min}
        max={dom.max}
        onChange={(e) => onChange({ kind: 'int', value: Number(e.target.value) })}
        className={cls}
      />
      {dom.min != null && dom.max != null && dom.max - dom.min <= 100000 && (
        <input
          type="range"
          min={dom.min}
          max={dom.max}
          value={n}
          onChange={(e) => onChange({ kind: 'int', value: Number(e.target.value) })}
          className="w-full accent-indigo-500"
        />
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// 状態機械
// ---------------------------------------------------------------------------

type SNodeData = {
  label: string;
  ident: string;
  initial: boolean;
  terminal: boolean;
  unreachable: boolean;
  deadEnd: boolean;
  current: boolean;
  visited: boolean;
};

const SNode = memo(function SNode({ data }: NodeProps<Node<SNodeData>>) {
  const border = data.current
    ? 'border-indigo-400 shadow-[0_0_0_3px_rgba(99,102,241,0.25)]'
    : data.unreachable
    ? 'border-slate-600 border-dashed opacity-60'
    : data.deadEnd
    ? 'border-rose-500'
    : data.terminal
    ? 'border-emerald-500/70'
    : data.visited
    ? 'border-indigo-500/50'
    : 'border-[#2a3650]';
  const { tx } = useTx();
  return (
    <div className={`rounded-full border-2 bg-[#0e1420] px-3 py-1 text-center w-[150px] ${border} ${data.terminal ? 'ring-1 ring-emerald-500/30 ring-offset-2 ring-offset-[#0b0f17]' : ''}`}>
      <Handle type="target" position={Position.Top} className="!bg-transparent !border-0" />
      <div className="text-[11.5px] text-slate-100 truncate">{data.label}</div>
      {/* 内部識別子（SUB001State_1 など）は読み手に意味がないので、状態の性質だけを示す */}
      {(data.initial || data.terminal || data.unreachable || data.deadEnd) && (
        <div className={`text-[9.5px] truncate ${data.unreachable || data.deadEnd ? 'text-rose-300/90' : 'text-slate-500'}`}>
          {[
            data.initial && tx('▶ 初期', '▶ initial'),
            data.terminal && tx('終端', 'terminal'),
            data.unreachable && tx('到達不能', 'unreachable'),
            data.deadEnd && tx('行き止まり', 'dead end'),
          ]
            .filter(Boolean)
            .join(' · ')}
        </div>
      )}
      <Handle type="source" position={Position.Bottom} className="!bg-transparent !border-0" />
    </div>
  );
});

const machineNodeTypes = { s: SNode };

function MachineView({ m, ins, onJumpLine }: { m: Machine; ins: MachineInsight; onJumpLine: (line: number) => void }) {
  const { tx } = useTx();
  const [path, setPath] = useState<Array<{ state: string; via?: string; line?: number }>>(() => (m.initial ? [{ state: m.initial }] : []));
  const current = path.length ? path[path.length - 1].state : null;
  useEffect(() => {
    setPath(m.initial ? [{ state: m.initial }] : []);
  }, [m.initial, m.name]);

  const labelOf = (ident: string) => m.states.find((s) => s.ident === ident)?.label ?? ident;
  const visited = new Set(path.map((p) => p.state));
  const enabled = current ? m.transitions.filter((t) => t.from === current) : [];
  const nondet = new Set(ins.nondeterministic.map(([f, e]) => `${f}|${e}`));

  const { nodes, edges } = useMemo(() => {
    const g = new dagre.graphlib.Graph({ multigraph: true });
    g.setGraph({ rankdir: 'TB', nodesep: 30, ranksep: 58, marginx: 20, marginy: 20 });
    g.setDefaultEdgeLabel(() => ({}));
    m.states.forEach((s) => g.setNode(s.ident, { width: 150, height: 40 }));
    m.transitions.forEach((t, i) => g.setEdge(t.from, t.to, {}, String(i)));
    dagre.layout(g);
    const ns: Array<Node<SNodeData>> = m.states.map((s) => {
      const p = g.node(s.ident);
      return {
        id: s.ident,
        type: 's',
        position: { x: (p?.x ?? 0) - 75, y: (p?.y ?? 0) - 20 },
        data: {
          label: s.label,
          ident: s.ident,
          initial: s.ident === m.initial,
          terminal: m.terminal.includes(s.ident),
          unreachable: ins.unreachable.includes(s.ident),
          deadEnd: ins.dead_ends.includes(s.ident),
          current: false,
          visited: false,
        },
      };
    });
    const es: Edge[] = m.transitions.map((t, i) => {
      const bad = nondet.has(`${t.from}|${t.event_ident}`);
      const color = bad ? '#fb7185' : '#64748b';
      return {
        id: `t${i}`,
        source: t.from,
        target: t.to,
        label: t.event + (t.guard ? ` [${t.guard}]` : ''),
        labelStyle: { fill: bad ? '#fecdd3' : '#cbd5e1', fontSize: 10 },
        labelBgStyle: { fill: '#0b0f17' },
        style: { stroke: color, strokeWidth: 1.3 },
        markerEnd: { type: MarkerType.ArrowClosed, color, width: 14, height: 14 },
        data: { line: t.line },
      };
    });
    return { nodes: ns, edges: es };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [m, ins]);

  const liveNodes = nodes.map((n) => ({ ...n, data: { ...n.data, current: n.id === current, visited: visited.has(n.id) } }));
  const liveEdges = edges.map((e) => {
    const t = m.transitions[Number(e.id.slice(1))];
    const isEnabled = current != null && t.from === current;
    return isEnabled ? { ...e, animated: true, style: { ...e.style, stroke: '#818cf8', strokeWidth: 2 } } : e;
  });

  return (
    <div className="p-3 space-y-3">
      <div>
        <div className="flex items-center gap-2">
          <GitFork className="w-4 h-4 text-orange-300" />
          <span className="text-[13px] font-semibold text-slate-100">{m.name}</span>
          {m.requirement && <Badge tone="indigo">{m.requirement}</Badge>}
          <Badge>{m.source}</Badge>
          <button onClick={() => onJumpLine(m.line)} className="ml-auto text-[11px] font-mono text-indigo-300 hover:underline">
            L{m.line}
          </button>
        </div>
        <div className="mt-1.5">
          <VerdictLine status={m.verdict?.status} detail={m.verdict?.detail} />
        </div>
        {(ins.unreachable.length > 0 || ins.dead_ends.length > 0 || ins.nondeterministic.length > 0 || !m.initial) && (
          <div className="flex flex-wrap gap-1.5 mt-2">
            {!m.initial && <Badge tone="amber">{tx('初期状態が未宣言', 'no initial state')}</Badge>}
            {ins.unreachable.map((s) => (
              <Badge key={`u${s}`} tone="slate">
                {tx('到達不能', 'unreachable')}: {labelOf(s)}
              </Badge>
            ))}
            {ins.dead_ends.map((s) => (
              <Badge key={`d${s}`} tone="rose">
                {tx('行き止まり', 'dead end')}: {labelOf(s)}
              </Badge>
            ))}
            {ins.nondeterministic.map(([f, e]) => (
              <Badge key={`n${f}${e}`} tone="rose">
                {tx('非決定', 'nondeterministic')}: {labelOf(f)} + {e}
              </Badge>
            ))}
          </div>
        )}
      </div>

      <div className="h-[340px] rounded-lg border border-[#1c2537] bg-[#0b0f17]">
        <ReactFlow
          nodes={liveNodes}
          edges={liveEdges}
          nodeTypes={machineNodeTypes}
          fitView
          minZoom={0.3}
          proOptions={{ hideAttribution: true }}
          nodesConnectable={false}
          onNodeClick={(_, n) => {
            const t = m.transitions.find((x) => x.from === n.id || x.to === n.id);
            if (t) onJumpLine(t.line);
          }}
          onEdgeClick={(_, e) => {
            const line = (e.data as { line?: number } | undefined)?.line;
            if (line) onJumpLine(line);
          }}
        >
          <Background color="#1a2234" gap={18} />
          <Controls showInteractive={false} />
        </ReactFlow>
      </div>

      {/* シミュレータ */}
      <div>
        <SectionTitle
          right={
            <div className="flex gap-1">
              <button
                onClick={() => setPath((p) => (p.length > 1 ? p.slice(0, -1) : p))}
                disabled={path.length <= 1}
                className="p-1 rounded hover:bg-[#172036] text-slate-400 disabled:opacity-30"
                title={tx('1 手戻す', 'Step back')}
              >
                <Undo2 className="w-3.5 h-3.5" />
              </button>
              <button onClick={() => setPath(m.initial ? [{ state: m.initial }] : [])} className="p-1 rounded hover:bg-[#172036] text-slate-400" title={tx('最初から', 'Reset')}>
                <RotateCcw className="w-3.5 h-3.5" />
              </button>
            </div>
          }
        >
          <span className="inline-flex items-center gap-1">
            <Play className="w-3.5 h-3.5" /> {tx('シミュレータ', 'Simulator')}
          </span>
        </SectionTitle>
        {!current ? (
          <div className="text-[11px] text-slate-500">{tx('初期状態を宣言するとシミュレーションできます（初期状態: …）。', 'Declare an initial state to simulate (Initial: …).')}</div>
        ) : (
          <>
            <div className="text-[12px] text-slate-200 mb-1.5">
              {tx('現在', 'Now')}: <span className="font-semibold text-indigo-200">{labelOf(current)}</span>
              {m.terminal.includes(current) && <Badge tone="green">{tx('終了', 'terminal')}</Badge>}
            </div>
            <div className="flex flex-wrap gap-1.5">
              {enabled.length === 0 && !m.terminal.includes(current) && (
                <span className="text-[11px] text-rose-300">{tx('出ていく遷移がありません（行き止まり）', 'No outgoing transition (dead end)')}</span>
              )}
              {enabled.map((t, i) => (
                <button
                  key={i}
                  onClick={() => setPath((p) => [...p, { state: t.to, via: t.event, line: t.line }])}
                  className={`px-2 py-1 rounded-md border text-[11.5px] ${
                    nondet.has(`${t.from}|${t.event_ident}`) ? 'border-rose-500/50 text-rose-100 hover:bg-rose-500/10' : 'border-[#2a3650] text-slate-100 hover:bg-[#172036]'
                  }`}
                >
                  {t.event}
                  {t.guard ? <span className="text-slate-500"> [{t.guard}]</span> : null} → {labelOf(t.to)}
                </button>
              ))}
            </div>
            {path.length > 1 && (
              <div className="mt-2 text-[11px] font-mono text-slate-400 leading-relaxed break-words">
                {path.map((p, i) => (
                  <span key={i}>
                    {i > 0 && (
                      <button onClick={() => p.line && onJumpLine(p.line)} className="text-slate-500 hover:text-indigo-300">
                        {' '}
                        --{p.via}→{' '}
                      </button>
                    )}
                    <span className="text-slate-200">{labelOf(p.state)}</span>
                  </span>
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
