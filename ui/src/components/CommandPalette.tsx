import { useEffect, useMemo, useState } from 'react';
import {
  Bot,
  FileCode2,
  GitBranch,
  Layers,
  Package,
  Plug,
  Plus,
  Search,
  Shield,
  Terminal,
  X,
} from 'lucide-react';
import type { HarnessGraph, HookStage, StudioView } from '../types';
import { useI18n } from '../i18n';

interface CommandPaletteProps {
  open: boolean;
  initialMode?: 'search' | 'create';
  onClose: () => void;
  graph: HarnessGraph | null;
  onSelectNode: (nodeId: string, view?: StudioView) => void;
  onSwitchView: (view: StudioView) => void;
  onCreateAsset: (payload: {
    kind: string;
    name: string;
    description: string;
    template_id?: string;
    stage?: HookStage;
    matcher?: string;
  }) => Promise<void>;
}

export function CommandPalette({
  open,
  initialMode = 'search',
  onClose,
  graph,
  onSelectNode,
  onSwitchView,
  onCreateAsset,
}: CommandPaletteProps) {
  const { t } = useI18n();
  const [mode, setMode] = useState<'search' | 'create'>(initialMode);
  const [query, setQuery] = useState('');
  const [kind, setKind] = useState('skill');
  const [name, setName] = useState('');
  const [description, setDescription] = useState('');
  const [templateId, setTemplateId] = useState('feature-tdd-loop');
  const [stage, setStage] = useState<HookStage>('PreToolUse');
  const [matcher, setMatcher] = useState('Edit|Write');
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (open) {
      setMode(initialMode);
      setQuery('');
      setName('');
      setDescription('');
    }
  }, [open, initialMode]);

  const items = useMemo(() => {
    if (!graph) return [];
    const list: Array<{ id: string; label: string; sub: string; badge: string; view: StudioView }> = [
      { id: '__v_topology', label: t('palette.view.topology'), sub: 'View 1', badge: 'View', view: 'topology' },
      { id: '__v_doctor', label: t('palette.view.doctor'), sub: 'View 2 · harness-doctor', badge: 'View', view: 'doctor' },
      { id: '__v_loops', label: t('palette.view.loops'), sub: 'View 3', badge: 'View', view: 'loops' },
      { id: '__v_context', label: t('palette.view.context'), sub: 'View 4', badge: 'View', view: 'context' },
      { id: '__v_mcp', label: t('nav.mcp.label'), sub: 'View 5 · MCP Sync', badge: 'View', view: 'mcp' },
      { id: '__v_guardrails', label: t('palette.view.guardrails'), sub: 'View 6', badge: 'View', view: 'guardrails' },
      { id: '__v_lab', label: t('palette.view.lab'), sub: 'View 7', badge: 'View', view: 'lab' },
      { id: '__v_spec', label: t('palette.view.spec'), sub: 'View 8 · meta-lang', badge: 'View', view: 'spec' },
      { id: '__v_prose', label: t('palette.view.prose'), sub: 'View 9 · rubicon', badge: 'View', view: 'prose' },
    ];
    for (const node of graph.topology_nodes) {
      const view: StudioView =
        node.entity_kind === 'workflow'
          ? 'loops'
          : node.entity_kind === 'hook'
          ? 'guardrails'
          : node.entity_kind === 'context' || node.entity_kind === 'skill' || node.entity_kind === 'agent'
          ? 'context'
          : 'topology';
      list.push({
        id: node.id,
        label: node.label,
        sub: node.subtitle || node.rel_path || '',
        badge: node.entity_kind,
        view,
      });
    }
    const q = query.trim().toLowerCase();
    if (!q) return list.slice(0, 14);
    return list.filter(
      (i) =>
        i.label.toLowerCase().includes(q) ||
        i.sub.toLowerCase().includes(q) ||
        i.badge.toLowerCase().includes(q),
    );
  }, [graph, query, t]);

  if (!open) return null;

  const submitCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim()) return;
    setBusy(true);
    try {
      await onCreateAsset({
        kind,
        name: name.trim(),
        description: description.trim(),
        template_id: kind === 'workflow' ? templateId : undefined,
        stage: kind === 'hook' ? stage : undefined,
        matcher: kind === 'hook' ? matcher : undefined,
      });
      onClose();
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-[2px] flex items-start justify-center pt-20 px-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl rounded-xl bg-[#101521] border border-[#28334c] shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        {/* モード切替タブ */}
        <div className="flex items-center justify-between px-3 py-2 border-b border-[#1d2538]">
          <div className="flex items-center gap-1">
            <button
              onClick={() => setMode('search')}
              className={`px-2.5 py-1 rounded-md text-xs font-medium flex items-center gap-1.5 ${
                mode === 'search' ? 'bg-indigo-600 text-white' : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              <Search className="w-3.5 h-3.5" />
              {t('palette.tab.search')}
            </button>
            <button
              onClick={() => setMode('create')}
              className={`px-2.5 py-1 rounded-md text-xs font-medium flex items-center gap-1.5 ${
                mode === 'create' ? 'bg-emerald-600 text-white' : 'text-slate-400 hover:text-slate-200'
              }`}
            >
              <Plus className="w-3.5 h-3.5" />
              {t('palette.tab.create')}
            </button>
          </div>
          <button onClick={onClose} className="p-1 text-slate-400 hover:text-slate-200">
            <X className="w-4 h-4" />
          </button>
        </div>

        {mode === 'search' ? (
          <div>
            <div className="px-3 py-2.5 border-b border-[#192030] flex items-center gap-2">
              <Search className="w-4 h-4 text-slate-400" />
              <input
                autoFocus
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={t('palette.searchPlaceholder')}
                className="w-full bg-transparent text-sm text-slate-100 placeholder:text-slate-500 focus:outline-none"
              />
            </div>
            <div className="max-h-80 overflow-y-auto p-1.5">
              {items.map((item) => (
                <button
                  key={item.id}
                  onClick={() => {
                    if (item.id.startsWith('__v_')) {
                      onSwitchView(item.view);
                    } else {
                      onSelectNode(item.id, item.view);
                    }
                    onClose();
                  }}
                  className="w-full text-left px-3 py-2 rounded-lg hover:bg-[#1a2234] flex items-center justify-between gap-2 transition"
                >
                  <div className="min-w-0">
                    <div className="text-xs font-medium text-slate-100 truncate">{item.label}</div>
                    <div className="text-[11px] text-slate-400 truncate">{item.sub}</div>
                  </div>
                  <span className="px-2 py-0.5 rounded bg-[#1d263b] text-[10px] font-mono text-slate-300 shrink-0">
                    {item.badge}
                  </span>
                </button>
              ))}
            </div>
          </div>
        ) : (
          <form onSubmit={submitCreate} className="p-4 space-y-3">
            <div className="grid grid-cols-4 gap-1.5">
              {[
                { id: 'skill', label: 'Skill Bundle', icon: Package },
                { id: 'workflow', label: 'Loop Graph', icon: GitBranch },
                { id: 'agent', label: 'Subagent', icon: Bot },
                { id: 'hook', label: 'Hook', icon: Shield },
                { id: 'context', label: 'Rule / Context', icon: Layers },
                { id: 'command', label: 'Command', icon: Terminal },
                { id: 'mcp', label: 'MCP Server', icon: Plug },
              ].map((opt) => {
                const Icon = opt.icon;
                return (
                  <button
                    type="button"
                    key={opt.id}
                    onClick={() => setKind(opt.id)}
                    className={`px-2 py-2 rounded-lg border text-xs flex flex-col items-center gap-1 transition ${
                      kind === opt.id
                        ? 'bg-emerald-500/15 border-emerald-500/60 text-emerald-200'
                        : 'bg-[#141a28] border-[#212b40] text-slate-400 hover:text-slate-200'
                    }`}
                  >
                    <Icon className="w-4 h-4" />
                    <span className="text-[11px]">{opt.label}</span>
                  </button>
                );
              })}
            </div>

            <div>
              <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.name')}</label>
              <input
                autoFocus
                required
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={
                  kind === 'skill'
                    ? 'e.g. api-contract-check'
                    : kind === 'workflow'
                    ? 'e.g. security-fix-loop'
                    : 'e.g. security-auditor'
                }
                className="w-full px-3 py-2 rounded-lg bg-[#0b0f18] border border-[#242e45] text-xs font-mono text-slate-100 focus:outline-none focus:border-indigo-500"
              />
            </div>

            <div>
              <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.description')}</label>
              <input
                value={description}
                onChange={(e) => setDescription(e.target.value)}
                placeholder={t('palette.field.descriptionPlaceholder')}
                className="w-full px-3 py-2 rounded-lg bg-[#0b0f18] border border-[#242e45] text-xs text-slate-100 focus:outline-none focus:border-indigo-500"
              />
            </div>

            {kind === 'workflow' && (
              <div>
                <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.template')}</label>
                <select
                  value={templateId}
                  onChange={(e) => setTemplateId(e.target.value)}
                  className="w-full px-3 py-2 rounded-lg bg-[#0b0f18] border border-[#242e45] text-xs text-slate-100"
                >
                  <option value="feature-tdd-loop">{t('palette.template.featureTdd')}</option>
                  <option value="ci-auto-repair">{t('palette.template.ciRepair')}</option>
                  <option value="safe-db-migration">{t('palette.template.dbMigration')}</option>
                  <option value="multi-agent-spec-to-pr">{t('palette.template.specToPr')}</option>
                </select>
              </div>
            )}

            {kind === 'hook' && (
              <div className="grid grid-cols-2 gap-2">
                <div>
                  <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.stage')}</label>
                  <select
                    value={stage}
                    onChange={(e) => setStage(e.target.value as HookStage)}
                    className="w-full px-3 py-2 rounded-lg bg-[#0b0f18] border border-[#242e45] text-xs text-slate-100"
                  >
                    <option value="PreToolUse">{t('palette.stage.preToolUse')}</option>
                    <option value="PostToolUse">{t('palette.stage.postToolUse')}</option>
                    <option value="Stop">{t('palette.stage.stop')}</option>
                    <option value="SubagentStop">SubagentStop</option>
                    <option value="UserPromptSubmit">UserPromptSubmit</option>
                    <option value="SessionStart">SessionStart</option>
                  </select>
                </div>
                <div>
                  <label className="block text-[11px] text-slate-400 mb-1">{t('palette.field.matcher')}</label>
                  <input
                    value={matcher}
                    onChange={(e) => setMatcher(e.target.value)}
                    placeholder="Edit|Write|Bash"
                    className="w-full px-3 py-2 rounded-lg bg-[#0b0f18] border border-[#242e45] text-xs font-mono text-slate-100"
                  />
                </div>
              </div>
            )}

            <div className="flex items-center justify-end gap-2 pt-2">
              <button
                type="button"
                onClick={onClose}
                className="px-3 py-1.5 rounded-lg text-xs text-slate-400 hover:text-slate-200"
              >
                {t('palette.cancel')}
              </button>
              <button
                type="submit"
                disabled={busy || !name.trim()}
                className="px-4 py-1.5 rounded-lg text-xs font-medium bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-white flex items-center gap-1.5"
              >
                <FileCode2 className="w-3.5 h-3.5" />
                {busy ? t('palette.generating') : t('palette.generateDiff')}
              </button>
            </div>
          </form>
        )}
      </div>
    </div>
  );
}
