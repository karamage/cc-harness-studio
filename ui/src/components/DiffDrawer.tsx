import { useEffect, useMemo, useState } from 'react';
import {
  Activity,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  FileDiff,
  GitPullRequest,
  History,
  RotateCcw,
  ShieldCheck,
  Terminal,
  X,
  XCircle,
  AlertTriangle,
} from 'lucide-react';
import type { SnapshotMeta, TraceEvent, TransactionPlan } from '../types';
import { useI18n } from '../i18n';

interface DiffDrawerProps {
  open: boolean;
  onToggle: () => void;
  activeTab: 'trace' | 'diff' | 'snapshots';
  onTabChange: (tab: 'trace' | 'diff' | 'snapshots') => void;
  traceEvents: TraceEvent[];
  onClearTrace: () => void;
  pendingPlan: TransactionPlan | null;
  onDismissPlan: () => void;
  onApplyPlan: (plan: TransactionPlan, selectedPaths: string[]) => Promise<void>;
  /** ローカルに適用せず PR として出す（MCP Sync の変更案では使わない）。 */
  onCreatePr?: (plan: TransactionPlan, selectedPaths: string[]) => void;
  snapshots: SnapshotMeta[];
  onRollback: (snapshotId: string) => Promise<void>;
  applying: boolean;
}

