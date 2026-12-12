import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react';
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
  type ReactFlowInstance,
} from '@xyflow/react';
import dagre from '@dagrejs/dagre';
import { GitFork, Pause, Play, RotateCcw, Shuffle, StepBack, Route, Flag } from 'lucide-react';
import type { MachineProof, ProofView, SpecRange, StateNodeView, ConformanceTrace } from '../types';
import { Badge, EmptyState, fmtVal, useTx } from '../ui';

interface Props {
  proof: ProofView | null;
  focusMachine: string | null;
  onFocusMachine: (name: string) => void;
  onJump: (r: SpecRange) => void;
}

type StateNodeData = {
  state: StateNodeView;
  isInit: boolean;
  isCurrent: boolean;
  visited: boolean;
  enabledTarget: boolean;
  changed: string[];
};

const NODE_W = 190;

function fieldsInline(fields: Record<string, string>): Array<[string, string]> {
  return Object.entries(fields);
}

const StateNode = memo(function StateNode({ data }: NodeProps<Node<StateNodeData>>) {
  const { state, isInit, isCurrent, visited, enabledTarget } = data;
  const border = isCurrent
    ? 'border-indigo-400 shadow-[0_0_0_3px_rgba(99,102,241,0.25)]'
    : enabledTarget
    ? 'border-cyan-400/70'
    : state.terminal
    ? 'border-emerald-500/60'
    : visited
    ? 'border-indigo-500/40'
    : 'border-[#26324b]';
  return (
    <div
      className={`rounded-lg border bg-[#0e1420] px-2 py-1.5 text-[10.5px] font-mono ${border} ${
        state.terminal ? 'ring-1 ring-emerald-500/25 ring-offset-2 ring-offset-[#0e1420]' : ''
      }`}
      style={{ width: NODE_W }}
    >
      <Handle type="target" position={Position.Top} className="!bg-transparent !border-0" />
      <div className="flex items-center gap-1 mb-0.5">
        <span className="text-slate-500">s{state.id}</span>
        {isInit && <span className="text-[9px] px-1 rounded bg-indigo-500/20 text-indigo-200">init</span>}
        {state.terminal && <span className="text-[9px] px-1 rounded bg-emerald-500/20 text-emerald-200">terminal</span>}
      </div>
      {fieldsInline(state.fields).map(([k, v]) => (
        <div key={k} className="flex gap-1 leading-4 truncate">
          <span className="text-slate-500">{k}</span>
          <span className={data.changed.includes(k) && isCurrent ? 'text-amber-200' : 'text-slate-200'}>{v}</span>
        </div>
      ))}
      <Handle type="source" position={Position.Bottom} className="!bg-transparent !border-0" />
    </div>
  );
});

const nodeTypes = { state: StateNode };

function layout(states: StateNodeView[], edges: Array<{ from: number; to: number }>) {
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: 'TB', nodesep: 26, ranksep: 54, marginx: 20, marginy: 20 });
  g.setDefaultEdgeLabel(() => ({}));
  for (const s of states) {
    const h = 22 + Object.keys(s.fields).length * 16;
    g.setNode(String(s.id), { width: NODE_W, height: h });
  }
  for (const e of edges) {
    if (e.from !== e.to) g.setEdge(String(e.from), String(e.to));
  }
  dagre.layout(g);
  const pos = new Map<number, { x: number; y: number }>();
  for (const s of states) {
    const n = g.node(String(s.id));
    pos.set(s.id, { x: n.x - NODE_W / 2, y: n.y - n.height / 2 });
  }
  return pos;
}

