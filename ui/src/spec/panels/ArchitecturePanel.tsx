import { memo, useMemo, useState } from 'react';
import {
  ReactFlow,
  Background,
  Controls,
  Handle,
  Position,
  MarkerType,
  type Node,
  type Edge,
  type NodeProps,
} from '@xyflow/react';
import dagre from '@dagrejs/dagre';
import { Boxes, FileCheck2, Gavel, Lock, Package, ShieldAlert, XCircle } from 'lucide-react';
import type { AdrView, ArchitectureView, ComponentView } from '../types';
import { Badge, Card, EmptyState, SectionTitle, useTx } from '../ui';

interface Props {
  arch: ArchitectureView | null;
  onJumpLine: (line: number) => void;
}

type CompData = { c: ComponentView; selected: boolean; adrs: string[] };
const W = 210;

const CompNode = memo(function CompNode({ data }: NodeProps<Node<CompData>>) {
  const { c, selected, adrs } = data;
  return (
    <div
      className={`rounded-lg border px-2.5 py-2 bg-[#0e1420] ${
        selected ? 'border-indigo-400 shadow-[0_0_0_3px_rgba(99,102,241,0.25)]' : c.external ? 'border-dashed border-slate-600' : 'border-[#2a3651]'
      }`}
      style={{ width: W }}
    >
      <Handle type="target" position={Position.Top} className="!bg-transparent !border-0" />
      <div className="flex items-center gap-1.5">
        {c.external ? <Package className="w-3.5 h-3.5 text-slate-400" /> : <Boxes className="w-3.5 h-3.5 text-sky-300" />}
        <span className="font-mono text-[12px] text-sky-100 font-semibold truncate">{c.id}</span>
        {(c.lock_symbols?.length || c.lock_labels?.length) ? <Lock className="w-3 h-3 text-amber-300" /> : null}
      </div>
      {c.title && <div className="text-[10.5px] text-slate-400 truncate mt-0.5">{c.title}</div>}
      <div className="text-[10px] font-mono text-slate-500 truncate mt-1">
        {[...(c.owns?.include ?? []), ...(c.packages ?? [])].slice(0, 2).join(', ')}
      </div>
      {adrs.length > 0 && (
        <div className="flex gap-1 mt-1 flex-wrap">
          {adrs.map((a) => (
            <span key={a} className="text-[9px] px-1 rounded bg-violet-500/15 text-violet-200 border border-violet-500/30">
              {a}
            </span>
          ))}
        </div>
      )}
      <Handle type="source" position={Position.Bottom} className="!bg-transparent !border-0" />
    </div>
  );
});
const nodeTypes = { comp: CompNode };

