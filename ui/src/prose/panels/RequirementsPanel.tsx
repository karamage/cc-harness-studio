import { memo, useMemo, useState } from 'react';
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
import { LayoutList, Network, Search } from 'lucide-react';
import type { ProseAnalysis, Requirement, Verification } from '../types';
import { Badge, EmptyState, useTx } from '../../spec/ui';

interface Props {
  analysis: ProseAnalysis | null;
  focusRequirement: string | null;
  onJumpLine: (line: number) => void;
  onOpenDecision: (index: number) => void;
  onOpenMachine: (index: number) => void;
}

const V_TONE: Record<Verification, 'green' | 'cyan' | 'violet' | 'rose'> = {
  proved: 'green',
  checked: 'cyan',
  traced: 'violet',
  none: 'rose',
};

const STRENGTH_CLS: Record<string, string> = {
  must: 'text-rose-300',
  must_not: 'text-rose-300',
  should: 'text-amber-300',
  should_not: 'text-amber-300',
  may: 'text-emerald-300',
};

type Filter = 'all' | 'ungated' | 'issues';

export function RequirementsPanel({ analysis, focusRequirement, onJumpLine, onOpenDecision, onOpenMachine }: Props) {
  const { tx } = useTx();
  const [mode, setMode] = useState<'matrix' | 'graph'>('matrix');
  const [filter, setFilter] = useState<Filter>('all');
  const [q, setQ] = useState('');

  if (!analysis) return <EmptyState title={tx('解析中…', 'Analyzing…')} />;
  const reqs = analysis.spec.requirements;
  if (reqs.length === 0 && analysis.spec.statements.length === 0) {
    return (
      <EmptyState
        icon={<LayoutList className="w-8 h-8" />}
        title={tx('要件がまだありません', 'No requirements yet')}
        body={tx(
          '`- **PAY-001** 金額は整数で扱わなければならない。` のように、ID と規範語（しなければならない / MUST）を書くと要件として認識されます。行頭で `/` を打つとスニペットを挿入できます。',
          'Write `- **PAY-001** Amounts MUST be integers.` — an id plus a normative keyword (MUST / SHOULD / MAY). Type `/` at the start of a line for snippets.',
        )}
      />
    );
  }

  const issues = analysis.requirement_issues;
  const ql = q.trim().toLowerCase();
  const shown = reqs.filter((r) => {
    if (filter === 'ungated' && r.verification !== 'none') return false;
    if (filter === 'issues' && !(issues[r.id]?.[0] || issues[r.id]?.[1])) return false;
    if (ql && !`${r.id} ${r.title ?? ''} ${r.text}`.toLowerCase().includes(ql)) return false;
    return true;
  });

  return (
    <div className="h-full flex flex-col min-h-0">
      <div className="px-3 py-2 border-b border-[#161d2b] flex items-center gap-2">
        <div className="flex rounded-md border border-[#232e46] overflow-hidden">
          <button
            onClick={() => setMode('matrix')}
            className={`px-2 py-1 text-[11px] inline-flex items-center gap-1 ${mode === 'matrix' ? 'bg-[#1b2540] text-slate-100' : 'text-slate-400'}`}
          >
            <LayoutList className="w-3.5 h-3.5" /> {tx('トレース行列', 'Matrix')}
          </button>
          <button
            onClick={() => setMode('graph')}
            className={`px-2 py-1 text-[11px] inline-flex items-center gap-1 ${mode === 'graph' ? 'bg-[#1b2540] text-slate-100' : 'text-slate-400'}`}
          >
            <Network className="w-3.5 h-3.5" /> {tx('論理グラフ', 'Graph')}
          </button>
        </div>
        {mode === 'matrix' && (
          <>
            <select
              value={filter}
              onChange={(e) => setFilter(e.target.value as Filter)}
              className="bg-[#0a0e16] border border-[#232e46] rounded-md px-1.5 py-1 text-[11px] text-slate-200"
            >
              <option value="all">{tx('すべて', 'All')}</option>
              <option value="ungated">{tx('検査なし', 'Ungated')}</option>
              <option value="issues">{tx('問題あり', 'With issues')}</option>
            </select>
            <div className="flex-1 min-w-0 relative">
              <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2 top-1.5" />
              <input
                value={q}
                onChange={(e) => setQ(e.target.value)}
                placeholder={tx('ID・本文で絞り込み', 'Filter by id or text')}
                className="w-full bg-[#0a0e16] border border-[#232e46] rounded-md pl-7 pr-2 py-1 text-[11.5px] text-slate-100 outline-none focus:border-indigo-500"
              />
            </div>
          </>
        )}
      </div>
      {mode === 'matrix' ? (
        <div className="flex-1 min-h-0 overflow-auto">
          <table className="w-full text-[11.5px]">
            <thead className="sticky top-0 bg-[#0b0f17] z-10">
              <tr className="text-[10px] uppercase tracking-wider text-slate-500 text-left">
                <th className="px-3 py-1.5 font-semibold">ID</th>
                <th className="px-1 py-1.5 font-semibold">{tx('強さ', 'Level')}</th>
                <th className="px-1 py-1.5 font-semibold">{tx('検証', 'Verified')}</th>
                <th className="px-1 py-1.5 font-semibold">{tx('裏付け', 'Backed by')}</th>
                <th className="px-2 py-1.5 font-semibold text-right">{tx('問題', 'Issues')}</th>
              </tr>
            </thead>
            <tbody>
              {shown.map((r) => (
                <RequirementRow
                  key={`${r.id}:${r.line}`}
                  r={r}
                  a={analysis}
                  focused={focusRequirement === r.id}
                  onJumpLine={onJumpLine}
                  onOpenDecision={onOpenDecision}
                  onOpenMachine={onOpenMachine}
                />
              ))}
            </tbody>
          </table>
          {analysis.spec.statements.length > 0 && (
            <div className="px-3 py-2 border-t border-[#161d2b]">
              <div className="text-[10.5px] uppercase tracking-wider text-slate-500 font-semibold mb-1">
                {tx('ID のない規範文', 'Normative sentences without an id')} ({analysis.spec.statements.length})
              </div>
              {analysis.spec.statements.map((s, i) => (
                <button key={i} onClick={() => onJumpLine(s.line)} className="w-full text-left py-0.5 text-[11px] text-slate-400 hover:text-slate-100 truncate">
                  <span className="font-mono text-slate-600 mr-1.5">L{s.line}</span>
                  <span className="text-rose-300/80 mr-1">{s.keyword}</span>
                  {s.text}
                </button>
              ))}
            </div>
          )}
        </div>
      ) : (
        <div className="flex-1 min-h-0">
          <LogicGraph analysis={analysis} onJumpLine={onJumpLine} onOpenDecision={onOpenDecision} onOpenMachine={onOpenMachine} />
        </div>
      )}
    </div>
  );
}