/** 適合性トレースの 1 ステップを状態グラフ上の遷移に対応付ける */
function matchStep(
  m: MachineProof,
  current: number,
  step: ConformanceTrace['steps'][number],
): number | null {
  if (!m.graph || !step.expect_ok) return null;
  const outs = m.graph.edges.filter((e) => e.from === current && e.label.startsWith(`${step.action}(`));
  if (outs.length === 0) return null;
  const want = step.args.map(([k, v]) => `${k}: ${fmtVal(v)}`).join(', ');
  const exact = outs.find((e) => e.label === `${step.action}(${want})`);
  if (exact) return exact.to;
  if (step.expected_state) {
    const exp = Object.fromEntries(Object.entries(step.expected_state).map(([k, v]) => [k, fmtVal(v)]));
    const byState = outs.find((e) => {
      const s = m.graph!.states[e.to];
      return Object.entries(exp).every(([k, v]) => s.fields[k] === v);
    });
    if (byState) return byState.to;
  }
  return outs[0].to;
}

export function MachinePanel({ proof, focusMachine, onFocusMachine, onJump }: Props) {
  const { tx } = useTx();
  const machines = proof?.machines ?? [];
  const machine = machines.find((m) => m.name === focusMachine) ?? machines[0] ?? null;

  const [path, setPath] = useState<Array<{ state: number; via: string | null }>>([{ state: 0, via: null }]);
  const [playing, setPlaying] = useState(false);
  const [traceIdx, setTraceIdx] = useState<number | null>(null);
  const [log, setLog] = useState<Array<{ ok: boolean; text: string }>>([]);
  const flowRef = useRef<ReactFlowInstance<Node<StateNodeData>, Edge> | null>(null);

  // 機械が切り替わったら（または状態数が変わったら）ステッパーを初期化
  const graphKey = machine ? `${machine.name}:${machine.graph?.states.length ?? 0}:${machine.graph?.edges.length ?? 0}` : '';
  useEffect(() => {
    setPath([{ state: 0, via: null }]);
    setPlaying(false);
    setTraceIdx(null);
    setLog([]);
  }, [graphKey]);

  const graph = machine?.graph;
  const current = path[path.length - 1]?.state ?? 0;
  const prev = path.length > 1 ? path[path.length - 2].state : null;
  const visited = useMemo(() => new Set(path.map((p) => p.state)), [path]);

  const outgoing = useMemo(
    () => (graph ? graph.edges.filter((e) => e.from === current) : []),
    [graph, current],
  );
  const changed = useMemo(() => {
    if (!graph || prev == null) return [] as string[];
    const a = graph.states[prev]?.fields ?? {};
    const b = graph.states[current]?.fields ?? {};
    return Object.keys(b).filter((k) => a[k] !== b[k]);
  }, [graph, prev, current]);

  const positions = useMemo(() => (graph ? layout(graph.states, graph.edges) : new Map()), [graph]);

  const nodes: Node<StateNodeData>[] = useMemo(() => {
    if (!graph) return [];
    const targets = new Set(outgoing.map((e) => e.to));
    return graph.states.map((s) => ({
      id: String(s.id),
      type: 'state',
      position: positions.get(s.id) ?? { x: 0, y: 0 },
      data: {
        state: s,
        isInit: s.id === 0,
        isCurrent: s.id === current,
        visited: visited.has(s.id),
        enabledTarget: targets.has(s.id),
        changed,
      },
    }));
  }, [graph, positions, current, visited, outgoing, changed]);

  const edges: Edge[] = useMemo(() => {
    if (!graph) return [];
    const dense = graph.edges.length > 120;
    const pathEdges = new Set<string>();
    for (let i = 1; i < path.length; i++) pathEdges.add(`${path[i - 1].state}->${path[i].state}`);
    return graph.edges.map((e, i) => {
      const active = e.from === current;
      const walked = pathEdges.has(`${e.from}->${e.to}`);
      const color = active ? '#22d3ee' : walked ? '#818cf8' : '#2b3854';
      return {
        id: `e${i}`,
        source: String(e.from),
        target: String(e.to),
        label: dense && !active ? undefined : e.label,
        labelStyle: { fill: active ? '#a5f3fc' : '#8b9ab8', fontSize: 10, fontFamily: 'ui-monospace, Menlo, monospace' },
        labelBgStyle: { fill: '#0a0e16', fillOpacity: 0.9 },
        labelBgPadding: [4, 2] as [number, number],
        style: { stroke: color, strokeWidth: active || walked ? 1.8 : 1 },
        markerEnd: { type: MarkerType.ArrowClosed, color, width: 14, height: 14 },
        animated: active,
      };
    });
  }, [graph, current, path]);

  const step = useCallback(
    (to: number, via: string) => {
      setPath((p) => [...p, { state: to, via }]);
    },
    [],
  );

  // 自動再生（ランダムウォーク）
  useEffect(() => {
    if (!playing || !graph) return;
    const id = window.setInterval(() => {
      setPath((p) => {
        const cur = p[p.length - 1].state;
        const outs = graph.edges.filter((e) => e.from === cur);
        if (outs.length === 0 || p.length > 400) {
          setPlaying(false);
          return p;
        }
        const e = outs[Math.floor(Math.random() * outs.length)];
        return [...p, { state: e.to, via: e.label }];
      });
    }, 650);
    return () => window.clearInterval(id);
  }, [playing, graph]);

  // 現在状態へカメラを追従
  useEffect(() => {
    const pos = positions.get(current);
    if (pos && flowRef.current && path.length > 1) {
      flowRef.current.setCenter(pos.x + NODE_W / 2, pos.y + 30, { zoom: flowRef.current.getZoom(), duration: 300 });
    }
  }, [current, positions, path.length]);

  const replayTrace = (idx: number) => {
    if (!machine) return;
    const tr = machine.traces[idx];
    const newPath: Array<{ state: number; via: string | null }> = [{ state: 0, via: null }];
    const newLog: Array<{ ok: boolean; text: string }> = [];
    let cur = 0;
    for (const s of tr.steps) {
      const args = s.args.map(([k, v]) => `${k}: ${fmtVal(v)}`).join(', ');
      if (!s.expect_ok) {
        newLog.push({ ok: false, text: `${s.action}(${args}) — ${tx('ガードで拒否されるべき', 'must be rejected by its guard')}` });
        continue;
      }
      const to = matchStep(machine, cur, s);
      if (to == null) {
        newLog.push({ ok: false, text: `${s.action}(${args}) — ${tx('グラフ上に遷移なし', 'no edge in graph')}` });
        break;
      }
      newPath.push({ state: to, via: `${s.action}(${args})` });
      newLog.push({ ok: true, text: `${s.action}(${args})` });
      cur = to;
    }
    setPlaying(false);
    setTraceIdx(idx);
    setPath(newPath);
    setLog(newLog);
  };

  if (!proof) {
    return <EmptyState icon={<GitFork className="w-8 h-8" />} title={tx('検証済みの状態機械がありません', 'No verified state machine')} body={tx('仕様のエラーを解消すると、到達可能な全状態がここに描画されます。', 'Once the spec verifies, every reachable state is drawn here.')} />;
  }
  if (!machine) {
    return (
      <EmptyState
        icon={<GitFork className="w-8 h-8" />}
        title={tx('状態機械がありません', 'No state machines')}
        body={tx('エディタで「machine」と入力してスニペットから状態機械を追加しましょう。', 'Type “machine” in the editor to add one from a snippet.')}
      />
    );
  }

  const curState = graph?.states[current];

  return (
    <div className="h-full flex flex-col">
      {/* ツールバー */}
      <div className="px-3 py-2 border-b border-[#182032] flex items-center gap-2 flex-wrap">
        <select
          value={machine.name}
          onChange={(e) => onFocusMachine(e.target.value)}
          className="bg-[#0f1522] border border-[#25304a] rounded-md text-xs px-2 py-1 font-mono text-amber-200"
        >
          {machines.map((m) => (
            <option key={m.name} value={m.name}>
              machine {m.name}
            </option>
          ))}
        </select>
        <Badge tone={machine.exhaustive ? 'green' : 'amber'}>
          {machine.reachable_states.toLocaleString()} states · {machine.transitions_explored.toLocaleString()} transitions
        </Badge>
        <button onClick={() => onJump(machine.range)} className="text-[11px] text-indigo-300 hover:underline">
          {tx('ソースへ', 'Go to source')}
        </button>
        <div className="flex-1" />
        {graph && (
          <div className="flex items-center gap-1">
            <IconBtn title={tx('1 手戻る', 'Step back')} disabled={path.length <= 1} onClick={() => setPath((p) => (p.length > 1 ? p.slice(0, -1) : p))}>
              <StepBack className="w-3.5 h-3.5" />
            </IconBtn>
            <IconBtn
              title={tx('ランダムに 1 手', 'Random step')}
              disabled={outgoing.length === 0}
              onClick={() => {
                const e = outgoing[Math.floor(Math.random() * outgoing.length)];
                if (e) step(e.to, e.label);
              }}
            >
              <Shuffle className="w-3.5 h-3.5" />
            </IconBtn>
            <IconBtn title={playing ? tx('停止', 'Pause') : tx('ランダムウォークを再生', 'Play random walk')} onClick={() => setPlaying((v) => !v)} active={playing}>
              {playing ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5" />}
            </IconBtn>
            <IconBtn
              title={tx('初期状態に戻す', 'Reset to init')}
              onClick={() => {
                setPath([{ state: 0, via: null }]);
                setTraceIdx(null);
                setLog([]);
                setPlaying(false);
                window.setTimeout(() => flowRef.current?.fitView({ duration: 300, padding: 0.15 }), 30);
              }}
            >
              <RotateCcw className="w-3.5 h-3.5" />
            </IconBtn>
          </div>
        )}
      </div>

      {!graph ? (
        <EmptyState
          icon={<GitFork className="w-8 h-8" />}
          title={tx('状態空間が大きすぎて描画できません', 'State space too large to draw')}
          body={tx(
            `${machine.reachable_states.toLocaleString()} 状態（描画上限 400）。検証は完了しています。`,
            `${machine.reachable_states.toLocaleString()} states (drawing limit 400). Verification still completed.`,
          )}
        />
      ) : (
        <div className="flex-1 min-h-0 flex flex-col">
          <div className="flex-1 min-h-[200px] relative">
            <ReactFlow
              nodes={nodes}
              edges={edges}
              nodeTypes={nodeTypes}
              onInit={(inst) => {
                flowRef.current = inst;
                window.setTimeout(() => inst.fitView({ padding: 0.15 }), 20);
              }}
              onNodeClick={(_, n) => {
                const target = Number(n.id);
                const e = outgoing.find((x) => x.to === target);
                if (e) step(e.to, e.label);
              }}
              nodesDraggable={false}
              nodesConnectable={false}
              minZoom={0.1}
              proOptions={{ hideAttribution: true }}
              colorMode="dark"
              fitView
            >
              <Background color="#151c2b" gap={22} />
              <Controls showInteractive={false} />
            </ReactFlow>
          </div>

          {/* ステッパー */}
          <div className="h-[230px] shrink-0 border-t border-[#182032] grid grid-cols-2 min-h-0">
            <div className="p-2.5 border-r border-[#182032] overflow-auto">
              <div className="text-[10.5px] uppercase tracking-wider text-slate-500 mb-1.5 flex items-center gap-1.5">
                {tx('現在の状態', 'Current state')} <span className="font-mono normal-case text-slate-400">s{current}</span>
                {curState?.terminal && <Badge tone="green">terminal</Badge>}
              </div>
              <table className="w-full text-[11.5px] font-mono">
                <tbody>
                  {curState &&
                    Object.entries(curState.fields).map(([k, v]) => (
                      <tr key={k} className={changed.includes(k) ? 'bg-amber-500/10' : ''}>
                        <td className="text-slate-500 pr-2 py-0.5">{k}</td>
                        <td className={changed.includes(k) ? 'text-amber-200' : 'text-slate-100'}>{v}</td>
                        <td className="text-right text-slate-600 text-[10px]">
                          {machine.state_fields.find(([n]) => n === k)?.[1]}
                        </td>
                      </tr>
                    ))}
                </tbody>
              </table>
              <div className="text-[10.5px] uppercase tracking-wider text-slate-500 mt-3 mb-1.5">
                {tx('実行可能なアクション', 'Enabled actions')} ({outgoing.length})
              </div>
              <div className="flex flex-wrap gap-1">
                {outgoing.length === 0 && (
                  <span className="text-[11px] text-slate-500">
                    {curState?.terminal ? tx('終端状態です', 'Terminal state') : tx('遷移なし', 'No transitions')}
                  </span>
                )}
                {outgoing.map((e, i) => (
                  <button
                    key={i}
                    onClick={() => step(e.to, e.label)}
                    className="px-1.5 py-0.5 rounded border border-cyan-500/40 bg-cyan-500/8 hover:bg-cyan-500/18 text-[11px] font-mono text-cyan-100"
                    title={`→ s${e.to}`}
                  >
                    {e.label}
                  </button>
                ))}
              </div>
            </div>
            <div className="p-2.5 overflow-auto">
              <div className="text-[10.5px] uppercase tracking-wider text-slate-500 mb-1.5 flex items-center gap-1.5">
                <Route className="w-3 h-3" /> {tx('適合性トレース（証明から合成）', 'Conformance traces (synthesized)')}
              </div>
              <select
                value={traceIdx ?? ''}
                onChange={(e) => e.target.value !== '' && replayTrace(Number(e.target.value))}
                className="w-full bg-[#0f1522] border border-[#25304a] rounded-md text-[11px] px-2 py-1 font-mono text-slate-200 mb-2"
              >
                <option value="">{tx(`トレースを再生… (${machine.traces.length})`, `Replay a trace… (${machine.traces.length})`)}</option>
                {machine.traces.map((t, i) => (
                  <option key={i} value={i}>
                    {t.label} · {t.steps.length} steps
                  </option>
                ))}
              </select>
              <ol className="space-y-0.5 text-[11px] font-mono">
                {traceIdx == null &&
                  path.slice(1).map((p, i) => (
                    <li key={i} className="text-slate-300 truncate">
                      <span className="text-slate-600 mr-1">{i + 1}.</span>
                      {p.via} <span className="text-slate-500">→ s{p.state}</span>
                    </li>
                  ))}
                {traceIdx != null &&
                  log.map((l, i) => (
                    <li key={i} className={`truncate ${l.ok ? 'text-slate-200' : 'text-rose-300/90'}`}>
                      <span className="text-slate-600 mr-1">{i + 1}.</span>
                      {l.ok ? '✓' : '✗'} {l.text}
                    </li>
                  ))}
                {path.length === 1 && traceIdx == null && (
                  <li className="text-slate-500 font-sans flex items-center gap-1">
                    <Flag className="w-3 h-3" />
                    {tx('ノードかアクションをクリックして遷移を辿れます。', 'Click a node or an action to step through transitions.')}
                  </li>
                )}
              </ol>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function IconBtn({
  children,
  onClick,
  title,
  disabled,
  active,
}: {
  children: React.ReactNode;
  onClick: () => void;
  title: string;
  disabled?: boolean;
  active?: boolean;
}) {
  return (
    <button
      onClick={onClick}
      title={title}
      disabled={disabled}
      className={`p-1.5 rounded-md border text-slate-300 disabled:opacity-35 ${
        active ? 'bg-indigo-600/30 border-indigo-500/60 text-indigo-100' : 'bg-[#111827] border-[#25304a] hover:bg-[#182236]'
      }`}
    >
      {children}
    </button>
  );
}
