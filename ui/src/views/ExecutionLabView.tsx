import { useState } from 'react';
import {
  AlertOctagon,
  AlertTriangle,
  Bot,
  CheckCircle2,
  ExternalLink,
  FileDiff,
  Lock,
  Play,
  Sparkles,
  Wrench,
  Zap,
} from 'lucide-react';
import type {
  AiPreflightStatus,
  Diagnostic,
  DiagnosticSeverity,
  ExecutionRun,
  HarnessGraph,
  StudioView,
  TransactionPlan,
} from '../types';

interface ExecutionLabViewProps {
  graph: HarnessGraph;
  aiPreflight: AiPreflightStatus | null;
  runs: ExecutionRun[];
  onQuickFix: (quickFixId: string) => Promise<void>;
  onJumpToNode: (nodeId: string | null, view: StudioView) => void;
  onRunAiTask: (payload: { mode: string; goal: string; model: string }) => Promise<void>;
  onOpenPlanInDiff: (plan: TransactionPlan) => void;
}

export function ExecutionLabView({
  graph,
  aiPreflight,
  runs,
  onQuickFix,
  onJumpToNode,
  onRunAiTask,
  onOpenPlanInDiff,
}: ExecutionLabViewProps) {
  const [filterSev, setFilterSev] = useState<'all' | DiagnosticSeverity>('all');
  const [aiMode, setAiMode] = useState<'audit' | 'improve' | 'design_workflow'>('audit');
  const [aiModel, setAiModel] = useState<string>('default');
  const [aiGoal, setAiGoal] = useState<string>('');
  const [aiBusy, setAiBusy] = useState(false);

  const blockers = graph.diagnostics.filter((d) => d.severity === 'blocker').length;
  const warnings = graph.diagnostics.filter((d) => d.severity === 'warning').length;
  const opts = graph.diagnostics.filter((d) => d.severity === 'optimization').length;

  const visibleDiags =
    filterSev === 'all'
      ? graph.diagnostics
      : graph.diagnostics.filter((d) => d.severity === filterSev);

  const jumpViewForDiag = (d: Diagnostic): StudioView => {
    switch (d.category) {
      case 'Loops':
        return 'loops';
      case 'Guardrails':
        return 'guardrails';
      case 'Context':
      case 'Bundles':
      case 'Agents':
        return 'context';
      default:
        return 'topology';
    }
  };

  const launchAi = async () => {
    setAiBusy(true);
    try {
      await onRunAiTask({ mode: aiMode, goal: aiGoal, model: aiModel });
    } finally {
      setAiBusy(false);
    }
  };

  return (
    <div className="h-full flex overflow-hidden">
      {/* 左: Actionable Harness Diagnostics */}
      <div className="flex-1 min-w-0 flex flex-col border-r border-[#192030]">
        <div className="px-4 py-2.5 border-b border-[#192030] bg-[#0c1018] flex items-center justify-between gap-2 shrink-0 flex-wrap">
          <div>
            <div className="text-xs font-semibold text-slate-100">
              Actionable Harness Diagnostics
            </div>
            <div className="text-[11px] text-slate-400">
              構造欠陥を重要度別に列挙し、対象ノード遷移と Quick Fix 差分へ直結
            </div>
          </div>

          <div className="flex items-center gap-1.5">
            {(
              [
                { id: 'all', label: `すべて (${graph.diagnostics.length})`, cls: 'text-slate-200' },
                { id: 'blocker', label: `Blocker (${blockers})`, cls: 'text-rose-300' },
                { id: 'warning', label: `Warning (${warnings})`, cls: 'text-amber-300' },
                { id: 'optimization', label: `Opt (${opts})`, cls: 'text-sky-300' },
              ] as const
            ).map((f) => (
              <button
                key={f.id}
                onClick={() => setFilterSev(f.id)}
                className={`px-2.5 py-1 rounded-md text-[11px] font-medium border transition ${
                  filterSev === f.id
                    ? 'bg-[#1c263b] border-indigo-500/50 ' + f.cls
                    : 'bg-[#101521] border-[#1f283d] text-slate-400 hover:text-slate-200'
                }`}
              >
                {f.label}
              </button>
            ))}
          </div>
        </div>

        <div className="flex-1 overflow-y-auto p-4 space-y-2.5">
          {visibleDiags.length === 0 ? (
            <div className="rounded-xl border border-emerald-500/30 bg-emerald-500/8 p-6 flex flex-col items-center justify-center gap-2 text-center">
              <CheckCircle2 className="w-8 h-8 text-emerald-400" />
              <div className="text-sm font-semibold text-emerald-200">
                このカテゴリの診断エラーはゼロです
              </div>
              <div className="text-xs text-emerald-200/75">
                自律ハーネスの静的構造はクリーンな状態です。
              </div>
            </div>
          ) : (
            visibleDiags.map((d) => (
              <div
                key={d.id}
                className={`rounded-xl border p-3.5 space-y-2 ${
                  d.severity === 'blocker'
                    ? 'bg-rose-500/8 border-rose-500/40'
                    : d.severity === 'warning'
                    ? 'bg-amber-500/8 border-amber-500/35'
                    : 'bg-[#101521] border-[#1f293e]'
                }`}
              >
                <div className="flex items-start justify-between gap-3">
                  <div className="flex items-start gap-2.5 min-w-0">
                    <div className="mt-0.5 shrink-0">
                      {d.severity === 'blocker' ? (
                        <AlertOctagon className="w-4 h-4 text-rose-400" />
                      ) : d.severity === 'warning' ? (
                        <AlertTriangle className="w-4 h-4 text-amber-400" />
                      ) : (
                        <Sparkles className="w-4 h-4 text-sky-400" />
                      )}
                    </div>
                    <div className="min-w-0">
                      <div className="flex items-center gap-2 flex-wrap">
                        <span className="text-xs font-semibold text-slate-100">{d.title}</span>
                        <span className="px-1.5 py-0.2 rounded bg-black/30 font-mono text-[10px] text-slate-400">
                          {d.code}
                        </span>
                        <span className="px-1.5 py-0.2 rounded bg-[#1b2438] text-[10px] text-slate-300">
                          {d.category}
                        </span>
                      </div>
                      <p className="text-[11.5px] text-slate-300 mt-1 leading-relaxed">{d.detail}</p>
                      {d.file_path && (
                        <div className="text-[10.5px] font-mono text-slate-400 mt-1">
                          {d.file_path}
                        </div>
                      )}
                    </div>
                  </div>
                </div>

                <div className="flex items-center justify-end gap-2 pt-1">
                  <button
                    onClick={() => onJumpToNode(d.target_node_id, jumpViewForDiag(d))}
                    className="px-2.5 py-1 rounded-md text-[11px] bg-[#182134] hover:bg-[#222f4a] text-slate-200 flex items-center gap-1"
                  >
                    <ExternalLink className="w-3 h-3" />
                    対象画面で開く
                  </button>
                  {d.quick_fix_id && (
                    <button
                      onClick={() => onQuickFix(d.quick_fix_id!)}
                      className="px-3 py-1 rounded-md text-[11px] font-medium bg-emerald-600 hover:bg-emerald-500 text-white flex items-center gap-1.5"
                    >
                      <Wrench className="w-3 h-3" />
                      {d.quick_fix_label || 'Quick Fix 差分を生成'}
                    </button>
                  )}
                </div>
              </div>
            ))
          )}
        </div>
      </div>

      {/* 右: Read-Only Isolated AI Co-Design & 実行履歴 */}
      <div className="w-[420px] bg-[#0c1018] flex flex-col shrink-0 overflow-hidden">
        <div className="p-4 border-b border-[#192030] space-y-3">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-xs font-semibold text-slate-100">
              <Bot className="w-4 h-4 text-indigo-400" />
              AI ハーネス共同設計ラボ
            </div>
            <span className="px-2 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-500/35 text-[10px] text-emerald-300 flex items-center gap-1">
              <Lock className="w-2.5 h-2.5" />
              Read-Only 隔離
            </span>
          </div>

          <div className="text-[11px] text-slate-400">
            {aiPreflight?.available ? (
              <span className="text-emerald-300">
                ローカル `claude` CLI 検出済み ({aiPreflight.version || 'ready'}) — stream-json ライブ観測対応
              </span>
            ) : (
              <span className="text-amber-300">
                `claude` CLI が見つかりません。静的診断・テストベンチ・コンパイラは引き続きローカルで動作します。
              </span>
            )}
          </div>

          <div className="grid grid-cols-3 gap-1.5">
            {(
              [
                { id: 'audit', label: 'ハーネス監査' },
                { id: 'improve', label: '改善差分提案' },
                { id: 'design_workflow', label: '自律ループ設計' },
              ] as const
            ).map((m) => (
              <button
                key={m.id}
                onClick={() => setAiMode(m.id)}
                className={`py-1.5 px-2 rounded-lg text-[11px] font-medium border transition ${
                  aiMode === m.id
                    ? 'bg-indigo-600/25 border-indigo-500/60 text-indigo-200'
                    : 'bg-[#121826] border-[#1f293e] text-slate-400 hover:text-slate-200'
                }`}
              >
                {m.label}
              </button>
            ))}
          </div>

          <div className="space-y-2">
            <textarea
              rows={3}
              value={aiGoal}
              onChange={(e) => setAiGoal(e.target.value)}
              placeholder={
                aiMode === 'design_workflow'
                  ? '設計したい自律ループの目的（例: API変更時にマイグレーション検証と契約テストを自動反復するループ）'
                  : '追加の重点観点や指示（省略可）'
              }
              className="w-full px-3 py-2 rounded-lg bg-[#090d15] border border-[#242f47] text-xs text-slate-100 resize-none"
            />
            <div className="flex items-center gap-2">
              <select
                value={aiModel}
                onChange={(e) => setAiModel(e.target.value)}
                className="px-2.5 py-1.5 rounded-lg bg-[#090d15] border border-[#242f47] text-xs text-slate-200"
              >
                <option value="default">Model: Default</option>
                <option value="sonnet">Model: Sonnet</option>
                <option value="opus">Model: Opus</option>
                <option value="haiku">Model: Haiku</option>
              </select>
              <button
                disabled={aiBusy || !aiPreflight?.available}
                onClick={launchAi}
                className="flex-1 py-1.5 px-3 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-white text-xs font-medium flex items-center justify-center gap-1.5"
              >
                <Play className="w-3.5 h-3.5" />
                {aiBusy ? 'ストリーム実行中...' : 'AI 実行開始 (ライブ観測)'}
              </button>
            </div>
          </div>
        </div>

        {/* 実行セッション履歴 */}
        <div className="flex-1 overflow-y-auto p-3.5 space-y-2.5">
          <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-400 flex items-center gap-1.5">
            <Zap className="w-3.5 h-3.5 text-amber-400" />
            最近の実行セッション ({runs.length})
          </div>
          {runs.length === 0 ? (
            <div className="text-xs text-slate-500 py-8 text-center">
              まだ実行履歴はありません。フック検証・ワークフロー検証・AI監査を実行するとここに記録されます。
            </div>
          ) : (
            runs.map((run) => (
              <div
                key={run.id}
                className="p-3 rounded-xl bg-[#111624] border border-[#1f293e] space-y-2"
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-semibold text-slate-100 truncate">{run.title}</span>
                  <span
                    className={`px-1.5 py-0.5 rounded text-[10px] font-mono shrink-0 ${
                      run.status === 'succeeded'
                        ? 'bg-emerald-500/20 text-emerald-300'
                        : run.status === 'blocked'
                        ? 'bg-amber-500/20 text-amber-300'
                        : 'bg-rose-500/20 text-rose-300'
                    }`}
                  >
                    {run.status} · {run.duration_ms}ms
                  </span>
                </div>
                <div className="text-[11px] text-slate-400">
                  イベント {run.events.length} 件
                </div>
                {run.proposed_plan && (
                  <button
                    onClick={() => onOpenPlanInDiff(run.proposed_plan!)}
                    className="w-full py-1.5 px-2.5 rounded-lg bg-emerald-600/85 hover:bg-emerald-500 text-white text-[11px] font-medium flex items-center justify-center gap-1.5"
                  >
                    <FileDiff className="w-3.5 h-3.5" />
                    提案差分を Diff レビュー ({run.proposed_plan.changes.length} files)
                  </button>
                )}
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
}