function RequirementRow({
  r,
  a,
  focused,
  onJumpLine,
  onOpenDecision,
  onOpenMachine,
}: {
  r: Requirement;
  a: ProseAnalysis;
  focused: boolean;
  onJumpLine: (line: number) => void;
  onOpenDecision: (index: number) => void;
  onOpenMachine: (index: number) => void;
}) {
  const iss = a.requirement_issues[r.id];
  return (
    <tr
      onClick={() => onJumpLine(r.line)}
      className={`border-t border-[#131a28] cursor-pointer hover:bg-[#101726] ${focused ? 'bg-indigo-500/10' : ''}`}
    >
      <td className="px-3 py-1.5 align-top">
        <div className="font-mono text-indigo-200 font-semibold">{r.id}</div>
        <div className="text-[10.5px] text-slate-500 line-clamp-2 max-w-[260px]" title={r.text}>
          {r.title ?? r.text}
        </div>
      </td>
      <td className={`px-1 py-1.5 align-top font-mono text-[10.5px] whitespace-nowrap ${STRENGTH_CLS[r.strength ?? ''] ?? 'text-slate-500'}`}>
        {r.keyword ?? '—'}
      </td>
      <td className="px-1 py-1.5 align-top">
        <Badge tone={V_TONE[r.verification]}>{r.verification}</Badge>
      </td>
      <td className="px-1 py-1.5 align-top">
        <div className="flex flex-wrap gap-1">
          {r.decisions?.map((i) => (
            <Chip key={`d${i}`} onClick={() => onOpenDecision(i)} title={a.spec.decisions[i]?.name}>
              ▦ {a.spec.decisions[i]?.name}
            </Chip>
          ))}
          {r.machines?.map((i) => (
            <Chip key={`m${i}`} onClick={() => onOpenMachine(i)} title={a.spec.machines[i]?.name}>
              ⟳ {a.spec.machines[i]?.name}
            </Chip>
          ))}
          {(r.checks?.length ?? 0) > 0 && <Chip>✓ {r.checks!.length}</Chip>}
          {(r.traces?.length ?? 0) > 0 && <Chip title={r.traces!.join(', ')}>⇢ test</Chip>}
          {(r.scenarios?.length ?? 0) > 0 && <Chip>❖ {r.scenarios!.length}</Chip>}
          {(r.constraints?.length ?? 0) > 0 && <Chip>≤ {r.constraints!.length}</Chip>}
          {(r.depends?.length ?? 0) > 0 && <Chip title={r.depends!.join(', ')}>↳ {r.depends!.join(', ')}</Chip>}
        </div>
      </td>
      <td className="px-2 py-1.5 align-top text-right font-mono text-[10.5px] whitespace-nowrap">
        {iss?.[0] ? <span className="text-rose-300 mr-1.5">✕{iss[0]}</span> : null}
        {iss?.[1] ? <span className="text-amber-300">⚠{iss[1]}</span> : null}
        {!iss?.[0] && !iss?.[1] && <span className="text-slate-700">—</span>}
      </td>
    </tr>
  );
}

