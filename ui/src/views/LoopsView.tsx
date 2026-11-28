import { useCallback, useEffect, useMemo, useState } from 'react';
import {
  ReactFlow,
  Background,
  Controls,
  Handle,
  Position,
  MarkerType,
  type Node,
  type Edge,
  type Connection,
  type NodeProps,
} from '@xyflow/react';
import dagre from '@dagrejs/dagre';
import {
  Bot,
  CheckCircle2,
  Cpu,
  FileCode2,
  GitBranch,
  Layers,
  Package,
  Play,
  Plus,
  Repeat,
  Save,
  ShieldCheck,
  Terminal,
  Trash2,
  UserCheck,
  Wrench,
} from 'lucide-react';
import type {
  ContextIsolationMode,
  HarnessGraph,
  LoopFrame,
  LoopGraph,
  LoopNode,
  LoopNodeKind,
} from '../types';
import { useI18n } from '../i18n';

const NODE_META: Record<
  LoopNodeKind,
  { label: string; border: string; bg: string; badge: string; icon: React.ComponentType<{ className?: string }> }
> = {
  trigger: { label: 'Trigger', border: 'border-indigo-500/60', bg: 'bg-indigo-500/15', badge: 'text-indigo-300', icon: Play },
  context_prime: { label: 'ContextPrime', border: 'border-sky-500/60', bg: 'bg-sky-500/15', badge: 'text-sky-300', icon: Layers },
  action_step: { label: 'ActionStep', border: 'border-slate-500/60', bg: 'bg-slate-700/30', badge: 'text-slate-200', icon: Wrench },
  skill_invoke: { label: 'SkillInvoke', border: 'border-emerald-500/60', bg: 'bg-emerald-500/15', badge: 'text-emerald-300', icon: Package },
  agent_delegate: { label: 'AgentDelegate', border: 'border-violet-500/60', bg: 'bg-violet-500/15', badge: 'text-violet-300', icon: Bot },
  script_gate: { label: 'ScriptGate', border: 'border-amber-500/70', bg: 'bg-amber-500/15', badge: 'text-amber-300', icon: Terminal },
  critic_gate: { label: 'CriticGate', border: 'border-fuchsia-500/60', bg: 'bg-fuchsia-500/15', badge: 'text-fuchsia-300', icon: ShieldCheck },
  human_gate: { label: 'HumanGate', border: 'border-rose-500/65', bg: 'bg-rose-500/15', badge: 'text-rose-300', icon: UserCheck },
  end: { label: 'End', border: 'border-teal-500/60', bg: 'bg-teal-500/15', badge: 'text-teal-300', icon: CheckCircle2 },
};

interface LoopNodeData extends Record<string, unknown> {
  node: LoopNode;
  selected: boolean;
  frameLabel?: string;
}

function LoopNodeCard({ data }: NodeProps<Node<LoopNodeData>>) {
  const { node, selected, frameLabel } = data;
  const meta = NODE_META[node.kind] ?? NODE_META.action_step;
  const Icon = meta.icon;

  return (
    <div
      className={`w-[244px] rounded-xl bg-[#121724] border transition shadow-lg ${
        selected ? 'border-amber-400 ring-2 ring-amber-400/30' : meta.border
      }`}
    >
      <Handle
        type="target"
        position={Position.Top}
        className="!w-2.5 !h-2.5 !bg-[#1e293b] !border-2 !border-slate-400"
      />
      <div className="px-3 py-2">
        <div className="flex items-center justify-between gap-2 mb-1">
          <div className="flex items-center gap-1.5">
            <span className={`p-1 rounded ${meta.bg}`}>
              <Icon className={`w-3 h-3 ${meta.badge}`} />
            </span>
            <span className={`text-[10px] font-mono uppercase tracking-wider ${meta.badge}`}>
              {meta.label}
            </span>
          </div>
          {frameLabel && (
            <span className="text-[9.5px] px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300 border border-amber-500/30 flex items-center gap-1">
              <Repeat className="w-2.5 h-2.5" />
              Loop
            </span>
          )}
        </div>
        <div className="text-xs font-semibold text-slate-100 leading-snug">{node.label}</div>
        {node.command && (
          <div className="mt-1.5 px-2 py-1 rounded bg-[#0a0d15] border border-[#1f283d] font-mono text-[10.5px] text-amber-300 truncate">
            $ {node.command}
          </div>
        )}
        {node.target_ref && !node.command && (
          <div className="mt-1 text-[10.5px] text-slate-400 font-mono truncate">
            ref: {node.target_ref}
          </div>
        )}
      </div>
      <Handle
        type="source"
        position={Position.Bottom}
        className="!w-2.5 !h-2.5 !bg-[#1e293b] !border-2 !border-slate-400"
      />
    </div>
  );
}