export function ArchitecturePanel({ arch, onJumpLine }: Props) {
  const { tx } = useTx();
  const [selected, setSelected] = useState<string | null>(null);
  const components = arch?.components ?? [];
  const adrs = arch?.adrs ?? [];

  const governedBy = useMemo(() => {
    const m = new Map<string, string[]>();
    for (const a of adrs) for (const g of a.governs ?? []) m.set(g, [...(m.get(g) ?? []), a.id]);
    return m;
  }, [adrs]);

  const { nodes, edges } = useMemo(() => {
    const g = new dagre.graphlib.Graph();
    g.setGraph({ rankdir: 'TB', nodesep: 36, ranksep: 70, marginx: 20, marginy: 20 });
    g.setDefaultEdgeLabel(() => ({}));
    const ids = new Set(components.map((c) => c.id));
    for (const c of components) g.setNode(c.id, { width: W, height: 86 });
    // uses も forbids も「上位 → 下位」の向きでランク付けし、禁止依存の矢印が水平に潰れないようにする
    for (const c of components) {
      for (const u of c.uses ?? []) if (ids.has(u)) g.setEdge(c.id, u);
      for (const f of c.forbids ?? []) if (ids.has(f.target)) g.setEdge(c.id, f.target);
      if (c.parent && ids.has(c.parent)) g.setEdge(c.parent, c.id);
    }
    dagre.layout(g);
    const nodes: Node<CompData>[] = components.map((c) => {
      const n = g.node(c.id);
      return {
        id: c.id,
        type: 'comp',
        position: { x: n.x - W / 2, y: n.y - 43 },
        data: { c, selected: c.id === selected, adrs: governedBy.get(c.id) ?? [] },
      };
    });
    const edges: Edge[] = [];
    for (const c of components) {
      for (const u of c.uses ?? []) {
        if (!ids.has(u)) continue;
        edges.push({
          id: `u:${c.id}:${u}`,
          source: c.id,
          target: u,
          style: { stroke: '#4b6aa8', strokeWidth: 1.4 },
          markerEnd: { type: MarkerType.ArrowClosed, color: '#4b6aa8' },
        });
      }
      for (const f of c.forbids ?? []) {
        if (!ids.has(f.target)) continue;
        edges.push({
          id: `f:${c.id}:${f.target}`,
          source: c.id,
          target: f.target,
          label: `✕ ${f.per?.length ? f.per.join(', ') : 'forbidden'}`,
          labelStyle: { fill: '#fda4af', fontSize: 10, fontFamily: 'ui-monospace, Menlo, monospace' },
          labelBgStyle: { fill: '#0a0e16' },
          style: { stroke: '#f43f5e', strokeWidth: 1.4, strokeDasharray: '5 4' },
          markerEnd: { type: MarkerType.ArrowClosed, color: '#f43f5e' },
        });
      }
    }
    return { nodes, edges };
  }, [components, selected, governedBy]);

  if (!arch) {
    return <EmptyState icon={<Boxes className="w-8 h-8" />} title={tx('アーキテクチャ情報なし', 'No architecture yet')} body={tx('仕様のエラーを解消すると表示されます。', 'Appears once the spec compiles.')} />;
  }

  const sel = components.find((c) => c.id === selected) ?? null;
  const reqs = arch.requirements.filter((r) => !r.synthetic || r.checks.length > 0);

  return (
    <div className="h-full flex flex-col">
      {components.length > 0 ? (
        <div className="h-[46%] min-h-[220px] border-b border-[#182032] relative">
          <ReactFlow
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            onNodeClick={(_, n) => setSelected(n.id === selected ? null : n.id)}
            onPaneClick={() => setSelected(null)}
            nodesDraggable
            nodesConnectable={false}
            proOptions={{ hideAttribution: true }}
            colorMode="dark"
            fitView
            fitViewOptions={{ padding: 0.15 }}
          >
            <Background color="#151c2b" gap={22} />
            <Controls showInteractive={false} />
          </ReactFlow>
          <div className="absolute left-2 top-2 flex gap-2 text-[10px] text-slate-400 bg-[#0a0e16]/85 rounded px-2 py-1 border border-[#1c2537]">
            <span className="inline-flex items-center gap-1">
              <span className="w-4 h-px bg-[#4b6aa8] inline-block" /> uses
            </span>
            <span className="inline-flex items-center gap-1">
              <span className="w-4 border-t border-dashed border-rose-500 inline-block" /> forbids
            </span>
          </div>
        </div>
      ) : null}

      <div className="flex-1 min-h-0 overflow-auto p-3 space-y-4">
        {sel && <ComponentDetail c={sel} adrs={adrs} onJumpLine={onJumpLine} />}

        {adrs.length > 0 && (
          <section>
            <SectionTitle>
              <span className="inline-flex items-center gap-1.5">
                <Gavel className="w-3.5 h-3.5" /> {tx('アーキテクチャ決定記録（ADR）', 'Architecture Decision Records')}
              </span>
            </SectionTitle>
            <div className="space-y-2">
              {adrs.map((a) => (
                <AdrCard key={a.id} a={a} onJumpLine={onJumpLine} />
              ))}
            </div>
          </section>
        )}

        <section>
          <SectionTitle>
            <span className="inline-flex items-center gap-1.5">
              <FileCheck2 className="w-3.5 h-3.5" /> {tx('要件とチェック', 'Requirements & checks')}
            </span>
          </SectionTitle>
          <div className="space-y-1.5">
            {reqs.map((r, i) => (
              <Card key={`${r.id}-${i}`} className="px-2.5 py-2">
                <div className="flex items-center gap-2">
                  <button onClick={() => onJumpLine(r.line)} className="font-mono text-[12px] text-emerald-200 hover:underline">
                    {r.id ?? (r.synthetic ? tx('（仕様直下）', '(spec body)') : 'req')}
                  </button>
                  {r.title && <span className="text-[11.5px] text-slate-300 truncate">{r.title}</span>}
                  <div className="flex-1" />
                  {r.adrs.map((a) => (
                    <Badge key={a} tone="violet">
                      per {a}
                    </Badge>
                  ))}
                  <Badge tone="slate">{r.checks.length} checks</Badge>
                </div>
                {r.checks.length > 0 && (
                  <ul className="mt-1.5 space-y-0.5">
                    {r.checks.slice(0, 12).map((c, j) => (
                      <li key={j} className="text-[11px] font-mono text-slate-400 flex items-center gap-1.5">
                        <span className="text-slate-600">{c.kind}</span>
                        <span className="truncate text-slate-300">{c.label}</span>
                        {c.executes && <Badge tone="amber">exec</Badge>}
                        {c.advisory && <Badge tone="slate">advisory</Badge>}
                      </li>
                    ))}
                    {r.checks.length > 12 && <li className="text-[11px] text-slate-600">… +{r.checks.length - 12}</li>}
                  </ul>
                )}
              </Card>
            ))}
          </div>
        </section>

        {arch.protected.length > 0 && (
          <section>
            <SectionTitle>
              <span className="inline-flex items-center gap-1.5">
                <ShieldAlert className="w-3.5 h-3.5" /> {tx('保護対象（エージェント変更禁止）', 'Protected (agents must not change)')}
              </span>
            </SectionTitle>
            <div className="flex flex-wrap gap-1">
              {arch.protected.map((p) => (
                <Badge key={p} tone="amber">
                  {p}
                </Badge>
              ))}
            </div>
          </section>
        )}

        {(arch.waivers?.length ?? 0) > 0 && (
          <section>
            <SectionTitle>{tx('免除（waive）', 'Waivers')}</SectionTitle>
            {arch.waivers!.map((w, i) => (
              <Card key={i} className="px-2.5 py-2 text-[11.5px] mb-1.5">
                <button onClick={() => onJumpLine(w.line)} className="font-mono text-amber-200 hover:underline">
                  {w.target}
                </button>{' '}
                <span className="text-slate-400">{w.reason}</span>
                {w.expires && <Badge tone="amber">expires {w.expires}</Badge>}
              </Card>
            ))}
          </section>
        )}
      </div>
    </div>
  );
}