function Chip({ children, onClick, title }: { children: React.ReactNode; onClick?: () => void; title?: string }) {
  return (
    <span
      title={title}
      onClick={(e) => {
        if (!onClick) return;
        e.stopPropagation();
        onClick();
      }}
      className={`px-1.5 rounded bg-[#141c2c] border border-[#222d44] text-[10.5px] text-slate-300 max-w-[150px] truncate ${
        onClick ? 'hover:border-indigo-500/60 hover:text-slate-100' : ''
      }`}
    >
      {children}
    </span>
  );
}

// ---------------------------------------------------------------------------
// 論理グラフ（要件 ↔ モデル ↔ シナリオ、依存関係、未解決参照）
// ---------------------------------------------------------------------------

type GNodeData = {
  kind: 'req' | 'decision' | 'machine' | 'scenario' | 'missing';
  label: string;
  sub?: string;
  tone: string;
  issues?: [number, number];
};

const GNode = memo(function GNode({ data }: NodeProps<Node<GNodeData>>) {
  const icon = { req: 'R', decision: '▦', machine: '⟳', scenario: '❖', missing: '?' }[data.kind];
  return (
    <div className={`rounded-lg border bg-[#0e1420] px-2 py-1 text-[10.5px] w-[168px] ${data.tone}`}>
      <Handle type="target" position={Position.Left} className="!bg-transparent !border-0" />
      <div className="flex items-center gap-1.5">
        <span className="text-slate-500 font-bold w-3 text-center">{icon}</span>
        <span className={`truncate ${data.kind === 'req' || data.kind === 'missing' ? 'font-mono font-semibold' : ''} text-slate-100`}>{data.label}</span>
        {data.issues && (data.issues[0] > 0 || data.issues[1] > 0) && (
          <span className={`ml-auto font-mono ${data.issues[0] ? 'text-rose-300' : 'text-amber-300'}`}>{data.issues[0] || data.issues[1]}</span>
        )}
      </div>
      {data.sub && <div className="text-[9.5px] text-slate-500 truncate pl-4.5">{data.sub}</div>}
      <Handle type="source" position={Position.Right} className="!bg-transparent !border-0" />
    </div>
  );
});

const nodeTypes = { g: GNode };

const REQ_TONE: Record<Verification, string> = {
  proved: 'border-emerald-500/60',
  checked: 'border-sky-500/60',
  traced: 'border-violet-500/60',
  none: 'border-rose-500/60 border-dashed',
};