export function DiffDrawer({
  open,
  onToggle,
  activeTab,
  onTabChange,
  traceEvents,
  onClearTrace,
  pendingPlan,
  onDismissPlan,
  onApplyPlan,
  onCreatePr,
  snapshots,
  onRollback,
  applying,
}: DiffDrawerProps) {
  const { t } = useI18n();
  const [deselected, setDeselected] = useState<Record<string, boolean>>({});
  const [selectedFileIdx, setSelectedFileIdx] = useState(0);

  useEffect(() => {
    setDeselected({});
    setSelectedFileIdx(0);
  }, [pendingPlan]);

  const selectedPaths = useMemo(() => {
    if (!pendingPlan) return [];
    return pendingPlan.changes
      .map((c) => c.rel_path)
      .filter((p) => !deselected[p]);
  }, [pendingPlan, deselected]);

  const activeChange = pendingPlan?.changes[selectedFileIdx] ?? pendingPlan?.changes[0] ?? null;

  const toggleFile = (path: string) => {
    setDeselected((prev) => ({ ...prev, [path]: !prev[path] }));
  };

  return (
    <div
      className={`no-print border-t border-[#1e2638] bg-[#0d111a] transition-all duration-150 flex flex-col shrink-0 ${
        open ? 'h-72' : 'h-9'
      }`}
    >
      {/* ドロワーヘッダーバー */}
      <div className="h-9 px-3 flex items-center justify-between border-b border-[#192030] select-none shrink-0">
        <div className="flex items-center gap-1">
          <button
            onClick={() => {
              onTabChange('trace');
              if (!open) onToggle();
            }}
            className={`px-2.5 py-1 rounded-md text-xs font-medium flex items-center gap-1.5 transition ${
              activeTab === 'trace' && open
                ? 'bg-[#1a2234] text-slate-100'
                : 'text-slate-400 hover:text-slate-200'
            }`}
          >
            <Activity className="w-3.5 h-3.5 text-amber-400" />
            {t('drawer.tab.trace')}
            {traceEvents.length > 0 && (
              <span className="px-1.5 py-0.2 rounded-full bg-amber-500/15 text-amber-300 text-[10px] font-mono">
                {traceEvents.length}
              </span>
            )}
          </button>

          <button
            onClick={() => {
              onTabChange('diff');
              if (!open) onToggle();
            }}
            className={`px-2.5 py-1 rounded-md text-xs font-medium flex items-center gap-1.5 transition ${
              activeTab === 'diff' && open
                ? 'bg-[#1a2234] text-slate-100'
                : 'text-slate-400 hover:text-slate-200'
            }`}
          >
            <FileDiff className="w-3.5 h-3.5 text-emerald-400" />
            {t('drawer.tab.diff')}
            {pendingPlan && (
              <span className="px-1.5 py-0.2 rounded-full bg-emerald-500/20 text-emerald-300 text-[10px] font-mono">
                {pendingPlan.changes.length} files
              </span>
            )}
          </button>

          <button
            onClick={() => {
              onTabChange('snapshots');
              if (!open) onToggle();
            }}
            className={`px-2.5 py-1 rounded-md text-xs font-medium flex items-center gap-1.5 transition ${
              activeTab === 'snapshots' && open
                ? 'bg-[#1a2234] text-slate-100'
                : 'text-slate-400 hover:text-slate-200'
            }`}
          >
            <History className="w-3.5 h-3.5 text-sky-400" />
            {t('drawer.tab.snapshots')}
            {snapshots.length > 0 && (
              <span className="px-1.5 py-0.2 rounded-full bg-sky-500/15 text-sky-300 text-[10px] font-mono">
                {snapshots.length}
              </span>
            )}
          </button>
        </div>

        <div className="flex items-center gap-2">
          {pendingPlan && (
            <span className="text-[11px] text-emerald-300 truncate max-w-md">
              {t('drawer.pending', { title: pendingPlan.title })}
            </span>
          )}
          <button
            onClick={onToggle}
            className="p-1 rounded hover:bg-[#1a2234] text-slate-400 hover:text-slate-200"
            title={open ? t('drawer.close') : t('drawer.open')}
          >
            {open ? <ChevronDown className="w-4 h-4" /> : <ChevronUp className="w-4 h-4" />}
          </button>
        </div>
      </div>

      {/* ドロワー本文 */}
      {open && (
        <div className="flex-1 min-h-0 overflow-hidden">
          {activeTab === 'trace' && (
            <div className="h-full flex flex-col">
              <div className="px-3 py-1.5 border-b border-[#161c2a] flex items-center justify-between text-[11px] text-slate-400">
                <span>{t('drawer.trace.subtitle')}</span>
                {traceEvents.length > 0 && (
                  <button
                    onClick={onClearTrace}
                    className="text-slate-400 hover:text-slate-200 px-2 py-0.5 rounded hover:bg-[#1a2234]"
                  >
                    {t('drawer.trace.clear')}
                  </button>
                )}
              </div>
              <div className="flex-1 overflow-y-auto p-2 space-y-1 font-mono text-[11.5px]">
                {traceEvents.length === 0 ? (
                  <div className="h-full flex items-center justify-center text-slate-500 font-sans">
                    {t('drawer.trace.empty')}
                  </div>
                ) : (
                  traceEvents.map((ev) => (
                    <div
                      key={ev.id}
                      className="flex items-start gap-2.5 px-2.5 py-1.5 rounded-md bg-[#111622] border border-[#1b2335]"
                    >
                      <div className="mt-0.5 shrink-0">
                        {ev.status === 'ok' ? (
                          <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
                        ) : ev.status === 'blocked' ? (
                          <AlertTriangle className="w-3.5 h-3.5 text-amber-400" />
                        ) : ev.status === 'error' ? (
                          <XCircle className="w-3.5 h-3.5 text-rose-400" />
                        ) : (
                          <Terminal className="w-3.5 h-3.5 text-sky-400" />
                        )}
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2 flex-wrap">
                          <span className="px-1.5 py-0.2 rounded bg-[#1d263a] text-sky-300 text-[10px]">
                            {ev.phase}
                          </span>
                          <span className="text-slate-100 font-sans font-medium">{ev.title}</span>
                          {ev.exit_code !== null && (
                            <span
                              className={`text-[10px] px-1.5 rounded ${
                                ev.exit_code === 0
                                  ? 'bg-emerald-500/15 text-emerald-300'
                                  : ev.exit_code === 2
                                  ? 'bg-amber-500/15 text-amber-300'
                                  : 'bg-rose-500/15 text-rose-300'
                              }`}
                            >
                              exit {ev.exit_code}
                            </span>
                          )}
                          {ev.duration_ms !== null && (
                            <span className="text-[10px] text-slate-500">{ev.duration_ms}ms</span>
                          )}
                        </div>
                        {ev.detail && (
                          <pre className="mt-1 text-[11px] text-slate-400 whitespace-pre-wrap break-words">
                            {ev.detail}
                          </pre>
                        )}
                      </div>
                    </div>
                  ))
                )}
              </div>
            </div>
          )}

          {activeTab === 'diff' && (
            <div className="h-full flex flex-col">
              {!pendingPlan ? (
                <div className="h-full flex items-center justify-center text-slate-500 text-xs">
                  {t('drawer.diff.empty')}
                </div>
              ) : (
                <>
                  <div className="px-3 py-1.5 border-b border-[#192030] bg-[#111623] flex items-center justify-between gap-3 shrink-0">
                    <div className="min-w-0">
                      <div className="text-xs font-semibold text-slate-100 truncate">
                        {pendingPlan.title}
                      </div>
                      <div className="text-[11px] text-slate-400 truncate">
                        {pendingPlan.description}
                      </div>
                    </div>
                    <div className="flex items-center gap-2 shrink-0">
                      <button
                        onClick={onDismissPlan}
                        className="px-2.5 py-1 rounded-md text-xs text-slate-300 hover:bg-[#1e2638] flex items-center gap-1"
                      >
                        <X className="w-3.5 h-3.5" />
                        {t('drawer.diff.dismiss')}
                      </button>
                      {onCreatePr && !pendingPlan.mcp && !pendingPlan.id.startsWith('mcp-') && (
                        <button
                          disabled={applying || selectedPaths.length === 0}
                          onClick={() => onCreatePr(pendingPlan, selectedPaths)}
                          title={t('drawer.diff.createPrHint')}
                          className="px-3 py-1 rounded-md text-xs font-medium border border-violet-500/50 bg-violet-500/15 hover:bg-violet-500/25 disabled:opacity-40 text-violet-100 flex items-center gap-1.5"
                        >
                          <GitPullRequest className="w-3.5 h-3.5" />
                          {t('drawer.diff.createPr')}
                        </button>
                      )}
                      <button
                        disabled={applying || selectedPaths.length === 0}
                        onClick={() => onApplyPlan(pendingPlan, selectedPaths)}
                        className="px-3 py-1 rounded-md text-xs font-medium bg-emerald-600 hover:bg-emerald-500 disabled:opacity-40 text-white flex items-center gap-1.5"
                      >
                        <ShieldCheck className="w-3.5 h-3.5" />
                        {applying
                          ? t('drawer.diff.applying')
                          : t('drawer.diff.apply', {
                              selected: selectedPaths.length,
                              total: pendingPlan.changes.length,
                            })}
                      </button>
                    </div>
                  </div>
                  <div className="flex-1 min-h-0 flex">
                    {/* 左: ファイル一覧（採否チェックボックス） */}
                    <div className="w-72 border-r border-[#192030] overflow-y-auto p-2 space-y-1 shrink-0">
                      {pendingPlan.changes.map((ch, idx) => {
                        const checked = !deselected[ch.rel_path];
                        return (
                          <div
                            key={ch.rel_path}
                            onClick={() => setSelectedFileIdx(idx)}
                            className={`flex items-center gap-2 px-2 py-1.5 rounded-md cursor-pointer text-xs ${
                              idx === selectedFileIdx
                                ? 'bg-[#1c2538] text-slate-100'
                                : 'hover:bg-[#141b29] text-slate-300'
                            }`}
                          >
                            <button
                              type="button"
                              onClick={(e) => {
                                e.stopPropagation();
                                toggleFile(ch.rel_path);
                              }}
                              className={`w-4 h-4 rounded border flex items-center justify-center shrink-0 ${
                                checked
                                  ? 'bg-emerald-600 border-emerald-500 text-white'
                                  : 'border-slate-600'
                              }`}
                            >
                              {checked && <Check className="w-3 h-3" />}
                            </button>
                            <span
                              className={`text-[10px] font-mono px-1 rounded shrink-0 ${
                                ch.operation === 'create'
                                  ? 'bg-emerald-500/20 text-emerald-300'
                                  : 'bg-sky-500/20 text-sky-300'
                              }`}
                            >
                              {ch.operation === 'create' ? 'NEW' : 'MOD'}
                            </span>
                            <span className="truncate font-mono text-[11px]">{ch.rel_path}</span>
                            {ch.executable && (
                              <span className="text-[10px] font-mono text-amber-300 shrink-0">+x</span>
                            )}
                          </div>
                        );
                      })}
                    </div>

                    {/* 右: ユニファイド Diff ビュー */}
                    <div className="flex-1 overflow-auto p-2.5 bg-[#0a0d14] font-mono text-[11.5px] leading-relaxed">
                      {activeChange &&
                        activeChange.unified_diff.split('\n').map((line, i) => {
                          let cls = 'text-slate-400';
                          if (line.startsWith('+++') || line.startsWith('---')) {
                            cls = 'text-slate-300 font-semibold';
                          } else if (line.startsWith('@@')) {
                            cls = 'text-sky-400 bg-sky-500/10 px-1 rounded';
                          } else if (line.startsWith('+')) {
                            cls = 'text-emerald-300 bg-emerald-500/10';
                          } else if (line.startsWith('-')) {
                            cls = 'text-rose-300 bg-rose-500/10';
                          }
                          return (
                            <div key={i} className={`whitespace-pre ${cls}`}>
                              {line || ' '}
                            </div>
                          );
                        })}
                    </div>
                  </div>
                </>
              )}
            </div>
          )}

          {activeTab === 'snapshots' && (
            <div className="h-full overflow-y-auto p-3 space-y-2">
              {snapshots.length === 0 ? (
                <div className="h-full flex items-center justify-center text-slate-500 text-xs">
                  {t('drawer.snapshots.empty')}
                </div>
              ) : (
                snapshots.map((snap) => (
                  <div
                    key={snap.id}
                    className="flex items-center justify-between gap-3 px-3 py-2 rounded-lg bg-[#121724] border border-[#1f283d]"
                  >
                    <div className="min-w-0">
                      <div className="flex items-center gap-2">
                        <span className="font-mono text-[11px] text-sky-300">{snap.id}</span>
                        <span className="text-xs font-medium text-slate-100 truncate">
                          {snap.title}
                        </span>
                      </div>
                      <div className="text-[11px] text-slate-400 font-mono truncate mt-0.5">
                        {t('drawer.snapshots.targets', { files: snap.files.join(', ') })}
                      </div>
                    </div>
                    <button
                      onClick={() => onRollback(snap.id)}
                      className="px-2.5 py-1.5 rounded-md text-xs font-medium bg-[#1d263b] hover:bg-rose-600/80 text-slate-200 hover:text-white flex items-center gap-1.5 shrink-0 transition"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      {t('drawer.snapshots.restore')}
                    </button>
                  </div>
                ))
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
}
