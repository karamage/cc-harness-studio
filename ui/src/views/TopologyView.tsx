import { useCallback, useMemo, useState } from 'react';
import {
  ReactFlow,
  Background,
  Controls,
  MiniMap,
  Handle,
  Position,
  MarkerType,
  type Node,
  type Edge,
  type Connection,
  type NodeProps,
} from '@xyflow/react';
import {
  AlertOctagon,
  AlertTriangle,
  Bot,
  FileWarning,
  GitBranch,
  Layers,
  Package,
  Plug,
  Plus,
  Shield,
  Sparkles,
  Terminal,
} from 'lucide-react';
import type { HarnessGraph, TopologyLane, TopologyNode } from '../types';
import { useI18n, type MessageKey } from '../i18n';

const LANES: Array<{ key: TopologyLane; titleKey: MessageKey; subtitleKey: MessageKey; color: string }> = [
  {
    key: 'context_hierarchy',
    titleKey: 'topology.lane.context_hierarchy.title',
    subtitleKey: 'topology.lane.context_hierarchy.subtitle',
    color: '#38bdf8',
  },
  {
    key: 'entrypoints',
    titleKey: 'topology.lane.entrypoints.title',
    subtitleKey: 'topology.lane.entrypoints.subtitle',
    color: '#818cf8',
  },
  {
    key: 'agents_and_workflows',
    titleKey: 'topology.lane.agents_and_workflows.title',
    subtitleKey: 'topology.lane.agents_and_workflows.subtitle',
    color: '#fbbf24',
  },
  {
    key: 'skill_bundles',
    titleKey: 'topology.lane.skill_bundles.title',
    subtitleKey: 'topology.lane.skill_bundles.subtitle',
    color: '#34d399',
  },
  {
    key: 'guardrails_and_mcp',
    titleKey: 'topology.lane.guardrails_and_mcp.title',
    subtitleKey: 'topology.lane.guardrails_and_mcp.subtitle',
    color: '#fb7185',
  },
];

const ACCENT_BY_KIND: Record<string, { border: string; bg: string; dot: string; text: string }> = {
  context: { border: 'border-sky-500/40', bg: 'bg-sky-500/10', dot: '#38bdf8', text: 'text-sky-300' },
  broken_import: { border: 'border-rose-500/70', bg: 'bg-rose-500/15', dot: '#fb7185', text: 'text-rose-300' },
  command: { border: 'border-indigo-500/40', bg: 'bg-indigo-500/10', dot: '#818cf8', text: 'text-indigo-300' },
  workflow: { border: 'border-amber-500/45', bg: 'bg-amber-500/10', dot: '#fbbf24', text: 'text-amber-300' },
  agent: { border: 'border-violet-500/45', bg: 'bg-violet-500/10', dot: '#a78bfa', text: 'text-violet-300' },
  skill: { border: 'border-emerald-500/45', bg: 'bg-emerald-500/10', dot: '#34d399', text: 'text-emerald-300' },
  hook: { border: 'border-rose-500/45', bg: 'bg-rose-500/10', dot: '#fb7185', text: 'text-rose-300' },
  mcp: { border: 'border-cyan-500/45', bg: 'bg-cyan-500/10', dot: '#22d3ee', text: 'text-cyan-300' },
};

function kindIcon(kind: string) {
  switch (kind) {
    case 'context':
      return <Layers className="w-3.5 h-3.5 text-sky-400" />;
    case 'broken_import':
      return <FileWarning className="w-3.5 h-3.5 text-rose-400" />;
    case 'command':
      return <Terminal className="w-3.5 h-3.5 text-indigo-400" />;
    case 'workflow':
      return <GitBranch className="w-3.5 h-3.5 text-amber-400" />;
    case 'agent':
      return <Bot className="w-3.5 h-3.5 text-violet-400" />;
    case 'skill':
      return <Package className="w-3.5 h-3.5 text-emerald-400" />;
    case 'hook':
      return <Shield className="w-3.5 h-3.5 text-rose-400" />;
    case 'mcp':
      return <Plug className="w-3.5 h-3.5 text-cyan-400" />;
    default:
      return <Sparkles className="w-3.5 h-3.5 text-slate-400" />;
  }
}

function badgeToneClass(tone: string) {
  switch (tone) {
    case 'sky':
      return 'bg-sky-500/15 text-sky-300 border-sky-500/30';
    case 'indigo':
      return 'bg-indigo-500/15 text-indigo-300 border-indigo-500/30';
    case 'amber':
      return 'bg-amber-500/15 text-amber-300 border-amber-500/30';
    case 'violet':
      return 'bg-violet-500/15 text-violet-300 border-violet-500/30';
    case 'emerald':
      return 'bg-emerald-500/15 text-emerald-300 border-emerald-500/30';
    case 'rose':
      return 'bg-rose-500/20 text-rose-300 border-rose-500/40';
    case 'cyan':
      return 'bg-cyan-500/15 text-cyan-300 border-cyan-500/30';
    default:
      return 'bg-slate-800/80 text-slate-300 border-slate-700';
  }
}