function AdrCard({ a, onJumpLine }: { a: AdrView; onJumpLine: (line: number) => void }) {
  const { tx } = useTx();
  return (
    <Card className="p-2.5">
      <div className="flex items-center gap-2">
        <button onClick={() => onJumpLine(a.line)} className="font-mono text-[12px] text-violet-200 hover:underline">
          {a.id}
        </button>
        <span className="text-[12px] text-slate-100 font-medium truncate">{a.title}</span>
        <div className="flex-1" />
        <Badge tone={a.status === 'accepted' ? 'green' : 'slate'}>{a.status}</Badge>
      </div>
      {a.statement && <div className="text-[11.5px] text-slate-300 mt-1.5">{a.statement}</div>}
      {a.rationale && (
        <div className="text-[11.5px] text-slate-400 mt-1">
          <span className="text-slate-500">{tx('根拠', 'Rationale')}: </span>
          {a.rationale}
        </div>
      )}
      {(a.rejected?.length ?? 0) > 0 && (
        <div className="mt-1.5 space-y-0.5">
          {a.rejected!.map((r) => (
            <div key={r.slug} className="text-[11px] flex gap-1.5">
              <XCircle className="w-3 h-3 text-rose-400 shrink-0 mt-0.5" />
              <span className="font-mono text-rose-200">{r.slug}</span>
              <span className="text-slate-400">{r.reason}</span>
            </div>
          ))}
        </div>
      )}
      {(a.governs?.length ?? 0) > 0 && (
        <div className="flex flex-wrap gap-1 mt-1.5">
          {a.governs!.map((g) => (
            <Badge key={g} tone="slate">
              governs {g}
            </Badge>
          ))}
        </div>
      )}
    </Card>
  );
}

function ComponentDetail({ c, adrs, onJumpLine }: { c: ComponentView; adrs: AdrView[]; onJumpLine: (line: number) => void }) {
  const { tx } = useTx();
  const gov = adrs.filter((a) => a.governs?.includes(c.id));
  return (
    <Card className="p-3 border-indigo-500/35">
      <div className="flex items-center gap-2">
        <Boxes className="w-4 h-4 text-sky-300" />
        <button onClick={() => onJumpLine(c.line)} className="font-mono text-[13px] text-sky-100 font-semibold hover:underline">
          component {c.id}
        </button>
        {c.title && <span className="text-[12px] text-slate-300">{c.title}</span>}
      </div>
      {c.doc && <div className="text-[11.5px] text-slate-400 mt-1">{c.doc}</div>}
      <dl className="grid grid-cols-[90px_1fr] gap-x-2 gap-y-1 mt-2 text-[11.5px]">
        <dt className="text-slate-500">owns</dt>
        <dd className="font-mono text-slate-200">{c.owns?.include.join(', ') || '—'}</dd>
        {(c.packages?.length ?? 0) > 0 && (
          <>
            <dt className="text-slate-500">packages</dt>
            <dd className="font-mono text-slate-200">{c.packages!.join(', ')}</dd>
          </>
        )}
        <dt className="text-slate-500">uses</dt>
        <dd className="font-mono text-slate-200">{c.uses?.join(', ') || '—'}</dd>
        {(c.forbids?.length ?? 0) > 0 && (
          <>
            <dt className="text-slate-500">forbids</dt>
            <dd className="space-y-0.5">
              {c.forbids!.map((f) => (
                <div key={f.target} className="font-mono text-rose-200">
                  {f.target}
                  {f.per?.length ? <span className="text-violet-300"> per {f.per.join(', ')}</span> : null}
                  {f.reason && <span className="font-sans text-slate-400"> — {f.reason}</span>}
                </div>
              ))}
            </dd>
          </>
        )}
        {((c.lock_symbols?.length ?? 0) > 0 || (c.lock_labels?.length ?? 0) > 0) && (
          <>
            <dt className="text-slate-500">{tx('ロック', 'locks')}</dt>
            <dd className="font-mono text-amber-200">
              {[...(c.lock_symbols ?? []).map((l) => `symbol ${l.symbol}`), ...(c.lock_labels ?? []).map((l) => `label ${l}`)].join(', ')}
            </dd>
          </>
        )}
        {gov.length > 0 && (
          <>
            <dt className="text-slate-500">ADR</dt>
            <dd className="font-mono text-violet-200">{gov.map((a) => a.id).join(', ')}</dd>
          </>
        )}
      </dl>
    </Card>
  );
}