function LogicGraph({
  analysis,
  onJumpLine,
  onOpenDecision,
  onOpenMachine,
}: {
  analysis: ProseAnalysis;
  onJumpLine: (line: number) => void;
  onOpenDecision: (index: number) => void;
  onOpenMachine: (index: number) => void;
}) {
  const { tx } = useTx();
  const { nodes, edges } = useMemo(() => {
    const spec = analysis.spec;
    const ns: Array<Node<GNodeData>> = [];
    const es: Edge[] = [];
    const ids = new Set(spec.requirements.map((r) => r.id));
    spec.requirements.forEach((r) => {
      ns.push({
        id: `r:${r.id}`,
        type: 'g',
        position: { x: 0, y: 0 },
        data: {
          kind: 'req',
          label: r.id,
          sub: r.title ?? r.text,
          tone: REQ_TONE[r.verification],
          issues: analysis.requirement_issues[r.id],
        },
      });
    });
    spec.decisions.forEach((d, i) => {
      ns.push({
        id: `d:${i}`,
        type: 'g',
        position: { x: 0, y: 0 },
        data: { kind: 'decision', label: d.name, sub: d.verdict?.status, tone: d.verdict?.status === 'failed' ? 'border-rose-500/70' : 'border-amber-500/40' },
      });
      if (d.requirement && ids.has(d.requirement)) es.push(edge(`r:${d.requirement}`, `d:${i}`, '#f59e0b'));
    });
    spec.machines.forEach((m, i) => {
      ns.push({
        id: `m:${i}`,
        type: 'g',
        position: { x: 0, y: 0 },
        data: { kind: 'machine', label: m.name, sub: m.verdict?.status, tone: m.verdict?.status === 'failed' ? 'border-rose-500/70' : 'border-orange-500/40' },
      });
      if (m.requirement && ids.has(m.requirement)) es.push(edge(`r:${m.requirement}`, `m:${i}`, '#fb923c'));
    });
    spec.scenarios.forEach((s, i) => {
      ns.push({
        id: `s:${i}`,
        type: 'g',
        position: { x: 0, y: 0 },
        data: { kind: 'scenario', label: s.name ?? `scenario ${i + 1}`, sub: s.requirement, tone: 'border-cyan-500/35' },
      });
      if (s.requirement && ids.has(s.requirement)) es.push(edge(`r:${s.requirement}`, `s:${i}`, '#22d3ee'));
    });
    // 依存・参照（未解決は赤い「?」ノードへ）
    const seen = new Set<string>();
    for (const ref of spec.references) {
      if (ref.kind !== 'requirement' || !ref.from) continue;
      const key = `${ref.from}->${ref.target}`;
      if (seen.has(key) || ref.from === ref.target) continue;
      seen.add(key);
      if (!ids.has(ref.target)) {
        const mid = `x:${ref.target}`;
        if (!ns.some((n) => n.id === mid)) {
          ns.push({ id: mid, type: 'g', position: { x: 0, y: 0 }, data: { kind: 'missing', label: ref.target, sub: tx('未定義', 'undefined'), tone: 'border-rose-500 bg-rose-500/10' } });
        }
        es.push({ ...edge(`r:${ref.from}`, mid, '#fb7185'), animated: true });
      } else if (ids.has(ref.from)) {
        es.push({ ...edge(`r:${ref.from}`, `r:${ref.target}`, '#818cf8'), style: { stroke: '#818cf8', strokeDasharray: '4 3' } });
      }
    }
    const g = new dagre.graphlib.Graph();
    g.setGraph({ rankdir: 'LR', nodesep: 12, ranksep: 60, marginx: 16, marginy: 16 });
    g.setDefaultEdgeLabel(() => ({}));
    ns.forEach((n) => g.setNode(n.id, { width: 168, height: 38 }));
    es.forEach((e) => g.setEdge(e.source, e.target));
    dagre.layout(g);
    ns.forEach((n) => {
      const p = g.node(n.id);
      if (p) n.position = { x: p.x - 84, y: p.y - 19 };
    });
    return { nodes: ns, edges: es };
  }, [analysis, tx]);

  return (
    <ReactFlow
      nodes={nodes}
      edges={edges}
      nodeTypes={nodeTypes}
      fitView
      minZoom={0.2}
      proOptions={{ hideAttribution: true }}
      nodesDraggable
      nodesConnectable={false}
      onNodeClick={(_, n) => {
        const [k, v] = n.id.split(':');
        if (k === 'r') {
          const r = analysis.spec.requirements.find((x) => x.id === v);
          if (r) onJumpLine(r.line);
        } else if (k === 'd') onOpenDecision(Number(v));
        else if (k === 'm') onOpenMachine(Number(v));
        else if (k === 's') {
          const s = analysis.spec.scenarios[Number(v)];
          if (s) onJumpLine(s.line);
        }
      }}
    >
      <Background color="#1a2234" gap={18} />
      <Controls showInteractive={false} />
    </ReactFlow>
  );
}

function edge(source: string, target: string, color: string): Edge {
  return {
    id: `${source}->${target}`,
    source,
    target,
    style: { stroke: color, strokeWidth: 1.4 },
    markerEnd: { type: MarkerType.ArrowClosed, color, width: 14, height: 14 },
  };
}