interface TopoNodeData extends Record<string, unknown> {
  item: TopologyNode;
  selected: boolean;
}

function HarnessNodeCard({ data }: NodeProps<Node<TopoNodeData>>) {
  const { item, selected } = data;
  const accent = ACCENT_BY_KIND[item.entity_kind] ?? ACCENT_BY_KIND.context;

  return (
    <div
      className={`w-[248px] rounded-xl bg-[#121723] border transition-all shadow-lg ${
        selected
          ? 'border-indigo-400 ring-2 ring-indigo-500/30'
          : item.diagnostic_severity === 'blocker'
          ? 'border-rose-500/75'
          : item.diagnostic_severity === 'warning'
          ? 'border-amber-500/60'
          : accent.border
      }`}
    >
      <Handle
        type="target"
        position={Position.Left}
        className="!w-2.5 !h-2.5 !bg-[#1e293b] !border-2 !border-slate-400 hover:!border-indigo-400"
      />
      <div className="px-3 py-2.5">
        <div className="flex items-start justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <div className={`p-1.5 rounded-lg ${accent.bg} shrink-0`}>{kindIcon(item.entity_kind)}</div>
            <div className="min-w-0">
              <div className="text-[12.5px] font-semibold text-slate-100 leading-tight break-words">
                {item.label}
              </div>
              {item.subtitle && (
                <div className="text-[10.5px] text-slate-400 truncate mt-0.5 font-mono">
                  {item.subtitle}
                </div>
              )}
            </div>
          </div>
          {item.diagnostic_severity === 'blocker' && (
            <AlertOctagon className="w-4 h-4 text-rose-400 shrink-0" />
          )}
          {item.diagnostic_severity === 'warning' && (
            <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0" />
          )}
        </div>

        {item.badges.length > 0 && (
          <div className="flex flex-wrap gap-1 mt-2">
            {item.badges.map((b, i) => (
              <span
                key={i}
                className={`px-1.5 py-0.5 rounded border text-[10px] font-medium leading-none ${badgeToneClass(
                  b.tone,
                )}`}
              >
                {b.text}
              </span>
            ))}
          </div>
        )}
      </div>
      <Handle
        type="source"
        position={Position.Right}
        className="!w-2.5 !h-2.5 !bg-[#1e293b] !border-2 !border-slate-400 hover:!border-emerald-400"
      />
    </div>
  );
}

function LaneHeaderNode({ data }: NodeProps<Node<{ title: string; subtitle: string; color: string; count: number }>>) {
  return (
    <div className="w-[248px] px-3 py-2 rounded-lg bg-[#0d121d]/90 border border-[#1d2638] pointer-events-none select-none">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <span className="w-2 h-2 rounded-full" style={{ backgroundColor: data.color }} />
          <span className="text-xs font-semibold text-slate-200">{data.title}</span>
        </div>
        <span className="text-[10px] font-mono text-slate-400 px-1.5 py-0.5 rounded bg-[#161e30]">
          {data.count}
        </span>
      </div>
      <div className="text-[10px] text-slate-500 mt-0.5">{data.subtitle}</div>
    </div>
  );
}

const nodeTypes = {
  harness: HarnessNodeCard,
  laneHeader: LaneHeaderNode,
};

interface TopologyViewProps {
  graph: HarnessGraph;
  selectedNodeId: string | null;
  onSelectNode: (nodeId: string | null) => void;
  onWireNodes: (sourceId: string, targetId: string) => Promise<void>;
  onOpenQuickCreate: () => void;
}

