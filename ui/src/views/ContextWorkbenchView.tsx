import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  Bot,
  Check,
  FileCode2,
  GitMerge,
  Layers,
  Package,
  Play,
  Plus,
  Save,
  Sparkles,
  Terminal,
} from 'lucide-react';
import type {
  AgentRole,
  ContextSimulationResult,
  HarnessGraph,
  SkillBundle,
  ToolPermissionMatrix,
} from '../types';
import { CodeEditor } from '../components/CodeEditor';
import { useI18n } from '../i18n';

interface ContextWorkbenchViewProps {
  graph: HarnessGraph;
  initialSubTab?: 'simulator' | 'bundles' | 'agents';
  initialSelectedId?: string | null;
  onSimulateContext: (targetPath: string, taskPrompt: string) => Promise<ContextSimulationResult>;
  onConsolidateContext: () => Promise<void>;
  onPreviewFileEdit: (relPath: string, content: string, title?: string) => Promise<void>;
  onUpdateAgent: (payload: {
    agent_name: string;
    model: string;
    description: string;
    matrix: ToolPermissionMatrix;
    body?: string;
  }) => Promise<void>;
  onOpenCreateSkill: () => void;
}

export function ContextWorkbenchView({
  graph,
  initialSubTab = 'simulator',
  initialSelectedId,
  onSimulateContext,
  onConsolidateContext,
  onPreviewFileEdit,
  onUpdateAgent,
  onOpenCreateSkill,
}: ContextWorkbenchViewProps) {
  const { locale, t } = useI18n();
  const [subTab, setSubTab] = useState<'simulator' | 'bundles' | 'agents'>(initialSubTab);

  // Simulator state
  const [targetPath, setTargetPath] = useState('packages/api/src/index.ts');
  const [taskPrompt, setTaskPrompt] = useState('Add Drizzle migration and write unit tests');
  const [simResult, setSimResult] = useState<ContextSimulationResult | null>(null);
  const [simLoading, setSimLoading] = useState(false);

  // Bundle editor state
  const [selectedSkillName, setSelectedSkillName] = useState<string>(graph.skills[0]?.name || '');
  const [activeBundleFilePath, setActiveBundleFilePath] = useState<string>('');
  const [editorText, setEditorText] = useState<string>('');
  const [editorLang, setEditorLang] = useState<string>('markdown');
  const [newScriptName, setNewScriptName] = useState<string>('');

  // Agent matrix local edits
  const [agentDrafts, setAgentDrafts] = useState<Record<string, AgentRole>>({});

  useEffect(() => {
    if (initialSelectedId?.startsWith('skill:')) {
      setSubTab('bundles');
      setSelectedSkillName(initialSelectedId.slice(6));
    } else if (initialSelectedId?.startsWith('agent:')) {
      setSubTab('agents');
    } else if (initialSelectedId?.startsWith('ctx:')) {
      setSubTab('simulator');
      setTargetPath(initialSelectedId.slice(4));
    }
  }, [initialSelectedId]);

  useEffect(() => {
    const map: Record<string, AgentRole> = {};
    for (const a of graph.agents) {
      map[a.name] = structuredClone(a);
    }
    setAgentDrafts(map);
  }, [graph.agents]);

  // 初回シミュレーション実行（言語変更時にも再計算して理由文を更新）
  useEffect(() => {
    void runSim(targetPath, taskPrompt);
  }, [graph.repo_root, locale]);

  const runSim = async (path: string, prompt: string) => {
    setSimLoading(true);
    try {
      const res = await onSimulateContext(path, prompt);
      setSimResult(res);
    } finally {
      setSimLoading(false);
    }
  };

  const activeSkill: SkillBundle | null =
    graph.skills.find((s) => s.name === selectedSkillName) ?? graph.skills[0] ?? null;

  useEffect(() => {
    if (!activeSkill) return;
    setActiveBundleFilePath(activeSkill.skill_md_path);
    setEditorText(activeSkill.raw_content);
    setEditorLang('markdown');
  }, [activeSkill?.name, graph.scanned_at]);

  const selectBundleFile = (relPath: string, content: string, lang: string) => {
    setActiveBundleFilePath(relPath);
    setEditorText(content);
    setEditorLang(lang);
  };

  const createBundledScript = async () => {
    if (!activeSkill || !newScriptName.trim()) return;
    const clean = newScriptName.trim().replace(/[^a-zA-Z0-9._-]/g, '-');
    const finalName = clean.includes('.') ? clean : `${clean}.sh`;
    const relPath = `${activeSkill.dir_path}/scripts/${finalName}`;
    const boilerplate = finalName.endsWith('.py')
      ? `#!/usr/bin/env python3\n"""Bundled script for skill: ${activeSkill.name}"""\nimport sys\n\ndef main() -> int:\n    print("[skill:${activeSkill.name}] ok")\n    return 0\n\nif __name__ == "__main__":\n    raise SystemExit(main())\n`
      : `#!/usr/bin/env sh\n# Bundled script for skill: ${activeSkill.name}\nset -eu\n\necho "[skill:${activeSkill.name}] Running ${finalName}..."\nexit 0\n`;
    await onPreviewFileEdit(relPath, boilerplate, t('context.bundle.addScriptTitle', { path: relPath }));
    setNewScriptName('');
  };

  const presetPaths = [
    ...graph.contexts
      .filter((c) => c.scope === 'directory_scoped')
      .map((c) => c.rel_path.replace(/AGENTS\.md|CLAUDE\.md/, 'src/index.ts')),
    'packages/web/src/App.tsx',
    'AGENTS.md',
  ].filter((v, i, arr) => arr.indexOf(v) === i);

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* サブタブナビゲーション */}
      <div className="px-4 py-2 border-b border-[#192030] bg-[#0c1018] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-1">
          <button
            onClick={() => setSubTab('simulator')}
            className={`px-3 py-1.5 rounded-lg text-xs font-medium flex items-center gap-1.5 transition ${
              subTab === 'simulator'
                ? 'bg-sky-500/20 text-sky-200 border border-sky-500/40'
                : 'text-slate-400 hover:text-slate-200 border border-transparent'
            }`}
          >
            <Layers className="w-3.5 h-3.5" />
            {t('context.tab.simulator')}
          </button>
          <button
            onClick={() => setSubTab('bundles')}
            className={`px-3 py-1.5 rounded-lg text-xs font-medium flex items-center gap-1.5 transition ${
              subTab === 'bundles'
                ? 'bg-emerald-500/20 text-emerald-200 border border-emerald-500/40'
                : 'text-slate-400 hover:text-slate-200 border border-transparent'
            }`}
          >
            <Package className="w-3.5 h-3.5" />
            {t('context.tab.bundles', { count: graph.skills.length })}
          </button>
          <button
            onClick={() => setSubTab('agents')}
            className={`px-3 py-1.5 rounded-lg text-xs font-medium flex items-center gap-1.5 transition ${
              subTab === 'agents'
                ? 'bg-violet-500/20 text-violet-200 border border-violet-500/40'
                : 'text-slate-400 hover:text-slate-200 border border-transparent'
            }`}
          >
            <Bot className="w-3.5 h-3.5" />
            {t('context.tab.agents', { count: graph.agents.length })}
          </button>
        </div>

        {subTab === 'bundles' && (
          <button
            onClick={onOpenCreateSkill}
            className="px-2.5 py-1 rounded-md text-xs font-medium bg-emerald-600 hover:bg-emerald-500 text-white flex items-center gap-1.5"
          >
            <Plus className="w-3.5 h-3.5" />
            {t('context.newSkillBundle')}
          </button>
        )}
      </div>

      {/* A. コンテキスト積層シミュレータ */}
      {subTab === 'simulator' && (
        <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-4">
          {/* AGENTS.md / CLAUDE.md 重複バナー */}
          {graph.duplication && !graph.duplication.already_imports_agents && graph.duplication.overlap_ratio >= 0.4 && (
            <div className="rounded-xl bg-amber-500/10 border border-amber-500/40 p-3.5 flex items-center justify-between gap-4">
              <div className="flex items-start gap-2.5">
                <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                <div>
                  <div className="text-xs font-semibold text-amber-200">
                    {t('context.dup.title', { pct: Math.round(graph.duplication.overlap_ratio * 100) })}
                  </div>
                  <div className="text-[11px] text-amber-200/80 mt-0.5">
                    {t('context.dup.desc')}
                  </div>
                </div>
              </div>
              <button
                onClick={onConsolidateContext}
                className="px-3 py-1.5 rounded-lg text-xs font-medium bg-amber-600 hover:bg-amber-500 text-white flex items-center gap-1.5 shrink-0"
              >
                <GitMerge className="w-3.5 h-3.5" />
                {t('context.dup.consolidate')}
              </button>
            </div>
          )}

          {/* シミュレーション条件入力 */}
          <div className="rounded-xl bg-[#101521] border border-[#1e273b] p-4 space-y-3">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              <div>
                <label className="text-[11px] text-slate-400 block mb-1">
                  {t('context.sim.targetPath')}
                </label>
                <input
                  value={targetPath}
                  onChange={(e) => setTargetPath(e.target.value)}
                  placeholder="packages/api/src/routes/ledger.ts"
                  className="w-full px-3 py-2 rounded-lg bg-[#090d15] border border-[#242f47] font-mono text-xs text-sky-300"
                />
                <div className="flex flex-wrap gap-1.5 mt-1.5">
                  {presetPaths.map((p) => (
                    <button
                      key={p}
                      onClick={() => {
                        setTargetPath(p);
                        void runSim(p, taskPrompt);
                      }}
                      className="px-2 py-0.5 rounded bg-[#151c2d] hover:bg-[#1e2940] text-[10.5px] font-mono text-slate-300"
                    >
                      {p}
                    </button>
                  ))}
                </div>
              </div>

              <div>
                <label className="text-[11px] text-slate-400 block mb-1">
                  {t('context.sim.taskPrompt')}
                </label>
                <div className="flex gap-2">
                  <input
                    value={taskPrompt}
                    onChange={(e) => setTaskPrompt(e.target.value)}
                    placeholder="Add drizzle schema migration and write tests"
                    className="flex-1 px-3 py-2 rounded-lg bg-[#090d15] border border-[#242f47] text-xs text-slate-100"
                  />
                  <button
                    disabled={simLoading}
                    onClick={() => runSim(targetPath, taskPrompt)}
                    className="px-3.5 py-2 rounded-lg bg-sky-600 hover:bg-sky-500 text-white text-xs font-medium flex items-center gap-1.5 shrink-0"
                  >
                    <Play className="w-3.5 h-3.5" />
                    {t('context.sim.calculate')}
                  </button>
                </div>
              </div>
            </div>

            {/* Token Budget Waterfall バー */}
            {simResult && (
              <div className="pt-2 space-y-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-semibold text-slate-200">
                    {t('context.sim.waterfallTotal')}{' '}
                    <span className="font-mono text-sky-300">
                      {simResult.total_tokens.toLocaleString()}
                    </span>{' '}
                    / {simResult.token_budget.toLocaleString()} tokens
                  </span>
                  <span className="text-[11px] text-slate-400">
                    {t('context.sim.triggeredSkills')}{' '}
                    {simResult.triggered_skills.length > 0
                      ? simResult.triggered_skills.join(', ')
                      : t('context.sim.none')}
                  </span>
                </div>

                <div className="h-3.5 w-full rounded-full bg-[#090d15] border border-[#1f293e] overflow-hidden flex">
                  {simResult.layers.map((layer) => {
                    const pct = Math.max(
                      1.5,
                      (layer.tokens / Math.max(simResult.total_tokens, simResult.token_budget)) * 100,
                    );
                    const color =
                      layer.phase.includes('Root')
                        ? 'bg-sky-500'
                        : layer.phase.includes('Skill Index')
                        ? 'bg-emerald-500/70'
                        : layer.phase.includes('MCP')
                        ? 'bg-cyan-500'
                        : layer.phase.includes('Directory')
                        ? 'bg-indigo-500'
                        : layer.phase.includes('Glob')
                        ? 'bg-violet-500'
                        : layer.phase.includes('Triggered')
                        ? 'bg-amber-500'
                        : layer.exists
                        ? 'bg-teal-400'
                        : 'bg-rose-500';
                    return (
                      <div
                        key={layer.order}
                        style={{ width: `${pct}%` }}
                        className={`${color} h-full border-r border-[#090d15]`}
                        title={`${layer.label}: ${layer.tokens} tokens`}
                      />
                    );
                  })}
                </div>

                {simResult.warnings.length > 0 && (
                  <div className="space-y-1">
                    {simResult.warnings.map((w, i) => (
                      <div
                        key={i}
                        className="px-3 py-1.5 rounded-lg bg-rose-500/15 border border-rose-500/40 text-xs text-rose-200 flex items-center gap-2"
                      >
                        <AlertTriangle className="w-3.5 h-3.5 text-rose-400 shrink-0" />
                        {w}
                      </div>
                    ))}
                  </div>
                )}

                {/* 積層レイヤーカード一覧 */}
                <div className="space-y-1.5 pt-1">
                  {simResult.layers.map((layer) => (
                    <div
                      key={layer.order}
                      className={`px-3 py-2 rounded-lg border flex items-center justify-between gap-3 ${
                        layer.exists
                          ? 'bg-[#121826] border-[#1f283d]'
                          : 'bg-rose-500/10 border-rose-500/50'
                      }`}
                    >
                      <div className="flex items-center gap-2.5 min-w-0">
                        <span className="w-5 h-5 rounded-full bg-[#1c2538] text-[10px] font-mono text-slate-300 flex items-center justify-center shrink-0">
                          {layer.order}
                        </span>
                        <span className="px-2 py-0.5 rounded bg-[#1b2438] text-[10px] font-mono text-sky-300 shrink-0">
                          {layer.phase}
                        </span>
                        <div className="min-w-0">
                          <div className="text-xs font-medium text-slate-100 truncate">
                            {layer.label}
                          </div>
                          <div className="text-[11px] text-slate-400 truncate">
                            <span className="font-mono">{layer.rel_path}</span> — {layer.reason}
                          </div>
                        </div>
                      </div>
                      <span className="font-mono text-xs text-slate-200 shrink-0">
                        {layer.tokens.toLocaleString()} tok
                      </span>
                    </div>
                  ))}
                </div>
              </div>
            )}
          </div>
        </div>
      )}

      {/* B. Capability Bundle Editor (Skill + scripts/ + references/) */}
      {subTab === 'bundles' && (
        <div className="flex-1 min-h-0 flex overflow-hidden">
          {/* 左: スキル一覧 */}
          <div className="w-60 border-r border-[#192030] bg-[#0c1018] overflow-y-auto p-2.5 space-y-1.5 shrink-0">
            {graph.skills.map((sk) => (
              <button
                key={sk.id}
                onClick={() => setSelectedSkillName(sk.name)}
                className={`w-full text-left p-2.5 rounded-lg border transition ${
                  sk.name === activeSkill?.name
                    ? 'bg-emerald-500/15 border-emerald-500/45 text-emerald-200'
                    : 'bg-[#111623] border-[#1c2538] hover:border-[#2c3a56] text-slate-300'
                }`}
              >
                <div className="flex items-center justify-between gap-1">
                  <span className="text-xs font-semibold truncate">{sk.name}</span>
                  <span className="text-[10px] font-mono text-slate-400">{sk.body_tokens}t</span>
                </div>
                <div className="text-[10.5px] text-slate-400 line-clamp-2 mt-1">
                  {sk.description || t('context.bundle.noDescription')}
                </div>
                <div className="flex items-center gap-1.5 mt-1.5 text-[10px] font-mono">
                  <span className="px-1.5 py-0.2 rounded bg-emerald-500/15 text-emerald-300">
                    scripts: {sk.scripts.length}
                  </span>
                  <span className="px-1.5 py-0.2 rounded bg-sky-500/15 text-sky-300">
                    refs: {sk.references.length}
                  </span>
                </div>
              </button>
            ))}
          </div>

          {/* 右: バンドル構造化ヘッダー + マルチファイル CodeMirror 6 エディタ */}
          {activeSkill ? (
            <div className="flex-1 min-w-0 flex flex-col overflow-hidden">
              {/* バンドルメタヘッダー */}
              <div className="p-3.5 border-b border-[#192030] bg-[#0f1420] space-y-2.5 shrink-0">
                <div className="flex items-start justify-between gap-3">
                  <div>
                    <div className="flex items-center gap-2">
                      <Package className="w-4 h-4 text-emerald-400" />
                      <span className="text-sm font-semibold text-slate-100">
                        {activeSkill.name}
                      </span>
                      <span className="text-[11px] font-mono text-slate-400">
                        {activeSkill.dir_path}
                      </span>
                    </div>
                    <p className="text-xs text-slate-300 mt-1">{activeSkill.description}</p>
                  </div>
                  <div className="flex items-center gap-2 shrink-0">
                    <div className="flex items-center gap-1">
                      <input
                        value={newScriptName}
                        onChange={(e) => setNewScriptName(e.target.value)}
                        placeholder="check.sh / verify.py"
                        className="w-36 px-2 py-1 rounded bg-[#0a0e17] border border-[#242f47] font-mono text-[11px] text-slate-200"
                      />
                      <button
                        onClick={createBundledScript}
                        disabled={!newScriptName.trim()}
                        className="px-2 py-1 rounded bg-emerald-600/80 hover:bg-emerald-500 disabled:opacity-40 text-white text-[11px] font-medium flex items-center gap-1"
                      >
                        <Plus className="w-3 h-3" />
                        {t('context.bundle.addScript')}
                      </button>
                    </div>
                    <button
                      onClick={() =>
                        onPreviewFileEdit(
                          activeBundleFilePath,
                          editorText,
                          t('context.bundle.editTitle', { path: activeBundleFilePath }),
                        )
                      }
                      className="px-3 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 text-white text-xs font-medium flex items-center gap-1.5"
                    >
                      <Save className="w-3.5 h-3.5" />
                      {t('context.bundle.diffPreview')}
                    </button>
                  </div>
                </div>

                {/* バンドル内ファイルタブ */}
                <div className="flex items-center gap-1.5 flex-wrap">
                  <button
                    onClick={() =>
                      selectBundleFile(
                        activeSkill.skill_md_path,
                        activeSkill.raw_content,
                        'markdown',
                      )
                    }
                    className={`px-2.5 py-1 rounded-md text-xs font-mono flex items-center gap-1.5 ${
                      activeBundleFilePath === activeSkill.skill_md_path
                        ? 'bg-emerald-500/20 text-emerald-200 border border-emerald-500/50'
                        : 'bg-[#151c2c] text-slate-300 hover:text-white border border-transparent'
                    }`}
                  >
                    <Sparkles className="w-3 h-3" />
                    SKILL.md
                  </button>
                  {activeSkill.scripts.map((f) => (
                    <button
                      key={f.rel_path}
                      onClick={() => selectBundleFile(f.rel_path, f.content, f.language)}
                      className={`px-2.5 py-1 rounded-md text-xs font-mono flex items-center gap-1.5 ${
                        activeBundleFilePath === f.rel_path
                          ? 'bg-amber-500/20 text-amber-200 border border-amber-500/50'
                          : 'bg-[#151c2c] text-slate-300 hover:text-white border border-transparent'
                      }`}
                    >
                      <Terminal className="w-3 h-3 text-amber-400" />
                      scripts/{f.name}
                      {f.executable && <span className="text-[9px] text-emerald-400">+x</span>}
                    </button>
                  ))}
                  {activeSkill.references.map((f) => (
                    <button
                      key={f.rel_path}
                      onClick={() => selectBundleFile(f.rel_path, f.content, f.language)}
                      className={`px-2.5 py-1 rounded-md text-xs font-mono flex items-center gap-1.5 ${
                        activeBundleFilePath === f.rel_path
                          ? 'bg-sky-500/20 text-sky-200 border border-sky-500/50'
                          : 'bg-[#151c2c] text-slate-300 hover:text-white border border-transparent'
                      }`}
                    >
                      <FileCode2 className="w-3 h-3 text-sky-400" />
                      references/{f.name}
                    </button>
                  ))}
                  {activeSkill.examples.map((f) => (
                    <button
                      key={f.rel_path}
                      onClick={() => selectBundleFile(f.rel_path, f.content, f.language)}
                      className={`px-2.5 py-1 rounded-md text-xs font-mono flex items-center gap-1.5 ${
                        activeBundleFilePath === f.rel_path
                          ? 'bg-violet-500/20 text-violet-200 border border-violet-500/50'
                          : 'bg-[#151c2c] text-slate-300 hover:text-white border border-transparent'
                      }`}
                    >
                      examples/{f.name}
                    </button>
                  ))}
                </div>
              </div>

              {/* CodeMirror 6 エディタ */}
              <div className="flex-1 min-h-0 p-3">
                <CodeEditor
                  value={editorText}
                  language={editorLang}
                  onChange={setEditorText}
                  onSave={() =>
                    void onPreviewFileEdit(
                      activeBundleFilePath,
                      editorText,
                      t('context.bundle.editTitle', { path: activeBundleFilePath }),
                    )
                  }
                />
              </div>
            </div>
          ) : (
            <div className="flex-1 flex items-center justify-center text-slate-500 text-xs">
              {t('context.bundle.empty')}
            </div>
          )}
        </div>
      )}

      {/* C. Subagent Role Matrix */}
      {subTab === 'agents' && (
        <div className="flex-1 min-h-0 overflow-auto p-4">
          <div className="rounded-xl border border-[#1f283d] bg-[#101521] overflow-hidden">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-[#1d263a] bg-[#0c101a] text-[11px] uppercase tracking-wider text-slate-400">
                  <th className="py-2.5 px-3">Subagent</th>
                  <th className="py-2.5 px-3">Model</th>
                  <th className="py-2.5 px-2 text-center">Read</th>
                  <th className="py-2.5 px-2 text-center">Grep</th>
                  <th className="py-2.5 px-2 text-center">Glob</th>
                  <th className="py-2.5 px-2 text-center">Edit</th>
                  <th className="py-2.5 px-2 text-center">Write</th>
                  <th className="py-2.5 px-2 text-center">Bash</th>
                  <th className="py-2.5 px-3">Bash Scope</th>
                  <th className="py-2.5 px-3">{t('context.agents.col.action')}</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[#1a2234] text-xs">
                {Object.values(agentDrafts).map((ag) => {
                  const togglePerm = (key: keyof ToolPermissionMatrix) => {
                    setAgentDrafts((prev) => ({
                      ...prev,
                      [ag.name]: {
                        ...prev[ag.name],
                        permission_matrix: {
                          ...prev[ag.name].permission_matrix,
                          unrestricted: false,
                          [key]: !prev[ag.name].permission_matrix[key],
                        },
                      },
                    }));
                  };
                  return (
                    <tr key={ag.id} className="hover:bg-[#141b2a]">
                      <td className="py-2.5 px-3">
                        <div className="font-semibold text-slate-100 flex items-center gap-2">
                          {ag.name}
                          {ag.permission_matrix.unrestricted && (
                            <span className="px-1.5 py-0.5 rounded bg-rose-500/20 text-rose-300 text-[10px]">
                              {t('context.agents.unrestricted')}
                            </span>
                          )}
                        </div>
                        <div className="text-[11px] text-slate-400 truncate max-w-xs">
                          {ag.description}
                        </div>
                      </td>
                      <td className="py-2.5 px-3">
                        <select
                          value={ag.model}
                          onChange={(e) =>
                            setAgentDrafts((prev) => ({
                              ...prev,
                              [ag.name]: { ...prev[ag.name], model: e.target.value },
                            }))
                          }
                          className="px-2 py-1 rounded bg-[#0a0e17] border border-[#242f47] font-mono text-xs text-violet-300"
                        >
                          <option value="inherit">inherit</option>
                          <option value="opus">opus</option>
                          <option value="sonnet">sonnet</option>
                          <option value="haiku">haiku</option>
                        </select>
                      </td>
                      {(['read', 'grep', 'glob', 'edit', 'write', 'bash'] as const).map((k) => {
                        const on = ag.permission_matrix[k];
                        const dangerous = k === 'edit' || k === 'write' || k === 'bash';
                        return (
                          <td key={k} className="py-2.5 px-2 text-center">
                            <button
                              onClick={() => togglePerm(k)}
                              className={`w-6 h-6 rounded-md border inline-flex items-center justify-center transition ${
                                on
                                  ? dangerous
                                    ? 'bg-amber-500/25 border-amber-500/60 text-amber-200'
                                    : 'bg-emerald-500/25 border-emerald-500/60 text-emerald-200'
                                  : 'bg-[#0b0f18] border-[#253048] text-transparent'
                              }`}
                            >
                              <Check className="w-3.5 h-3.5" />
                            </button>
                          </td>
                        );
                      })}
                      <td className="py-2.5 px-3">
                        <input
                          value={ag.permission_matrix.bash_scope || ''}
                          onChange={(e) =>
                            setAgentDrafts((prev) => ({
                              ...prev,
                              [ag.name]: {
                                ...prev[ag.name],
                                permission_matrix: {
                                  ...prev[ag.name].permission_matrix,
                                  unrestricted: false,
                                  bash: Boolean(e.target.value) || prev[ag.name].permission_matrix.bash,
                                  bash_scope: e.target.value || null,
                                },
                              },
                            }))
                          }
                          placeholder="pnpm test:*"
                          className="w-36 px-2 py-1 rounded bg-[#0a0e17] border border-[#242f47] font-mono text-[11px] text-slate-200"
                        />
                      </td>
                      <td className="py-2.5 px-3">
                        <button
                          onClick={() =>
                            onUpdateAgent({
                              agent_name: ag.name,
                              model: ag.model,
                              description: ag.description,
                              matrix: ag.permission_matrix,
                            })
                          }
                          className="px-2.5 py-1 rounded-md bg-violet-600 hover:bg-violet-500 text-white text-[11px] font-medium"
                        >
                          {t('context.agents.applyDiff')}
                        </button>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </div>
  );
}
