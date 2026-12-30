import { useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  FlaskConical,
  Lock,
  Play,
  Plus,
  Save,
  Shield,
  ShieldAlert,
  Sparkles,
  Trash2,
  XCircle,
} from 'lucide-react';
import {
  HOOK_STAGES,
  type HarnessGraph,
  type HookStage,
  type HookTestResult,
  type PermissionPolicy,
} from '../types';
import { useI18n } from '../i18n';
import { useL } from '../i18n/useL';
import { expectable, type Outcome, outcomeLabel, type TestGiven } from '../workbench/harnessTests';

interface EditableHook {
  id: string;
  stage: HookStage;
  matcher: string;
  command: string;
  issues: string[];
  script_path: string | null;
}

interface GuardrailsViewProps {
  graph: HarnessGraph;
  onSaveGuardrails: (payload: {
    hooks: Array<{ id?: string; stage: HookStage; matcher: string; command: string }>;
    base_hooks: Array<{ id: string; command: string }>;
    permissions: PermissionPolicy;
  }) => Promise<void>;
  onTestHook: (payload: {
    stage: HookStage;
    command: string;
    tool_name: string;
    file_path: string;
    shell_command?: string;
  }) => Promise<HookTestResult>;
  /** 試した操作をテストとして保存する変更案を出す */
  onSaveTest: (payload: { name: string; given: TestGiven; hook_command: string; result: Outcome }) => Promise<boolean>;
  onCompileSoftRule: (ruleId: string) => Promise<void>;
  onOpenCreateHook: () => void;
}