const loopNodeTypes = { loopNode: LoopNodeCard };

function layoutWorkflow(wf: LoopGraph): Map<string, { x: number; y: number }> {
  const g = new dagre.graphlib.Graph();
  g.setGraph({ rankdir: 'TB', nodesep: 56, ranksep: 62, marginx: 40, marginy: 32 });
  g.setDefaultEdgeLabel(() => ({}));

  for (const n of wf.nodes) {
    g.setNode(n.id, { width: 244, height: n.command ? 96 : 78 });
  }
  for (const e of wf.edges) {
    if (!e.is_feedback) {
      g.setEdge(e.from, e.to);
    }
  }
  dagre.layout(g);

  const map = new Map<string, { x: number; y: number }>();
  for (const n of wf.nodes) {
    const pos = g.node(n.id);
    if (pos) {
      map.set(n.id, { x: pos.x - 122, y: pos.y - 40 });
    }
  }
  return map;
}

interface LoopsViewProps {
  graph: HarnessGraph;
  templates: LoopGraph[];
  initialWorkflowName?: string | null;
  onSaveWorkflow: (wf: LoopGraph) => Promise<void>;
  onCompileWorkflow: (
    wf: LoopGraph,
    opts: {
      save_workflow_md: boolean;
      emit_slash_command: boolean;
      emit_gate_script: boolean;
      wire_stop_hook: boolean;
    },
  ) => Promise<void>;
  onRunWorkflow: (wf: LoopGraph, executeGates: boolean) => Promise<void>;
  onCreateFromTemplate: (template: LoopGraph) => Promise<void>;
}