export function TopologyView({
  graph,
  selectedNodeId,
  onSelectNode,
  onWireNodes,
  onOpenQuickCreate,
}: TopologyViewProps) {
  const { t } = useI18n();
  const [onlyProblems, setOnlyProblems] = useState(false);

  const { nodes, edges } = useMemo(() => {
    const filtered = onlyProblems
      ? graph.topology_nodes.filter((n) => n.diagnostic_severity !== null)
      : graph.topology_nodes;

    const visibleIds = new Set(filtered.map((n) => n.id));
    const rfNodes: Node[] = [];

    const colWidth = 310;
    const rowHeight = 136;

    LANES.forEach((lane, colIdx) => {
      const laneNodes = filtered.filter((n) => n.lane === lane.key);
      const x = 32 + colIdx * colWidth;

      rfNodes.push({
        id: `lane-hdr-${lane.key}`,
        type: 'laneHeader',
        position: { x, y: 18 },
        draggable: false,
        selectable: false,
        data: {
          title: t(lane.titleKey),
          subtitle: t(lane.subtitleKey),
          color: lane.color,
          count: laneNodes.length,
        },
      });

      laneNodes.forEach((item, rowIdx) => {
        rfNodes.push({
          id: item.id,
          type: 'harness',
          position: { x, y: 92 + rowIdx * rowHeight },
          data: {
            item,
            selected: item.id === selectedNodeId,
          },
        });
      });
    });

    const rfEdges: Edge[] = graph.topology_edges
      .filter((e) => visibleIds.has(e.source) && visibleIds.has(e.target))
      .map((e) => {
        const stroke = e.broken
          ? '#fb7185'
          : e.kind === 'imports'
          ? '#38bdf8'
          : e.kind === 'context_ref'
          ? '#60a5fa'
          : e.kind === 'invokes_skill'
          ? '#34d399'
          : e.kind === 'delegates_agent'
          ? '#a78bfa'
          : e.kind === 'enforces_hook'
          ? '#fb7185'
          : e.kind === 'uses_mcp'
          ? '#22d3ee'
          : '#818cf8';
        return {
          id: e.id,
          source: e.source,
          target: e.target,
          label: e.label,
          animated: e.broken || e.kind === 'enforces_hook',
          style: {
            stroke,
            strokeWidth: e.broken ? 2.2 : 1.6,
            strokeDasharray: e.broken ? '5 4' : e.kind === 'context_ref' ? '3 3' : undefined,
          },
          markerEnd: {
            type: MarkerType.ArrowClosed,
            color: stroke,
            width: 15,
            height: 15,
          },
        };
      });

    return { nodes: rfNodes, edges: rfEdges };
  }, [graph, selectedNodeId, onlyProblems, t]);

  const handleConnect = useCallback(
    (conn: Connection) => {
      if (conn.source && conn.target) {
        void onWireNodes(conn.source, conn.target);
      }
    },
    [onWireNodes],
  );

  const problemCount = graph.topology_nodes.filter((n) => n.diagnostic_severity !== null).length;

  return (
    <div className="h-full w-full relative flex flex-col">
      {/* キャンバス上部フローティングツールバー */}
      <div className="px-4 py-2 border-b border-[#192030] bg-[#0c1018]/90 flex items-center justify-between gap-3 shrink-0">
        <div className="flex items-center gap-2 text-xs">
          <span className="font-semibold text-slate-100">{t('topology.title')}</span>
          <span className="text-slate-500">|</span>
          <span className="text-slate-400">{t('topology.hint')}</span>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={() => setOnlyProblems((v) => !v)}
            className={`px-2.5 py-1 rounded-md text-xs font-medium border transition flex items-center gap-1.5 ${
              onlyProblems
                ? 'bg-rose-500/20 border-rose-500/50 text-rose-200'
                : 'bg-[#141a28] border-[#232d42] text-slate-300 hover:text-white'
            }`}
          >
            <AlertTriangle className="w-3.5 h-3.5 text-amber-400" />
            {t('topology.onlyProblems', { count: problemCount })}
          </button>
          <button
            onClick={onOpenQuickCreate}
            className="px-3 py-1 rounded-md text-xs font-medium bg-indigo-600 hover:bg-indigo-500 text-white flex items-center gap-1.5 transition"
          >
            <Plus className="w-3.5 h-3.5" />
            {t('topology.addNode')}
          </button>
        </div>
      </div>

      {/* XYFlow キャンバス */}
      <div className="flex-1 min-h-0">
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          onNodeClick={(_, node) => {
            if (!node.id.startsWith('lane-hdr-')) {
              onSelectNode(node.id);
            }
          }}
          onPaneClick={() => onSelectNode(null)}
          onConnect={handleConnect}
          fitView
          fitViewOptions={{ padding: 0.14 }}
          minZoom={0.15}
          maxZoom={1.6}
          proOptions={{ hideAttribution: true }}
        >
          <Background color="#1d2538" gap={20} size={1.2} />
          <Controls position="bottom-left" />
          <MiniMap
            position="bottom-right"
            nodeColor={(n) => {
              const kind = (n.data as TopoNodeData | undefined)?.item?.entity_kind;
              return (kind && ACCENT_BY_KIND[kind]?.dot) || '#334155';
            }}
            maskColor="rgba(9, 11, 16, 0.72)"
          />
        </ReactFlow>
      </div>
    </div>
  );
}