export function GuardrailsView({
  graph,
  onSaveGuardrails,
  onTestHook,
  onSaveTest,
  onCompileSoftRule,
  onOpenCreateHook,
}: GuardrailsViewProps) {
  const { t } = useI18n();
  const [hooks, setHooks] = useState<EditableHook[]>([]);
  const [perms, setPerms] = useState<PermissionPolicy>(graph.permissions);
  const [newDeny, setNewDeny] = useState('');
  const [newAllow, setNewAllow] = useState('');

  // Hook Testbench state
  const [testStage, setTestStage] = useState<HookStage>('PreToolUse');
  const [testCommand, setTestCommand] = useState<string>(
    graph.hooks[0]?.command || 'sh .harness/hooks/block-drizzle.sh',
  );
  const [testTool, setTestTool] = useState('Edit');
  const [testFilePath, setTestFilePath] = useState('packages/api/drizzle/0001.sql');
  const [testShell, setTestShell] = useState('git push --force');
  const [testResult, setTestResult] = useState<HookTestResult | null>(null);
  // 結果を出したときの入力。後から入力欄を変えても、試していない組み合わせは保存しない
  const [tested, setTested] = useState<{ given: TestGiven; command: string } | null>(null);
  const [testing, setTesting] = useState(false);

  useEffect(() => {
    setHooks(
      graph.hooks.map((h) => ({
        id: h.id,
        stage: h.stage,
        matcher: h.matcher === '*' ? '' : h.matcher,
        command: h.command,
        issues: h.issues,
        script_path: h.script_path,
      })),
    );
    setPerms(structuredClone(graph.permissions));
    if (graph.hooks[0] && !testCommand) {
      setTestStage(graph.hooks[0].stage);
      setTestCommand(graph.hooks[0].command);
    }
  }, [graph.hooks, graph.permissions]);

  const addHookToStage = (stage: HookStage) => {
    setHooks((prev) => [
      ...prev,
      {
        id: `new-${Date.now()}`,
        stage,
        matcher: stage === 'PreToolUse' || stage === 'PostToolUse' ? 'Edit|Write' : '',
        command: stage === 'Stop' ? 'pnpm test' : 'sh .harness/hooks/check.sh',
        issues: [],
        script_path: null,
      },
    ]);
  };

  const updateHook = (id: string, patch: Partial<EditableHook>) => {
    setHooks((prev) => prev.map((h) => (h.id === id ? { ...h, ...patch } : h)));
  };

  const removeHook = (id: string) => {
    setHooks((prev) => prev.filter((h) => h.id !== id));
  };

  const runTestbench = async () => {
    if (!testCommand.trim()) return;
    setTesting(true);
    const onTool = testStage === 'PreToolUse' || testStage === 'PostToolUse';
    const bash = testTool === 'Bash';
    const given: TestGiven = !onTool
      ? { stage: testStage }
      : bash
        ? { stage: testStage, tool: testTool, command: testShell }
        : { stage: testStage, tool: testTool, target: testFilePath };
    try {
      const res = await onTestHook({
        stage: testStage,
        command: testCommand,
        tool_name: testTool,
        file_path: bash ? '' : testFilePath,
        shell_command: bash ? testShell : '',
      });
      setTestResult(res);
      setTested({ given, command: testCommand });
    } finally {
      setTesting(false);
    }
  };

  // フックで強制できる対象を持たない手動運用ルールは、未保護の母数に含めない
  const hookableRules = graph.soft_rules.filter((r) => r.kind !== 'convention');
  const manualRuleCount = graph.soft_rules.length - hookableRules.length;
  const unprotectedRules = hookableRules.filter((r) => !r.enforced);

  return (
    <div className="h-full flex flex-col overflow-hidden">
      {/* ヘッダー */}
      <div className="px-4 py-2 border-b border-[#192030] bg-[#0c1018] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2 text-xs">
          <Shield className="w-4 h-4 text-rose-400" />
          <span className="font-semibold text-slate-100">{t('guardrails.title')}</span>
          <span className="text-slate-500">|</span>
          <span className="text-slate-400">{t('guardrails.subtitle')}</span>
        </div>
        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={onOpenCreateHook}
            className="px-2.5 py-1 rounded-md text-xs font-medium bg-[#172033] hover:bg-[#1f2c46] text-emerald-300 border border-emerald-500/30 flex items-center gap-1.5"
          >
            <Plus className="w-3.5 h-3.5" />
            {t('guardrails.createWithScript')}
          </button>
          <button
            onClick={() =>
              onSaveGuardrails({
                // 既存のフックは ID で対応づけ、画面にない項目（timeout など）をサーバー側で残す
                hooks: hooks.map((h) => ({
                  id: graph.hooks.some((g) => g.id === h.id) ? h.id : undefined,
                  stage: h.stage,
                  matcher: h.matcher,
                  command: h.command,
                })),
                base_hooks: graph.hooks.map((h) => ({ id: h.id, command: h.command })),
                permissions: perms,
              })
            }
            className="px-3 py-1 rounded-md text-xs font-medium bg-rose-600 hover:bg-rose-500 text-white flex items-center gap-1.5"
          >
            <Save className="w-3.5 h-3.5" />
            {t('guardrails.previewSettings')}
          </button>
        </div>
      </div>

      {/* メインボディ */}
      <div className="flex-1 min-h-0 overflow-y-auto p-4 space-y-4">
        {/* 1. 6段階ライフサイクル・パイプライン */}
        <div className="overflow-x-auto pb-1">
          <div className="grid grid-cols-6 gap-2.5 min-w-[1060px]">
            {HOOK_STAGES.map((stage, idx) => {
              const stageHooks = hooks.filter((h) => h.stage === stage);
              const isCritical = stage === 'PreToolUse' || stage === 'Stop';
              return (
                <div
                  key={stage}
                  className={`rounded-xl border p-2.5 flex flex-col gap-2 min-h-[195px] ${
                    isCritical
                      ? 'bg-[#121623] border-rose-500/35'
                      : 'bg-[#0f1420] border-[#1e273c]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-1">
                    <div className="flex items-center gap-1.5 min-w-0">
                      <span className="text-[10px] font-mono text-slate-500">{idx + 1}.</span>
                      <span className="text-[11.5px] font-semibold text-slate-100 truncate">
                        {stage}
                      </span>
                    </div>
                    <button
                      onClick={() => addHookToStage(stage)}
                      className="p-1 rounded hover:bg-[#1e2940] text-slate-400 hover:text-white"
                      title={t('guardrails.addHookTooltip', { stage })}
                    >
                      <Plus className="w-3.5 h-3.5" />
                    </button>
                  </div>

                  {stageHooks.length === 0 ? (
                    <div className="flex-1 flex items-center justify-center text-[10.5px] text-slate-600 border border-dashed border-[#1e273c] rounded-lg p-2 text-center">
                      {t('guardrails.noHooks')}
                    </div>
                  ) : (
                    <div className="space-y-2 flex-1">
                      {stageHooks.map((h) => (
                        <div
                          key={h.id}
                          className={`p-2 rounded-lg bg-[#0a0e17] border space-y-1.5 ${
                            h.issues.length > 0 ? 'border-rose-500/60' : 'border-[#232e46]'
                          }`}
                        >
                          <div className="flex items-center justify-between gap-1">
                            <input
                              value={h.matcher}
                              onChange={(e) => updateHook(h.id, { matcher: e.target.value })}
                              placeholder="matcher (*)"
                              className="w-full px-1.5 py-0.5 rounded bg-[#121828] border border-[#232f48] font-mono text-[10px] text-amber-300"
                            />
                            <button
                              onClick={() => removeHook(h.id)}
                              className="p-0.5 text-slate-500 hover:text-rose-400 shrink-0"
                            >
                              <Trash2 className="w-3 h-3" />
                            </button>
                          </div>
                          <textarea
                            rows={2}
                            value={h.command}
                            onChange={(e) => updateHook(h.id, { command: e.target.value })}
                            className="w-full px-1.5 py-1 rounded bg-[#121828] border border-[#232f48] font-mono text-[10px] text-slate-200 resize-none"
                          />
                          {h.issues.map((iss, i) => (
                            <div
                              key={i}
                              className="text-[10px] text-rose-300 flex items-start gap-1 leading-tight"
                            >
                              <AlertTriangle className="w-3 h-3 shrink-0 mt-0.5" />
                              <span>{iss}</span>
                            </div>
                          ))}
                          <button
                            onClick={() => {
                              setTestStage(h.stage);
                              setTestCommand(h.command);
                            }}
                            className="w-full py-1 rounded bg-[#162034] hover:bg-indigo-600/40 text-[10px] text-sky-300 font-medium flex items-center justify-center gap-1"
                          >
                            <FlaskConical className="w-3 h-3" />
                            {t('guardrails.sendToTestbench')}
                          </button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>

        {/* 2. 下段 2カラム: 左=Hook Testbench & Permissions / 右=Soft-to-Hard Rule Compiler */}
        <div className="grid grid-cols-1 lg:grid-cols-12 gap-4">
          {/* 左 7列: フックテストベンチ + Permissions */}
          <div className="lg:col-span-7 space-y-4">
            {/* Hook Testbench */}
            <div className="rounded-xl bg-[#101521] border border-[#1f293f] p-4 space-y-3">
              <div className="flex items-center justify-between">
                <div className="flex items-center gap-2">
                  <FlaskConical className="w-4 h-4 text-sky-400" />
                  <span className="text-xs font-semibold text-slate-100">
                    {t('guardrails.testbench.title')}
                  </span>
                </div>
                <span className="text-[10.5px] font-mono text-slate-400">
                  {t('guardrails.testbench.legend')}
                </span>
              </div>

              <div className="grid grid-cols-3 gap-2">
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-1">
                    {t('guardrails.testbench.stage')}
                  </label>
                  <select
                    value={testStage}
                    onChange={(e) => setTestStage(e.target.value as HookStage)}
                    className="w-full px-2.5 py-1.5 rounded bg-[#090d15] border border-[#242f47] text-xs text-slate-100"
                  >
                    {HOOK_STAGES.map((s) => (
                      <option key={s} value={s}>
                        {s}
                      </option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-1">
                    {t('guardrails.testbench.tool')}
                  </label>
                  <select
                    value={testTool}
                    onChange={(e) => setTestTool(e.target.value)}
                    className="w-full px-2.5 py-1.5 rounded bg-[#090d15] border border-[#242f47] text-xs text-slate-100 font-mono"
                  >
                    <option value="Edit">Edit</option>
                    <option value="Write">Write</option>
                    <option value="Read">Read</option>
                    <option value="Bash">Bash</option>
                  </select>
                </div>
                <div>
                  <label className="text-[10.5px] text-slate-400 block mb-1">
                    {testTool === 'Bash' ? t('guardrails.testbench.shellCommand') : t('guardrails.testbench.filePath')}
                  </label>
                  <input
                    value={testTool === 'Bash' ? testShell : testFilePath}
                    onChange={(e) => (testTool === 'Bash' ? setTestShell : setTestFilePath)(e.target.value)}
                    className="w-full px-2.5 py-1.5 rounded bg-[#090d15] border border-[#242f47] font-mono text-xs text-amber-300"
                  />
                </div>
              </div>

              <div className="flex gap-2">
                <input
                  value={testCommand}
                  onChange={(e) => setTestCommand(e.target.value)}
                  placeholder={t('guardrails.testbench.commandPlaceholder')}
                  className="flex-1 px-3 py-1.5 rounded-lg bg-[#090d15] border border-[#242f47] font-mono text-xs text-slate-100"
                />
                <button
                  disabled={testing}
                  onClick={runTestbench}
                  className="px-3.5 py-1.5 rounded-lg bg-sky-600 hover:bg-sky-500 disabled:opacity-40 text-white text-xs font-medium flex items-center gap-1.5 shrink-0"
                >
                  <Play className="w-3.5 h-3.5" />
                  {testing ? t('guardrails.testbench.running') : t('guardrails.testbench.run')}
                </button>
              </div>

              {testResult && (
                <div
                  className={`rounded-lg border p-3 space-y-2 ${
                    testResult.outcome === 'allowed'
                      ? 'bg-emerald-500/10 border-emerald-500/40'
                      : testResult.outcome !== 'error'
                      ? 'bg-amber-500/10 border-amber-500/45'
                      : 'bg-rose-500/10 border-rose-500/45'
                  }`}
                >
                  <div className="flex items-center justify-between text-xs font-semibold">
                    <span className="flex items-center gap-1.5">
                      {testResult.outcome === 'allowed' ? (
                        <CheckCircle2 className="w-4 h-4 text-emerald-400" />
                      ) : testResult.outcome !== 'error' ? (
                        <ShieldAlert className="w-4 h-4 text-amber-400" />
                      ) : (
                        <XCircle className="w-4 h-4 text-rose-400" />
                      )}
                      {testResult.verdict}
                    </span>
                    <span className="font-mono text-[11px] text-slate-400">
                      {testResult.run.duration_ms}ms
                    </span>
                  </div>
                  {testResult.stderr && (
                    <div>
                      <div className="text-[10px] font-mono text-slate-400 mb-0.5">
                        {t('guardrails.testbench.stderrLabel')}
                      </div>
                      <pre className="p-2 rounded bg-black/35 font-mono text-[11px] text-amber-200 whitespace-pre-wrap">
                        {testResult.stderr}
                      </pre>
                    </div>
                  )}
                  {testResult.stdout && (
                    <div>
                      <div className="text-[10px] font-mono text-slate-400 mb-0.5">stdout:</div>
                      <pre className="p-2 rounded bg-black/35 font-mono text-[11px] text-slate-300 whitespace-pre-wrap">
                        {testResult.stdout}
                      </pre>
                    </div>
                  )}
                  {testResult.hints.map((h, i) => (
                    <div key={i} className="text-[11px] text-rose-200 flex items-start gap-1.5">
                      <AlertTriangle className="w-3.5 h-3.5 text-rose-400 shrink-0 mt-0.5" />
                      <span>{h}</span>
                    </div>
                  ))}
                  {tested && tested.given.stage !== 'SubagentStop' && (
                    <SaveTestForm
                      key={testResult.run.id}
                      given={tested.given}
                      outcome={testResult.outcome}
                      onSave={(name, result) => onSaveTest({ name, given: tested.given, hook_command: tested.command, result })}
                    />
                  )}
                </div>
              )}
            </div>

            {/* Permissions Allow / Deny */}
            <div className="rounded-xl bg-[#101521] border border-[#1f293f] p-4 space-y-3">
              <div className="flex items-center gap-2 text-xs font-semibold text-slate-100">
                <Lock className="w-4 h-4 text-rose-400" />
                {t('guardrails.perms.title')}
              </div>
              <div className="grid grid-cols-2 gap-3">
                {/* Deny */}
                <div className="space-y-2">
                  <div className="text-[11px] font-semibold text-rose-300">
                    {t('guardrails.perms.deny')}
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {perms.deny.map((rule, idx) => (
                      <span
                        key={idx}
                        className="px-2 py-0.5 rounded bg-rose-500/15 border border-rose-500/35 text-[11px] font-mono text-rose-200 flex items-center gap-1"
                      >
                        {rule}
                        <button
                          onClick={() =>
                            setPerms({ ...perms, deny: perms.deny.filter((_, i) => i !== idx) })
                          }
                          className="hover:text-white"
                        >
                          ×
                        </button>
                      </span>
                    ))}
                  </div>
                  <div className="flex gap-1.5">
                    <input
                      value={newDeny}
                      onChange={(e) => setNewDeny(e.target.value)}
                      placeholder="Read(./.env.*)"
                      className="flex-1 px-2 py-1 rounded bg-[#090d15] border border-[#242f47] font-mono text-[11px] text-slate-200"
                    />
                    <button
                      onClick={() => {
                        if (!newDeny.trim()) return;
                        setPerms({ ...perms, deny: [...perms.deny, newDeny.trim()] });
                        setNewDeny('');
                      }}
                      className="px-2 py-1 rounded bg-rose-600/80 text-white text-[11px]"
                    >
                      {t('guardrails.perms.add')}
                    </button>
                  </div>
                </div>

                {/* Allow */}
                <div className="space-y-2">
                  <div className="text-[11px] font-semibold text-emerald-300">
                    {t('guardrails.perms.allow')}
                  </div>
                  <div className="flex flex-wrap gap-1.5">
                    {perms.allow.map((rule, idx) => (
                      <span
                        key={idx}
                        className="px-2 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/35 text-[11px] font-mono text-emerald-200 flex items-center gap-1"
                      >
                        {rule}
                        <button
                          onClick={() =>
                            setPerms({ ...perms, allow: perms.allow.filter((_, i) => i !== idx) })
                          }
                          className="hover:text-white"
                        >
                          ×
                        </button>
                      </span>
                    ))}
                  </div>
                  <div className="flex gap-1.5">
                    <input
                      value={newAllow}
                      onChange={(e) => setNewAllow(e.target.value)}
                      placeholder="Bash(pnpm test:*)"
                      className="flex-1 px-2 py-1 rounded bg-[#090d15] border border-[#242f47] font-mono text-[11px] text-slate-200"
                    />
                    <button
                      onClick={() => {
                        if (!newAllow.trim()) return;
                        setPerms({ ...perms, allow: [...perms.allow, newAllow.trim()] });
                        setNewAllow('');
                      }}
                      className="px-2 py-1 rounded bg-emerald-600/80 text-white text-[11px]"
                    >
                      {t('guardrails.perms.add')}
                    </button>
                  </div>
                </div>
              </div>
            </div>
          </div>

          {/* 右 5列: Soft-to-Hard Rule Compiler */}
          <div className="lg:col-span-5 rounded-xl bg-[#101521] border border-[#1f293f] p-4 flex flex-col gap-3">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2">
                <Sparkles className="w-4 h-4 text-amber-400" />
                <span className="text-xs font-semibold text-slate-100">
                  {t('guardrails.softRules.title')}
                </span>
              </div>
              <div className="flex items-center gap-1.5">
                <span className="px-2 py-0.5 rounded-full text-[10px] font-mono bg-amber-500/15 text-amber-300">
                  {t('guardrails.softRules.unprotected', {
                    unprotected: unprotectedRules.length,
                    total: hookableRules.length,
                  })}
                </span>
                {manualRuleCount > 0 && (
                  <span className="px-2 py-0.5 rounded-full text-[10px] font-mono bg-slate-500/15 text-slate-300">
                    {t('guardrails.softRules.manualCount', { count: manualRuleCount })}
                  </span>
                )}
              </div>
            </div>
            <p className="text-[11px] text-slate-400 leading-relaxed">
              {t('guardrails.softRules.desc')}
            </p>

            <div className="space-y-2 flex-1 overflow-y-auto">
              {graph.soft_rules.length === 0 ? (
                <div className="text-xs text-slate-500 py-6 text-center">
                  {t('guardrails.softRules.empty')}
                </div>
              ) : (
                graph.soft_rules.map((rule) => {
                  const manual = rule.kind === 'convention';
                  return (
                    <div
                      key={rule.id}
                      className={`p-3 rounded-lg border space-y-2 ${
                        manual
                          ? 'bg-slate-500/5 border-slate-500/30'
                          : rule.enforced
                            ? 'bg-emerald-500/5 border-emerald-500/30'
                            : 'bg-amber-500/8 border-amber-500/35'
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-[10.5px] font-mono text-slate-400">
                          {rule.source_path}:{rule.line_number}
                        </span>
                        {manual ? (
                          <span className="px-1.5 py-0.5 rounded bg-slate-500/20 text-slate-300 text-[10px] font-medium">
                            {t('guardrails.softRules.manual')}
                          </span>
                        ) : rule.enforced ? (
                          <span className="px-1.5 py-0.5 rounded bg-emerald-500/20 text-emerald-300 text-[10px] font-medium">
                            {t('guardrails.softRules.enforced')}
                          </span>
                        ) : (
                          <span className="px-1.5 py-0.5 rounded bg-amber-500/20 text-amber-300 text-[10px] font-medium">
                            {t('guardrails.softRules.softOnly')}
                          </span>
                        )}
                      </div>
                      <div className="text-xs text-slate-100 leading-snug">{rule.text}</div>
                      {manual ? (
                        <div className="text-[10.5px] text-slate-400 leading-relaxed">
                          {t('guardrails.softRules.manualHint')}
                        </div>
                      ) : rule.enforced ? (
                        <div className="text-[10.5px] font-mono text-emerald-300/90">
                          {t('guardrails.softRules.enforcedBy', { by: rule.enforced_by ?? '' })}
                        </div>
                      ) : (
                        <button
                          onClick={() => onCompileSoftRule(rule.id)}
                          className="w-full py-1.5 px-2.5 rounded-md bg-amber-600 hover:bg-amber-500 text-white text-[11px] font-medium flex items-center justify-center gap-1.5 transition"
                        >
                          <span>{t('guardrails.softRules.generate', { stage: rule.suggested_stage })}</span>
                          <ArrowRight className="w-3.5 h-3.5" />
                        </button>
                      )}
                    </div>
                  );
                })
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}

/** 試した操作に期待値を付けて `.harness/tests` に保存する。期待値は結果を写さず、利用者が確かめて決める。 */
function SaveTestForm({
  given,
  outcome,
  onSave,
}: {
  given: TestGiven;
  outcome: Outcome;
  onSave: (name: string, result: Outcome) => Promise<boolean>;
}) {
  const L = useL();
  const choices = expectable(given.stage);
  const [open, setOpen] = useState(false);
  const [result, setResult] = useState<Outcome>(choices.includes(outcome) ? outcome : choices[0]);
  const [name, setName] = useState('');
  const [saving, setSaving] = useState(false);
  const what = [given.tool ?? given.stage, given.target ?? given.command].filter(Boolean).join(' ');
  const suggested = `${what}: ${outcomeLabel(result, L)}`;
  if (!open) {
    return (
      <button
        type="button"
        onClick={() => setOpen(true)}
        className="px-2.5 py-1 rounded-md text-xs font-medium bg-[#172033] hover:bg-[#1f2c46] text-sky-200 border border-sky-500/30 flex items-center gap-1.5"
      >
        <Save className="w-3.5 h-3.5" />
        {L('テストとして保存', 'Save as test')}
      </button>
    );
  }
  return (
    <form
      className="flex flex-wrap items-end gap-2 border-t border-white/10 pt-2"
      onSubmit={(e) => {
        e.preventDefault();
        setSaving(true);
        void onSave(name.trim() || suggested, result)
          .then((ok) => ok && setOpen(false))
          .finally(() => setSaving(false));
      }}
    >
      <label className="flex-1 min-w-48 text-[10.5px] text-slate-400">
        {L('守りたい条件', 'What must hold')}
        <input
          autoFocus
          value={name}
          placeholder={suggested}
          onChange={(e) => setName(e.target.value)}
          className="mt-1 w-full px-2.5 py-1.5 rounded bg-[#090d15] border border-[#242f47] text-xs text-slate-100"
        />
      </label>
      <label className="text-[10.5px] text-slate-400">
        {L('期待する結果', 'Expected result')}
        <select
          value={result}
          onChange={(e) => setResult(e.target.value as Outcome)}
          className="mt-1 block px-2.5 py-1.5 rounded bg-[#090d15] border border-[#242f47] text-xs text-slate-100"
        >
          {choices.map((o) => (
            <option key={o} value={o}>
              {outcomeLabel(o, L)}
            </option>
          ))}
        </select>
      </label>
      <button
        type="submit"
        disabled={saving}
        className="px-3 py-1.5 rounded-md bg-sky-600 hover:bg-sky-500 disabled:opacity-40 text-white text-xs font-medium"
      >
        {L('差分を確認', 'Review diff')}
      </button>
      <button type="button" onClick={() => setOpen(false)} className="px-2 py-1.5 text-xs text-slate-400 hover:text-slate-100">
        {L('やめる', 'Cancel')}
      </button>
    </form>
  );
}
