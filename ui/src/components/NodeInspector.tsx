import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  Bot,
  ExternalLink,
  FileCode2,
  GitBranch,
  Layers,
  Package,
  Plug,
  Save,
  Shield,
  Terminal,
  X,
} from 'lucide-react';
import type { HarnessGraph, StudioView } from '../types';
import { useI18n } from '../i18n';
import { CodeEditor } from './CodeEditor';

interface NodeInspectorProps {
  graph: HarnessGraph;
  nodeId: string | null;
  focusLine?: number | null;
  onClose: () => void;
  onPreviewFileEdit: (relPath: string, content: string, title?: string) => Promise<void>;
  onJumpToView: (view: StudioView, focusId?: string) => void;
}

export function NodeInspector({
  graph,
  nodeId,
  focusLine,
  onClose,
  onPreviewFileEdit,
  onJumpToView,
}: NodeInspectorProps) {
  const { t } = useI18n();
  const [editorVal, setEditorVal] = useState('');
  const [activePath, setActivePath] = useState<string | null>(null);
  const [activeLang, setActiveLang] = useState('markdown');

  const topoNode = graph.topology_nodes.find((n) => n.id === nodeId) ?? null;
  const ctx = graph.contexts.find((c) => c.id === nodeId) ?? null;
  const skill = graph.skills.find((s) => s.id === nodeId) ?? null;
  const agent = graph.agents.find((a) => a.id === nodeId) ?? null;
  const cmd = graph.commands.find((c) => c.id === nodeId) ?? null;
  const wf = graph.workflows.find((w) => w.id === nodeId) ?? null;
  const hook = graph.hooks.find((h) => h.id === nodeId) ?? null;
  const mcp = graph.mcps.find((m) => m.id === nodeId) ?? null;

  useEffect(() => {
    if (ctx) {
      setActivePath(ctx.rel_path);
      setEditorVal(ctx.content);
      setActiveLang('markdown');
    } else if (skill) {
      setActivePath(skill.skill_md_path);
      setEditorVal(skill.raw_content);
      setActiveLang('markdown');
    } else if (agent) {
      setActivePath(agent.rel_path);
      setEditorVal(agent.raw_content);
      setActiveLang('markdown');
    } else if (cmd) {
      setActivePath(cmd.rel_path);
      setEditorVal(cmd.raw_content);
      setActiveLang('markdown');
    } else if (wf) {
      setActivePath(wf.rel_path);
      setEditorVal(wf.raw_content);
      setActiveLang('markdown');
    } else {
      setActivePath(null);
      setEditorVal('');
    }
  }, [nodeId, graph.scanned_at]);

  if (!nodeId || !topoNode) {
    return (
      <div className="w-80 border-l border-[#192030] bg-[#0c1018] p-4 flex flex-col justify-between shrink-0">
        <div className="space-y-3">
          <div className="text-xs font-semibold text-slate-200">{t('inspector.summaryTitle')}</div>
          <div className="grid grid-cols-2 gap-2">
            {[
              { label: t('inspector.stat.contexts'), val: graph.contexts.length, color: 'text-sky-300' },
              { label: t('inspector.stat.skills'), val: graph.skills.length, color: 'text-emerald-300' },
              { label: t('inspector.stat.agents'), val: graph.agents.length, color: 'text-violet-300' },
              { label: t('inspector.stat.workflows'), val: graph.workflows.length, color: 'text-amber-300' },
              { label: t('inspector.stat.hooks'), val: graph.hooks.length, color: 'text-rose-300' },
              { label: t('inspector.stat.mcps'), val: graph.mcps.length, color: 'text-cyan-300' },
            ].map((s) => (
              <div
                key={s.label}
                className="p-2.5 rounded-lg bg-[#111624] border border-[#1e273c]"
              >
                <div className="text-[10.5px] text-slate-400">{s.label}</div>
                <div className={`text-lg font-mono font-semibold ${s.color}`}>{s.val}</div>
              </div>
            ))}
          </div>
          <p className="text-[11px] text-slate-400 leading-relaxed">
            {t('inspector.emptyHint')}
          </p>
        </div>

        <div className="p-3 rounded-lg bg-[#111624] border border-[#1e273c] text-[11px] text-slate-400 space-y-1">
          <div className="font-semibold text-slate-200">{t('inspector.shortcutsTitle')}</div>
          <div className="flex justify-between">
            <span>{t('inspector.shortcut.palette')}</span>
            <kbd className="px-1.5 rounded bg-[#1b2438] font-mono text-slate-200">Cmd+K</kbd>
          </div>
          <div className="flex justify-between">
            <span>{t('inspector.shortcut.diff')}</span>
            <kbd className="px-1.5 rounded bg-[#1b2438] font-mono text-slate-200">Cmd+S</kbd>
          </div>
        </div>
      </div>
    );
  }

  const nodeDiags = graph.diagnostics.filter((d) => d.target_node_id === nodeId);

  return (
    <div className="w-[390px] border-l border-[#192030] bg-[#0d111a] flex flex-col shrink-0 overflow-hidden">
      {/* ヘッダー */}
      <div className="px-3.5 py-2.5 border-b border-[#192030] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 min-w-0">
          {ctx && <Layers className="w-4 h-4 text-sky-400 shrink-0" />}
          {skill && <Package className="w-4 h-4 text-emerald-400 shrink-0" />}
          {agent && <Bot className="w-4 h-4 text-violet-400 shrink-0" />}
          {cmd && <Terminal className="w-4 h-4 text-indigo-400 shrink-0" />}
          {wf && <GitBranch className="w-4 h-4 text-amber-400 shrink-0" />}
          {hook && <Shield className="w-4 h-4 text-rose-400 shrink-0" />}
          {mcp && <Plug className="w-4 h-4 text-cyan-400 shrink-0" />}
          <div className="min-w-0">
            <div className="text-xs font-semibold text-slate-100 truncate">{topoNode.label}</div>
            {topoNode.rel_path && (
              <div className="text-[10.5px] font-mono text-slate-400 truncate">
                {topoNode.rel_path}
              </div>
            )}
          </div>
        </div>
        <button onClick={onClose} className="p-1 text-slate-400 hover:text-slate-200">
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* 構造化メタ情報＋専用ビューへのジャンプ */}
      <div className="p-3 border-b border-[#192030] space-y-2.5 overflow-y-auto max-h-56 shrink-0">
        {nodeDiags.map((d) => (
          <div
            key={d.id}
            className="p-2 rounded-lg bg-rose-500/12 border border-rose-500/40 text-[11px] text-rose-200 flex items-start gap-2"
          >
            <AlertTriangle className="w-3.5 h-3.5 text-rose-400 shrink-0 mt-0.5" />
            <div>
              <div className="font-semibold">{d.title}</div>
              <div className="text-rose-200/80">{d.detail}</div>
            </div>
          </div>
        ))}

        {ctx && (
          <div className="space-y-1.5 text-xs">
            {ctx.summary && <div className="text-[11px] text-slate-300">{ctx.summary}</div>}
            <div className="flex flex-wrap gap-1">
              <span className="px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 text-[10px] font-mono">
                {ctx.scope}
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#1a2234] text-slate-300 text-[10px] font-mono">
                {ctx.own_tokens} / {ctx.effective_tokens} tok
              </span>
            </div>
            {ctx.path_patterns.length > 0 && (
              <div className="flex flex-wrap gap-1">
                {ctx.path_patterns.map((pat) => (
                  <span
                    key={pat}
                    className="px-1.5 py-0.5 rounded bg-[#090d15] border border-[#1f293e] text-sky-200 text-[10px] font-mono break-all"
                  >
                    {pat}
                  </span>
                ))}
              </div>
            )}
          </div>
        )}

        {skill && (
          <div className="space-y-1.5 text-xs">
            <div className="text-[11px] text-slate-300">{skill.description}</div>
            <div className="flex flex-wrap gap-1">
              <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 text-emerald-300 text-[10px] font-mono">
                scripts: {skill.scripts.length}
              </span>
              <span className="px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300 text-[10px] font-mono">
                refs: {skill.references.length}
              </span>
              <span className="px-1.5 py-0.5 rounded bg-[#1a2234] text-slate-300 text-[10px] font-mono">
                referenced by: {skill.referenced_by.length}
              </span>
            </div>
            <button
              onClick={() => onJumpToView('context', skill.id)}
              className="w-full py-1.5 rounded-md bg-emerald-600/20 hover:bg-emerald-600/35 border border-emerald-500/40 text-emerald-200 text-[11px] font-medium flex items-center justify-center gap-1"
            >
              <ExternalLink className="w-3 h-3" />
              {t('inspector.openInBundleWorkbench')}
            </button>
          </div>
        )}

        {wf && (
          <div className="space-y-1.5 text-xs">
            <div className="text-[11px] text-slate-300">{wf.description}</div>
            <button
              onClick={() => onJumpToView('loops', wf.name)}
              className="w-full py-1.5 rounded-md bg-amber-600/20 hover:bg-amber-600/35 border border-amber-500/40 text-amber-200 text-[11px] font-medium flex items-center justify-center gap-1"
            >
              <ExternalLink className="w-3 h-3" />
              {t('inspector.openInLoopStudio')}
            </button>
          </div>
        )}

        {hook && (
          <div className="space-y-2 text-xs">
            <div className="font-mono text-[11px] p-2 rounded bg-[#090d15] border border-[#1f293e] text-amber-300 break-all">
              {hook.command}
            </div>
            <button
              onClick={() => onJumpToView('guardrails')}
              className="w-full py-1.5 rounded-md bg-rose-600/20 hover:bg-rose-600/35 border border-rose-500/40 text-rose-200 text-[11px] font-medium flex items-center justify-center gap-1"
            >
              <ExternalLink className="w-3 h-3" />
              {t('inspector.openInGuardrails')}
            </button>
          </div>
        )}

        {mcp && (
          <div className="space-y-1.5 text-xs">
            <div className="font-mono text-[11px] p-2 rounded bg-[#090d15] border border-[#1f293e] text-cyan-300 break-all">
              {mcp.command_or_url} {mcp.args.join(' ')}
            </div>
            <button onClick={() => onJumpToView('mcp')}
              className="w-full py-1.5 rounded-md bg-indigo-600/20 hover:bg-indigo-600/35 border border-indigo-500/40 text-indigo-200 flex items-center justify-center gap-1">
              <ExternalLink className="size-3" />{t('nav.mcp.label')}
            </button>
            {mcp.env_keys.length > 0 && (
              <div className="text-[10.5px] text-slate-400">
                {t('inspector.mcpEnvKeys', { keys: mcp.env_keys.join(', ') })}
              </div>
            )}
          </div>
        )}
      </div>

      {/* 内蔵 CodeMirror 6 ソースエディタ */}
      {activePath ? (
        <div className="flex-1 min-h-0 flex flex-col">
          <div className="px-3 py-1.5 border-b border-[#192030] flex items-center justify-between text-[11px]">
            <span className="font-mono text-slate-400 flex items-center gap-1.5 truncate">
              <FileCode2 className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
              {activePath}
            </span>
            <button
              onClick={() =>
                onPreviewFileEdit(activePath, editorVal, t('inspector.editTitle', { path: activePath }))
              }
              className="px-2.5 py-1 rounded bg-indigo-600 hover:bg-indigo-500 text-white text-[11px] font-medium flex items-center gap-1 shrink-0"
            >
              <Save className="w-3 h-3" />
              {t('inspector.diffPreview')}
            </button>
          </div>
          <div className="flex-1 min-h-0 p-2">
            <CodeEditor
              focusLine={focusLine}
              value={editorVal}
              language={activeLang}
              onChange={setEditorVal}
              onSave={() =>
                void onPreviewFileEdit(
                  activePath,
                  editorVal,
                  t('inspector.editTitle', { path: activePath }),
                )
              }
            />
          </div>
        </div>
      ) : (
        <div className="flex-1 flex items-center justify-center p-4 text-xs text-slate-500 text-center">
          {t('inspector.structuredViewOnly')}
        </div>
      )}
    </div>
  );
}