export function LoopsView({
  graph,
  templates,
  initialWorkflowName,
  onSaveWorkflow,
  onCompileWorkflow,
  onRunWorkflow,
  onCreateFromTemplate,
}: LoopsViewProps) {
  const { t } = useI18n();
  const [activeWfName, setActiveWfName] = useState<string>(
    initialWorkflowName || graph.workflows[0]?.name || '',
  );
  const [draft, setDraft] = useState<LoopGraph | null>(null);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [selectedFrameId, setSelectedFrameId] = useState<string | null>(null);
  const [wireStopHook, setWireStopHook] = useState(false);
  const [executeGates, setExecuteGates] = useState(false);
  const [showTemplates, setShowTemplates] = useState(false);
  const [running, setRunning] = useState(false);

  useEffect(() => {
    if (initialWorkflowName && graph.workflows.some((w) => w.name === initialWorkflowName)) {
      setActiveWfName(initialWorkflowName);
    }
  }, [initialWorkflowName, graph.workflows]);

  useEffect(() => {
    const found = graph.workflows.find((w) => w.name === activeWfName) ?? graph.workflows[0] ?? null;
    if (found) {
      setActiveWfName(found.name);
      setDraft(structuredClone(found));
      setSelectedNodeId(found.nodes[0]?.id ?? null);
      setSelectedFrameId(found.loop_frames[0]?.id ?? null);
    } else {
      setDraft(null);
    }
  }, [activeWfName, graph.workflows]);

  const { rfNodes, rfEdges } = useMemo(() => {
    if (!draft) return { rfNodes: [], rfEdges: [] };
    const positions = layoutWorkflow(draft);
    const frameByNode = new Map<string, LoopFrame>();
    for (const f of draft.loop_frames) {
      for (const nid of f.node_ids) {
        frameByNode.set(nid, f);
      }
    }

    const rfNodes: Node[] = draft.nodes.map((node) => {
      const pos = node.position || positions.get(node.id) || { x: 80, y: 80 };
      return {
        id: node.id,
        type: 'loopNode',
        position: pos,
        data: {
          node,
          selected: node.id === selectedNodeId,
          frameLabel: frameByNode.get(node.id)?.label,
        },
      };
    });

    const rfEdges: Edge[] = draft.edges.map((e) => ({
      id: e.id,
      source: e.from,
      target: e.to,
      label: e.label || undefined,
      animated: e.is_feedback,
      type: e.is_feedback ? 'smoothstep' : 'default',
      style: {
        stroke: e.is_feedback ? '#fb923c' : '#64748b',
        strokeWidth: e.is_feedback ? 2.2 : 1.6,
        strokeDasharray: e.is_feedback ? '6 4' : undefined,
      },
      markerEnd: {
        type: MarkerType.ArrowClosed,
        color: e.is_feedback ? '#fb923c' : '#64748b',
      },
    }));

    return { rfNodes, rfEdges };
  }, [draft, selectedNodeId]);

  const selectedNode = useMemo(
    () => draft?.nodes.find((n) => n.id === selectedNodeId) ?? null,
    [draft, selectedNodeId],
  );

  const selectedFrame = useMemo(
    () => draft?.loop_frames.find((f) => f.id === selectedFrameId) ?? draft?.loop_frames[0] ?? null,
    [draft, selectedFrameId],
  );

  const updateNode = (patch: Partial<LoopNode>) => {
    if (!draft || !selectedNodeId) return;
    setDraft({
      ...draft,
      nodes: draft.nodes.map((n) => (n.id === selectedNodeId ? { ...n, ...patch } : n)),
    });
  };

  const updateFrame = (patch: Partial<LoopFrame>) => {
    if (!draft || !selectedFrame) return;
    setDraft({
      ...draft,
      loop_frames: draft.loop_frames.map((f) =>
        f.id === selectedFrame.id ? { ...f, ...patch } : f,
      ),
    });
  };

  const addNode = (kind: LoopNodeKind, presetLabel?: string, presetCmd?: string, presetRef?: string) => {
    if (!draft) return;
    const id = `${kind.split('_')[0]}_${draft.nodes.length + 1}`;
    const newNode: LoopNode = {
      id,
      label: presetLabel || NODE_META[kind].label,
      kind,
      body: '',
      target_ref: presetRef ?? null,
      command: presetCmd ?? null,
      frame_id: selectedFrame?.id ?? null,
    };
    const prevNode = draft.nodes[draft.nodes.length - 1];
    const newEdges = prevNode
      ? [
          ...draft.edges,
          {
            id: `e-${prevNode.id}-${id}-${draft.edges.length}`,
            from: prevNode.id,
            to: id,
            label: null,
            is_feedback: false,
          },
        ]
      : draft.edges;
    setDraft({
      ...draft,
      nodes: [...draft.nodes, newNode],
      edges: newEdges,
    });
    setSelectedNodeId(id);
  };

  const deleteSelectedNode = () => {
    if (!draft || !selectedNodeId) return;
    setDraft({
      ...draft,
      nodes: draft.nodes.filter((n) => n.id !== selectedNodeId),
      edges: draft.edges.filter((e) => e.from !== selectedNodeId && e.to !== selectedNodeId),
      loop_frames: draft.loop_frames.map((f) => ({
        ...f,
        node_ids: f.node_ids.filter((id) => id !== selectedNodeId),
      })),
    });
    setSelectedNodeId(null);
  };

  const handleConnect = useCallback(
    (conn: Connection) => {
      if (!draft || !conn.source || !conn.target) return;
      const srcIdx = draft.nodes.findIndex((n) => n.id === conn.source);
      const dstIdx = draft.nodes.findIndex((n) => n.id === conn.target);
      const isFeedback = dstIdx <= srcIdx;
      setDraft({
        ...draft,
        edges: [
          ...draft.edges,
          {
            id: `e-${conn.source}-${conn.target}-${Date.now()}`,
            from: conn.source,
            to: conn.target,
            label: isFeedback ? 'retry' : null,
            is_feedback: isFeedback,
          },
        ],
      });
    },
    [draft],
  );

  const addLoopFrame = () => {
    if (!draft) return;
    const fid = `loop_${draft.loop_frames.length + 1}`;
    const newFrame: LoopFrame = {
      id: fid,
      label: t('loops.frame.defaultLabel'),
      node_ids: selectedNodeId ? [selectedNodeId] : [],
      max_iterations: 5,
      exit_condition: t('loops.frame.defaultExitCondition'),
      context_isolation: 'progress_ledger',
      progress_file: `.harness/progress/${draft.name}.md`,
      escalation_target: t('loops.frame.defaultEscalation'),
    };
    setDraft({ ...draft, loop_frames: [...draft.loop_frames, newFrame] });
    setSelectedFrameId(fid);
  };

  return (
    <div className="h-full flex overflow-hidden">
      {/* 左: ワークフロー一覧＋コンポーネントパレット */}
      <div className="w-60 border-r border-[#192030] bg-[#0c1018] flex flex-col shrink-0">
        <div className="p-3 border-b border-[#192030]">
          <div className="flex items-center justify-between mb-2">
            <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400">
              {t('loops.sidebarTitle')}
            </span>
            <button
              onClick={() => setShowTemplates((v) => !v)}
              className="px-2 py-0.5 rounded bg-amber-500/15 hover:bg-amber-500/25 text-amber-300 text-[11px] font-medium flex items-center gap-1"
            >
              <Plus className="w-3 h-3" />
              {t('loops.templateButton')}
            </button>
          </div>

          {showTemplates && (
            <div className="mb-2 p-2 rounded-lg bg-[#121826] border border-amber-500/30 space-y-1">
              <div className="text-[10px] text-amber-300 font-semibold mb-1">
                {t('loops.templatePickerTitle')}
              </div>
              {templates.map((tpl) => (
                <button
                  key={tpl.name}
                  onClick={() => {
                    setShowTemplates(false);
                    void onCreateFromTemplate(tpl);
                  }}
                  className="w-full text-left px-2 py-1.5 rounded hover:bg-[#1c2539] text-[11px] text-slate-200 block"
                >
                  <div className="font-medium">{tpl.name}</div>
                  <div className="text-[10px] text-slate-400 truncate">{tpl.description}</div>
                </button>
              ))}
            </div>
          )}

          <div className="space-y-1">
            {graph.workflows.map((wf) => (
              <button
                key={wf.id}
                onClick={() => setActiveWfName(wf.name)}
                className={`w-full text-left px-2.5 py-2 rounded-lg text-xs transition ${
                  wf.name === activeWfName
                    ? 'bg-amber-500/15 border border-amber-500/40 text-amber-200'
                    : 'hover:bg-[#141b29] text-slate-300 border border-transparent'
                }`}
              >
                <div className="flex items-center justify-between gap-1">
                  <span className="font-medium truncate flex items-center gap-1.5">
                    <GitBranch className="w-3.5 h-3.5 text-amber-400 shrink-0" />
                    {wf.name}
                  </span>
                  {wf.compiled_command_path && (
                    <span className="text-[9px] px-1 rounded bg-indigo-500/20 text-indigo-300 shrink-0">
                      CMD
                    </span>
                  )}
                </div>
                <div className="text-[10px] text-slate-500 mt-0.5">
                  {t('loops.stepSummary', { steps: wf.nodes.length, frames: wf.loop_frames.length })}
                </div>
              </button>
            ))}
          </div>
        </div>

        {/* コンポーネントパレット */}
        <div className="flex-1 overflow-y-auto p-3 space-y-3">
          <div>
            <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-400 mb-1.5">
              {t('loops.addNodeTitle')}
            </div>
            <div className="grid grid-cols-2 gap-1.5">
              {(
                [
                  'action_step',
                  'script_gate',
                  'skill_invoke',
                  'agent_delegate',
                  'critic_gate',
                  'human_gate',
                  'context_prime',
                  'end',
                ] as LoopNodeKind[]
              ).map((k) => {
                const m = NODE_META[k];
                const Icon = m.icon;
                return (
                  <button
                    key={k}
                    onClick={() => addNode(k)}
                    className="px-2 py-1.5 rounded-md bg-[#121826] hover:bg-[#1a2235] border border-[#1f293e] text-[10.5px] text-slate-300 flex items-center gap-1.5 truncate"
                  >
                    <Icon className={`w-3 h-3 shrink-0 ${m.badge}`} />
                    <span className="truncate">{m.label}</span>
                  </button>
                );
              })}
            </div>
          </div>

          {/* 検出済みプロジェクトスクリプトからのワンクリック追加 */}
          {graph.detected_scripts.length > 0 && (
            <div>
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-400 mb-1.5">
                {t('loops.detectedScriptsTitle')}
              </div>
              <div className="space-y-1">
                {graph.detected_scripts.map((s) => (
                  <button
                    key={`${s.source}-${s.name}`}
                    onClick={() => addNode('script_gate', `${s.command} green?`, s.command)}
                    className="w-full text-left px-2 py-1.5 rounded-md bg-[#111724] hover:bg-amber-500/10 border border-[#1e273b] hover:border-amber-500/40 text-[11px] font-mono text-amber-300 truncate"
                    title={t('loops.detectedScriptTooltip', { source: s.source })}
                  >
                    + $ {s.command}
                  </button>
                ))}
              </div>
            </div>
          )}

          {/* 既存スキル・エージェントのワンクリック追加 */}
          {graph.skills.length > 0 && (
            <div>
              <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-400 mb-1.5">
                {t('loops.addSkillTitle')}
              </div>
              <div className="space-y-1">
                {graph.skills.map((sk) => (
                  <button
                    key={sk.id}
                    onClick={() => addNode('skill_invoke', `skill: ${sk.name}`, undefined, sk.name)}
                    className="w-full text-left px-2 py-1 rounded-md bg-[#111724] hover:bg-emerald-500/10 border border-[#1e273b] text-[11px] text-emerald-300 truncate"
                  >
                    + {sk.name}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      </div>

      {/* 中央: ループグラフキャンバス */}
      <div className="flex-1 min-w-0 flex flex-col">
        {draft ? (
          <>
            <div className="px-4 py-2 border-b border-[#192030] bg-[#0c1018] flex items-center justify-between gap-2 shrink-0 flex-wrap">
              <div className="flex items-center gap-2 min-w-0">
                <span className="text-xs font-semibold text-amber-300 font-mono">{draft.name}</span>
                <span className="text-[11px] text-slate-400 truncate max-w-xs">
                  {draft.description}
                </span>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <label className="flex items-center gap-1.5 text-[11px] text-slate-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={executeGates}
                    onChange={(e) => setExecuteGates(e.target.checked)}
                    className="rounded border-slate-600"
                  />
                  {t('loops.executeGates')}
                </label>
                <button
                  disabled={running}
                  onClick={async () => {
                    setRunning(true);
                    try {
                      await onRunWorkflow(draft, executeGates);
                    } finally {
                      setRunning(false);
                    }
                  }}
                  className="px-2.5 py-1 rounded-md text-xs font-medium bg-[#1a2234] hover:bg-[#232e46] text-sky-300 border border-sky-500/30 flex items-center gap-1.5"
                >
                  <Play className="w-3.5 h-3.5" />
                  {running ? t('loops.running') : t('loops.dryRun')}
                </button>
                <button
                  onClick={() => onSaveWorkflow(draft)}
                  className="px-2.5 py-1 rounded-md text-xs font-medium bg-[#1a2234] hover:bg-[#232e46] text-slate-200 border border-[#2c3852] flex items-center gap-1.5"
                >
                  <Save className="w-3.5 h-3.5" />
                  {t('loops.save')}
                </button>
                <label className="flex items-center gap-1 text-[11px] text-slate-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={wireStopHook}
                    onChange={(e) => setWireStopHook(e.target.checked)}
                    className="rounded border-slate-600"
                  />
                  {t('loops.wireStopHook')}
                </label>
                <button
                  onClick={() =>
                    onCompileWorkflow(draft, {
                      save_workflow_md: true,
                      emit_slash_command: true,
                      emit_gate_script: true,
                      wire_stop_hook: wireStopHook,
                    })
                  }
                  className="px-3 py-1 rounded-md text-xs font-medium bg-amber-600 hover:bg-amber-500 text-white flex items-center gap-1.5"
                >
                  <Cpu className="w-3.5 h-3.5" />
                  {t('loops.compile')}
                </button>
              </div>
            </div>

            <div className="flex-1 min-h-0">
              <ReactFlow
                nodes={rfNodes}
                edges={rfEdges}
                nodeTypes={loopNodeTypes}
                onNodeClick={(_, n) => setSelectedNodeId(n.id)}
                onConnect={handleConnect}
                fitView
                fitViewOptions={{ padding: 0.16 }}
                proOptions={{ hideAttribution: true }}
              >
                <Background color="#1d2538" gap={20} size={1.2} />
                <Controls position="bottom-left" />
              </ReactFlow>
            </div>
          </>
        ) : (
          <div className="h-full flex flex-col items-center justify-center text-slate-400 gap-3">
            <GitBranch className="w-10 h-10 text-slate-600" />
            <div className="text-sm">{t('loops.emptyTitle')}</div>
            {templates[0] && (
              <button
                onClick={() => onCreateFromTemplate(templates[0])}
                className="px-4 py-2 rounded-lg bg-amber-600 hover:bg-amber-500 text-white text-xs font-medium"
              >
                {t('loops.createDefaultTemplate')}
              </button>
            )}
          </div>
        )}
      </div>

      {/* 右: 選択ノード＆Loop Frame 制御セマンティクス・インスペクタ */}
      {draft && (
        <div className="w-80 border-l border-[#192030] bg-[#0d111a] overflow-y-auto p-3.5 space-y-4 shrink-0">
          {/* Loop Frame 設定セクション */}
          <div className="rounded-xl bg-[#121724] border border-amber-500/30 p-3 space-y-2.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-1.5 text-xs font-semibold text-amber-300">
                <Repeat className="w-3.5 h-3.5" />
                {t('loops.frameTitle')}
              </div>
              <button
                onClick={addLoopFrame}
                className="text-[10.5px] px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300 hover:bg-amber-500/25"
              >
                {t('loops.addFrame')}
              </button>
            </div>

            {selectedFrame ? (
              <div className="space-y-2 text-xs">
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.frame.name')}</label>
                  <input
                    value={selectedFrame.label}
                    onChange={(e) => updateFrame({ label: e.target.value })}
                    className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-slate-100 text-xs"
                  />
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <div>
                    <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.frame.maxIterations')}</label>
                    <input
                      type="number"
                      min={1}
                      max={30}
                      value={selectedFrame.max_iterations}
                      onChange={(e) =>
                        updateFrame({ max_iterations: Math.max(1, Number(e.target.value) || 1) })
                      }
                      className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] font-mono text-amber-300 text-xs"
                    />
                  </div>
                  <div>
                    <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.frame.contextIsolation')}</label>
                    <select
                      value={selectedFrame.context_isolation}
                      onChange={(e) =>
                        updateFrame({ context_isolation: e.target.value as ContextIsolationMode })
                      }
                      className="w-full px-2 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-slate-100 text-[11px]"
                    >
                      <option value="progress_ledger">{t('loops.frame.isolation.progressLedger')}</option>
                      <option value="fresh_subagent">{t('loops.frame.isolation.freshSubagent')}</option>
                      <option value="shared_window">{t('loops.frame.isolation.sharedWindow')}</option>
                    </select>
                  </div>
                </div>
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.frame.exitCondition')}</label>
                  <input
                    value={selectedFrame.exit_condition}
                    onChange={(e) => updateFrame({ exit_condition: e.target.value })}
                    className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-slate-100 text-xs"
                  />
                </div>
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.frame.progressFile')}</label>
                  <input
                    value={selectedFrame.progress_file}
                    onChange={(e) => updateFrame({ progress_file: e.target.value })}
                    className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] font-mono text-[11px] text-sky-300"
                  />
                </div>
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.frame.escalation')}</label>
                  <input
                    value={selectedFrame.escalation_target}
                    onChange={(e) => updateFrame({ escalation_target: e.target.value })}
                    className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-slate-100 text-xs"
                  />
                </div>
              </div>
            ) : (
              <div className="text-[11px] text-slate-400">
                {t('loops.frame.empty')}
              </div>
            )}
          </div>

          {/* 選択ノード設定セクション */}
          {selectedNode && (
            <div className="rounded-xl bg-[#121724] border border-[#222c42] p-3 space-y-2.5">
              <div className="flex items-center justify-between">
                <div className="text-xs font-semibold text-slate-100 flex items-center gap-1.5">
                  <FileCode2 className="w-3.5 h-3.5 text-indigo-400" />
                  {t('loops.node.editTitle')} <span className="font-mono text-indigo-300">{selectedNode.id}</span>
                </div>
                <button
                  onClick={deleteSelectedNode}
                  className="p-1 rounded hover:bg-rose-500/20 text-slate-400 hover:text-rose-300"
                  title={t('loops.node.deleteTooltip')}
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>

              <div>
                <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.node.kind')}</label>
                <select
                  value={selectedNode.kind}
                  onChange={(e) => updateNode({ kind: e.target.value as LoopNodeKind })}
                  className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-xs text-slate-100"
                >
                  {Object.entries(NODE_META).map(([k, v]) => (
                    <option key={k} value={k}>
                      {v.label}
                    </option>
                  ))}
                </select>
              </div>

              <div>
                <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.node.label')}</label>
                <input
                  value={selectedNode.label}
                  onChange={(e) => updateNode({ label: e.target.value })}
                  className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-xs text-slate-100"
                />
              </div>

              {selectedNode.kind === 'script_gate' && (
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-0.5">
                    {t('loops.node.command')}
                  </label>
                  <input
                    value={selectedNode.command || ''}
                    onChange={(e) => updateNode({ command: e.target.value })}
                    placeholder="pnpm lint && pnpm test"
                    className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-amber-500/40 font-mono text-xs text-amber-300"
                  />
                </div>
              )}

              {(selectedNode.kind === 'skill_invoke' ||
                selectedNode.kind === 'agent_delegate' ||
                selectedNode.kind === 'critic_gate' ||
                selectedNode.kind === 'context_prime') && (
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.node.targetRef')}</label>
                  <input
                    value={selectedNode.target_ref || ''}
                    onChange={(e) => updateNode({ target_ref: e.target.value })}
                    placeholder="write-tests / reviewer / AGENTS.md"
                    className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] font-mono text-xs text-emerald-300"
                  />
                </div>
              )}

              <div>
                <label className="text-[10.5px] text-slate-400 block mb-0.5">{t('loops.node.body')}</label>
                <textarea
                  rows={5}
                  value={selectedNode.body}
                  onChange={(e) => updateNode({ body: e.target.value })}
                  className="w-full px-2.5 py-1.5 rounded bg-[#0a0e17] border border-[#232d42] text-xs text-slate-200 leading-relaxed resize-y"
                />
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
