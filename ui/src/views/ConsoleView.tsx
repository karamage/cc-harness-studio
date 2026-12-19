import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  ChevronRight,
  ClipboardCheck,
  Clock3,
  FileCode2,
  FileDiff,
  History,
  ListOrdered,
  Loader2,
  Play,
  RefreshCw,
  RotateCcw,
  Search,
  Sparkles,
  Square,
  Undo2,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { NAV_ITEMS } from '../navigation';
import type { ConsoleReviewSummary } from '../review/model';
import type {
  AutoCandidate,
  AutoStatusResponse,
  AutoStepRecord,
  Diagnostic,
  Improvement,
  Overview,
  SnapshotMeta,
  SourceKind,
  StudioView,
  TransactionPlan,
} from '../types';

type Props = {
  active: boolean;
  overview: Overview;
  loading: boolean;
  enriching: boolean;
  error: string;
  snapshots: SnapshotMeta[];
  rollingBackId: string | null;
  autoStatus: AutoStatusResponse | null;
  startingAuto: boolean;
  stoppingAuto: boolean;
  acknowledgingAuto: boolean;
  onStartAuto: (candidates: AutoCandidate[]) => Promise<void>;
  onStopAuto: () => Promise<void>;
  onAcknowledgeAuto: (runId: string) => Promise<void>;
  reviewSummary: ConsoleReviewSummary | null;
  onOpenReview: (targetFieldId?: string | null) => void;
  onRefresh: () => void;
  onNavigate: (view: StudioView, focus?: Improvement) => void;
  onPreview: (item: Improvement, fixId?: string, prebuiltPlan?: TransactionPlan) => Promise<void>;
  onStagePlan: (plan: TransactionPlan) => void;
  onRollback: (snapshotId: string) => Promise<void>;
  onOpenSnapshots: () => void;
};

const tones = {
  critical: 'text-rose-300 bg-rose-400/10',
  warning: 'text-amber-300 bg-amber-400/10',
  improvement: 'text-sky-300 bg-sky-400/10',
  unknown: 'text-slate-300 bg-slate-400/10',
};
const priorities = Object.keys(tones) as Improvement['priority'][];
const inputStyle = 'rounded-lg border border-slate-700/70 bg-[#0d1320] px-2.5 py-2 text-xs text-slate-300';

function destination(item: Improvement, d?: Diagnostic, hasRule?: boolean): StudioView {
  if (item.sources.includes('mcp')) return 'mcp';
  if (item.sources.includes('spec')) return 'spec';
  if (item.sources.includes('prose')) return 'prose';
  if (item.sources.includes('run')) return 'lab';
  if (hasRule) return 'doctor';
  if (d?.broken_import) return 'topology';
  if (d?.target_node_id?.startsWith('wf:')) return 'loops';
  if (d?.category === 'Guardrails') return 'guardrails';
  if (d?.target_node_id) return 'context';
  return 'lab';
}

export function ConsoleView({
  active: isViewActive,
  overview,
  loading,
  enriching,
  error,
  snapshots,
  rollingBackId,
  autoStatus,
  startingAuto,
  stoppingAuto,
  acknowledgingAuto,
  onStartAuto,
  onStopAuto,
  onAcknowledgeAuto,
  reviewSummary,
  onOpenReview,
  onRefresh,
  onNavigate,
  onPreview,
  onStagePlan,
  onRollback,
  onOpenSnapshots,
}: Props) {
  const { t, locale } = useI18n();
  const { graph, items, doctor, doctor_error, sources, auto_preview } = overview;
  const [deferred, setDeferred] = useState<Record<string, string>>({});
  const [holding, setHolding] = useState<string | null>(null);
  const [reason, setReason] = useState('');
  const [expanded, setExpanded] = useState(false);
  const [query, setQuery] = useState('');
  const [priority, setPriority] = useState('');
  const [source, setSource] = useState('');
  const [reach, setReach] = useState('');
  const [action, setAction] = useState('');
  const [autoFilter, setAutoFilter] = useState('');
  const [showExclusionReasons, setShowExclusionReasons] = useState(false);
  const [expandedConflictDiffs, setExpandedConflictDiffs] = useState<Record<string, boolean>>({});
  const [previewing, setPreviewing] = useState(false);
  const [delta, setDelta] = useState<{ resolved: number; restored: number }>({ resolved: 0, restored: 0 });
  const previous = useRef<Set<string> | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);
  const savedScrollTop = useRef(0);

  // 別画面から戻ったときにスクロール位置を復元する
  useLayoutEffect(() => {
    if (isViewActive && scrollRef.current) {
      scrollRef.current.scrollTop = savedScrollTop.current;
    }
  }, [isViewActive]);

  const autoCandidateByKey = useMemo(() => {
    const map = new Map<string, AutoCandidate>();
    for (const c of auto_preview.candidates) {
      map.set(c.item_key, c);
    }
    return map;
  }, [auto_preview.candidates]);

  const sourceLabel = (kind: SourceKind) => {
    switch (kind) {
      case 'core':
        return t('home.core');
      case 'doctor':
        return t('home.source.doctor');
      case 'mcp':
        return t('home.source.mcp');
      case 'spec':
        return t('home.source.spec');
      case 'prose':
        return t('home.source.prose');
      case 'run':
        return t('home.source.run');
    }
  };

  const rows = useMemo(() => {
    const diagnostics = new Map(graph.diagnostics.map((d) => [d.id, d]));
    const rules = new Map(doctor?.results.map((r) => [r.id, r]));
    return items.map((item) => {
      const d = diagnostics.get(item.diagnostic_id ?? '');
      const rule = rules.get(item.rule_id ?? '');
      const ref = d?.broken_import;
      const autoCandidate = autoCandidateByKey.get(item.key);
      const title = ref
        ? t('home.reference', { path: item.path })
        : (d?.title ?? (locale === 'ja' ? rule?.title_ja : rule?.title_en) ?? item.title ?? item.code ?? item.path);
      const detail = ref
        ? t('home.missing', { ref: ref.raw_ref })
        : (d?.detail ?? (locale === 'ja' ? rule?.message : rule?.message_en) ?? item.detail ?? '');
      const fixable = item.preview;
      const label = fixable
        ? t(rule?.id === 'CTX-001' ? 'home.create' : 'home.preview')
        : item.sources.includes('spec') && item.line
          ? t('home.openSpec', { path: item.path, line: item.line })
          : item.sources.includes('prose') && item.line
            ? t('home.openProse', { path: item.path, line: item.line })
            : item.sources.includes('mcp')
              ? t('home.openMcp')
              : item.sources.includes('run')
                ? t('home.openLab')
                : (rule || ref) && item.line
                  ? t('home.open', { path: item.path, line: item.line })
                  : t(rule ? 'home.check' : 'home.details');
      const evidence = [d?.code, rule?.id, !d && !rule ? item.code : null].filter(Boolean).join(' + ');
      const sourceText =
        rule && d
          ? t('home.both')
          : item.sources.map((s) => sourceLabel(s)).join(' + ');
      return { item, d, rule, autoCandidate, title, detail, fixable, label, evidence, sourceText };
    });
  }, [graph, items, doctor, autoCandidateByKey, locale, t]);
  type Row = (typeof rows)[number];

  const sourceErrors = useMemo(() => {
    const failed: Array<{ label: string; error: string }> = [];
    if (doctor_error || sources.doctor.state === 'error') {
      failed.push({
        label: t('home.source.doctor'),
        error: doctor_error || sources.doctor.error || '',
      });
    }
    if (sources.mcp.state === 'error') {
      failed.push({ label: t('home.source.mcp'), error: sources.mcp.error || '' });
    }
    if (sources.spec.state === 'error') {
      failed.push({ label: t('home.source.spec'), error: sources.spec.error || '' });
    }
    if (sources.prose.state === 'error') {
      failed.push({ label: t('home.source.prose'), error: sources.prose.error || '' });
    }
    return failed;
  }, [doctor_error, sources, t]);

  const pendingSources = useMemo(() => {
    const list: string[] = [];
    if (sources.mcp.state === 'pending') list.push(t('home.source.mcp'));
    if (sources.spec.state === 'pending') list.push(t('home.source.spec'));
    if (sources.prose.state === 'pending') list.push(t('home.source.prose'));
    if (sources.auto_preview.state === 'pending') list.push(t('home.auto.title'));
    return list;
  }, [sources, t]);

  useEffect(() => {
    // 追加入手（Stage 2）中や取得失敗時は増減差分を確定させない
    if (sourceErrors.length > 0 || pendingSources.length > 0) return;
    const keys = new Set(items.filter((i) => !i.sample).map((i) => i.key));
    if (previous.current) {
      const resolvedCount = [...previous.current].filter((key) => !keys.has(key)).length;
      const restoredCount = [...keys].filter((key) => !previous.current!.has(key)).length;
      if (resolvedCount > 0 || restoredCount > 0) {
        setDelta({ resolved: resolvedCount, restored: restoredCount });
      }
    }
    previous.current = keys;
  }, [items, sourceErrors.length, pendingSources.length]);

  const current = rows.filter(({ item }) => !item.sample);
  const samples = rows.filter(({ item }) => item.sample);
  const paused = current.filter(({ item }) => item.key in deferred);
  const active = current.filter(({ item }) => !(item.key in deferred));
  const issues = active.filter(({ item }) => item.priority !== 'unknown');
  const unknown = active.filter(({ item }) => item.priority === 'unknown');
  const first = issues[0] ?? unknown[0];
  const rest = issues.slice(1);
  const canExpand = active.length > 1;
  const availableSources = useMemo(() => {
    const present = new Set<SourceKind>();
    for (const r of current) {
      for (const s of r.item.sources) present.add(s);
    }
    return (['core', 'doctor', 'mcp', 'spec', 'prose', 'run'] as SourceKind[]).filter(
      (s) => s === 'core' || s === 'doctor' || present.has(s),
    );
  }, [current]);

  const matches = ({ item, title, detail, fixable, evidence }: Row) =>
    (!priority || item.priority === priority) &&
    (!reach || item.reach === reach) &&
    (!source || item.sources.includes(source as SourceKind)) &&
    (!action || (action === 'preview') === fixable) &&
    (!autoFilter || (autoFilter === 'eligible') === item.auto_eligible) &&
    [item.path, title, detail, evidence].join(' ').toLowerCase().includes(query.trim().toLowerCase());
  const visible = expanded ? active.filter(matches) : rest.slice(0, 2);
  const unavailable = !!error || loading || previewing;

  async function open(row: Row) {
    if (!row.fixable) {
      onNavigate(destination(row.item, row.d, !!row.rule), row.item);
      return;
    }
    setPreviewing(true);
    try {
      await onPreview(row.item, row.d?.quick_fix_id ?? undefined, row.autoCandidate?.plan);
    } finally {
      setPreviewing(false);
    }
  }

  function badge({ item }: Row) {
    return (
      <span className={`shrink-0 rounded-md px-2 py-1 text-[11px] font-semibold ${tones[item.priority]}`}>
        {t(`home.${item.priority}`)}
      </span>
    );
  }

  function listRow(row: Row) {
    const { item, title, evidence, label, sourceText } = row;
    const held = item.key in deferred;
    return (
      <div key={item.key} className="flex flex-wrap items-center gap-3 px-4 py-4 hover:bg-slate-700/10">
        {badge(row)}
        <div className="min-w-32 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-slate-100 break-words">{title}</span>
            {item.auto_eligible && (
              <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] font-medium text-emerald-300">
                Auto
              </span>
            )}
            {item.stale && (
              <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-medium text-amber-200">
                {t('home.stale')}
              </span>
            )}
          </div>
          <div className="mt-1 flex flex-wrap gap-x-2 text-[11px] text-slate-400">
            {item.path && (
              <span className="font-mono break-all">
                {item.path}
                {item.line ? ':' + item.line : ''}
              </span>
            )}
            <span>{sourceText}</span>
            {evidence && <span className="font-mono">{evidence}</span>}
            {expanded && <span>{t(`home.${item.reach}`)}</span>}
            {item.is_new && <span className="text-teal-300">{t('home.new')}</span>}
          </div>
          {held && (
            <div className="mt-1 text-xs text-amber-200 break-words">
              {deferred[item.key] || t('home.deferredHint')}
            </div>
          )}
        </div>
        {held ? (
          <button
            className="flex gap-1 items-center text-xs text-indigo-300"
            onClick={() => {
              const next = { ...deferred };
              delete next[item.key];
              setDeferred(next);
            }}
          >
            <Undo2 size={14} />
            {t('home.restore')}
          </button>
        ) : (
          <button
            disabled={unavailable}
            onClick={() => void open(row)}
            className="flex max-w-full items-center gap-1 text-xs font-medium text-indigo-300 hover:text-indigo-100 disabled:opacity-50"
          >
            <span className="break-all">{label}</span>
            <ChevronRight size={14} className="shrink-0" />
          </button>
        )}
      </div>
    );
  }

  const unknownEntries = unknown.filter((r) => r !== first);
  const reviewUnverified = reviewSummary?.isUnverifiedCheck ? reviewSummary : null;
  const reviewInProgress = reviewSummary && !reviewSummary.isUnverifiedCheck ? reviewSummary : null;
  const reviewMatchesFilter =
    !!reviewUnverified &&
    (!priority || priority === 'unknown') &&
    (!source || source === 'review') &&
    !reach &&
    (!action || action === 'inspect') &&
    (!autoFilter || autoFilter === 'manual') &&
    [
      reviewUnverified.title,
      reviewUnverified.testName,
      reviewUnverified.testJob,
      reviewUnverified.buggyStatusLabel,
      reviewUnverified.fixedStatusLabel,
      t('home.review.badge'),
    ]
      .join(' ')
      .toLowerCase()
      .includes(query.trim().toLowerCase());

  function reviewUnverifiedRow(summary: ConsoleReviewSummary) {
    return (
      <div
        key="pr-review-unverified"
        className="flex flex-wrap items-center gap-3 px-4 py-4 hover:bg-slate-700/10"
      >
        <span className={`shrink-0 rounded-md px-2 py-1 text-[11px] font-semibold ${tones.unknown}`}>
          {t('home.unknown')}
        </span>
        <div className="min-w-32 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-medium text-slate-100 break-words">
              {summary.title || t('nav.review.label')}
            </span>
            <span className="rounded bg-indigo-500/15 px-1.5 py-0.5 text-[10.5px] font-medium text-indigo-200">
              {t('home.review.badge')}
            </span>
          </div>
          <div className="mt-1 flex flex-wrap gap-x-2 gap-y-0.5 text-[11px] text-slate-400">
            <span>
              {t('home.review.prSummary', {
                total: summary.prCount,
                manual: summary.manualCheckedCount,
              })}
            </span>
            <span>·</span>
            <span className="font-mono break-all">
              {t('home.review.testStatus', {
                name: summary.testName || '-',
                buggy: summary.buggyStatusLabel,
                fixed: summary.fixedStatusLabel,
              })}
            </span>
          </div>
          <div className="mt-1 text-[11px] text-amber-200/90">
            {t('home.review.ciNotProof')}
          </div>
        </div>
        <button
          type="button"
          onClick={() => onOpenReview(summary.targetFieldId)}
          className="flex max-w-full items-center gap-1 text-xs font-medium text-indigo-300 hover:text-indigo-100"
        >
          <span className="break-all">{t('home.review.verifyExecution')}</span>
          <ChevronRight size={14} className="shrink-0" />
        </button>
      </div>
    );
  }

  function section(label: string, entries: Row[], extraCount = 0, extraNode?: ReactNode, defaultOpen = false) {
    const total = entries.length + extraCount;
    if (!total) return null;
    return (
      <details open={defaultOpen} className="rounded-xl border border-[#202a3c] bg-[#0d121c]">
        <summary className="cursor-pointer px-4 py-3 text-slate-300">
          {label} · {total}
        </summary>
        <div className="divide-y divide-slate-800 border-t border-slate-800">
          {extraNode}
          {entries.map(listRow)}
        </div>
      </details>
    );
  }

  const recentSnapshots = snapshots.slice(0, 3);
  const activeAutoRun = autoStatus?.active_run ?? null;
  const unverifiedAutoRun = autoStatus?.unverified_record ?? null;
  const latestFinishedAutoRun =
    autoStatus?.latest_run && autoStatus.latest_run.status !== 'running'
      ? autoStatus.latest_run
      : null;

  const autoBuckets = useMemo(() => {
    const empty = {
      resolved: [] as AutoStepRecord[],
      needsHuman: [] as AutoStepRecord[],
      rolledBack: [] as AutoStepRecord[],
      pending: [] as AutoStepRecord[],
      unverified: [] as AutoStepRecord[],
    };
    if (!latestFinishedAutoRun) return empty;
    for (const step of latestFinishedAutoRun.items) {
      if (step.status === 'resolved') empty.resolved.push(step);
      else if (step.status === 'needs_human') empty.needsHuman.push(step);
      else if (step.status === 'rolled_back' || step.status === 'rollback_deferred') {
        empty.rolledBack.push(step);
      } else if (step.status === 'unverified') empty.unverified.push(step);
      else empty.pending.push(step);
    }
    return empty;
  }, [latestFinishedAutoRun]);

  return (
    <div
      ref={scrollRef}
      onScroll={(e) => {
        savedScrollTop.current = e.currentTarget.scrollTop;
      }}
      className="h-full overflow-auto bg-[#090d15]"
    >
      <div className="max-w-[1260px] mx-auto px-5 sm:px-8 py-7 xl:py-10">
        <div className="flex flex-wrap items-center justify-between gap-3 mb-6">
          <div>
            <h1 className="text-[22px] font-semibold tracking-tight text-slate-50">{t('nav.console.label')}</h1>
            <div className="flex gap-x-4 gap-y-1 flex-wrap mt-2 text-xs text-slate-400">
              {priorities.map((p) => (
                <span key={p}>
                  {t(`home.${p}`)}{' '}
                  <b className="ml-1 text-slate-100 tabular-nums">
                    {current.filter(({ item }) => item.priority === p).length +
                      (p === 'unknown' && reviewUnverified ? 1 : 0)}
                  </b>
                </span>
              ))}
            </div>
          </div>
          <div className="flex items-center gap-4 text-xs">
            <span className="text-slate-400">
              {t('home.last')} {new Date(graph.scanned_at).toLocaleTimeString(locale)}
            </span>
            <button
              className="flex items-center gap-2 rounded-lg border border-slate-700 bg-[#131b2a] px-3 py-2 hover:bg-slate-800"
              disabled={loading}
              onClick={onRefresh}
            >
              <RefreshCw size={14} className={loading || enriching ? 'animate-spin' : ''} />
              {t(loading ? 'home.scanning' : 'home.recheck')}
            </button>
          </div>
        </div>

        {(error || sourceErrors.length > 0) && (
          <div role="alert" className="mb-4 rounded-lg border border-amber-500/30 bg-amber-500/10 p-4 text-xs text-amber-200 flex flex-wrap items-start justify-between gap-3">
            <div className="space-y-1 min-w-0 flex-1">
              <div className="font-medium">
                {error
                  ? `${t('home.failed')} ${error}`
                  : t('home.source.partialError', {
                      sources: sourceErrors.map((e) => e.label).join(', '),
                    })}
              </div>
              {!error && sourceErrors.length > 0 && (
                <ul className="space-y-0.5 text-[11px] text-amber-200/85">
                  {sourceErrors.map((e) => (
                    <li key={e.label} className="break-words">
                      {e.label}: {e.error}
                    </li>
                  ))}
                </ul>
              )}
            </div>
            <button
              type="button"
              disabled={loading}
              onClick={onRefresh}
              className="shrink-0 rounded-md border border-amber-400/40 bg-amber-500/15 px-2.5 py-1 text-[11px] font-medium text-amber-100 hover:bg-amber-500/25 disabled:opacity-50"
            >
              {t('home.source.retry')}
            </button>
          </div>
        )}

        {(enriching || pendingSources.length > 0) && !error && (
          <div
            role="status"
            className="mb-4 flex items-center gap-2 rounded-lg border border-slate-800 bg-[#0e1420] px-3.5 py-2 text-xs text-slate-300"
          >
            <Loader2 size={14} className="animate-spin text-indigo-400 shrink-0" />
            <span>
              {t('home.source.pending', {
                sources: pendingSources.join(' · ') || t('home.auto.title'),
              })}
            </span>
          </div>
        )}

        {unverifiedAutoRun && (
          <div
            role="alert"
            className="mb-4 rounded-xl border border-rose-500/45 bg-rose-950/35 p-4 text-xs text-rose-100 space-y-2.5"
          >
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div className="flex items-start gap-2.5 min-w-0 flex-1">
                <AlertTriangle size={16} className="text-rose-400 shrink-0 mt-0.5" />
                <div className="space-y-1 min-w-0">
                  <div className="font-semibold text-rose-100">{t('home.auto.unverified.title')}</div>
                  <p className="text-rose-200/90 leading-relaxed">{t('home.auto.unverified.body')}</p>
                </div>
              </div>
              <div className="flex items-center gap-2 shrink-0">
                <button
                  type="button"
                  onClick={onOpenSnapshots}
                  className="rounded-md border border-rose-400/40 bg-rose-500/15 px-2.5 py-1.5 text-xs font-medium text-rose-100 hover:bg-rose-500/25"
                >
                  {t('home.history.openAll')}
                </button>
                <button
                  type="button"
                  disabled={acknowledgingAuto}
                  onClick={() => void onAcknowledgeAuto(unverifiedAutoRun.id)}
                  className="rounded-md bg-rose-600 hover:bg-rose-500 px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-50"
                >
                  {t(acknowledgingAuto ? 'home.auto.unverified.acknowledging' : 'home.auto.unverified.acknowledge')}
                </button>
              </div>
            </div>
            {unverifiedAutoRun.items.length > 0 && (
              <div className="rounded-lg border border-rose-500/25 bg-[#160c12] divide-y divide-rose-500/20">
                {unverifiedAutoRun.items.map((item) => (
                  <div key={`${item.item_key}-${item.path}`} className="px-3 py-2 flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0">
                      <span className="font-mono text-rose-200">
                        {item.rule_id} · {item.path}
                      </span>
                      {item.snapshot_id && (
                        <span className="ml-2 font-mono text-[10.5px] text-rose-300/80">
                          snapshot: {item.snapshot_id}
                        </span>
                      )}
                      {item.detail && (
                        <div className="text-[11px] text-rose-200/80 mt-0.5">{item.detail}</div>
                      )}
                    </div>
                    {item.snapshot_id && (
                      <button
                        type="button"
                        disabled={loading || !!rollingBackId || !!activeAutoRun}
                        onClick={() => void onRollback(item.snapshot_id!)}
                        className="inline-flex items-center gap-1 rounded-md border border-rose-400/40 bg-rose-500/15 px-2.5 py-1 text-[11px] font-medium text-rose-100 hover:bg-rose-500/30 disabled:opacity-50"
                      >
                        <RotateCcw size={12} />
                        {t('home.history.rollback')}
                      </button>
                    )}
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {(delta.resolved > 0 || delta.restored > 0) && first && (
          <div className="mb-4 flex flex-wrap items-center gap-3 rounded-lg border border-teal-500/25 bg-teal-500/10 px-3.5 py-2 text-xs text-teal-200">
            {delta.resolved > 0 && <span>{t('home.resolved', { count: delta.resolved })}</span>}
            {delta.restored > 0 && <span>{t('home.restored', { count: delta.restored })}</span>}
          </div>
        )}

        <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_260px] xl:grid-cols-[minmax(0,1fr)_292px]">
          <div className="min-w-0 space-y-4">
            {!expanded && first && (
              <section className="rounded-2xl border border-indigo-400/30 bg-linear-to-br from-[#19213d] to-[#101623] p-5 sm:p-6">
                <div className="flex items-center gap-3 text-sm font-semibold text-indigo-200">
                  <ListOrdered size={18} />
                  {t(first.item.priority === 'unknown' ? 'home.unknown' : 'home.next')}
                  {badge(first)}
                  {first.item.is_new && <span className="text-xs text-teal-300">{t('home.new')}</span>}
                  {first.item.stale && (
                    <span className="rounded bg-amber-500/15 px-1.5 py-0.5 text-[11px] font-medium text-amber-200">
                      {t('home.stale')}
                    </span>
                  )}
                </div>
                <h2 className="mt-5 text-xl font-semibold text-white break-words">{first.title}</h2>
                <p className="mt-2 text-[13px] leading-relaxed text-slate-300 break-words">{first.detail}</p>
                {first.item.path && (
                  <div className="mt-4 flex items-center gap-2 text-xs font-mono text-slate-300">
                    <FileCode2 size={15} className="text-slate-400 shrink-0" />
                    <span className="break-all">
                      {first.item.path}
                      {first.item.line ? ':' + first.item.line : ''}
                    </span>
                  </div>
                )}
                <div className="mt-2 flex flex-wrap gap-x-2 gap-y-1 text-xs text-slate-400">
                  <span>{t(`home.${first.item.reach}`)}</span>
                  <span>·</span>
                  <span>{first.sourceText}</span>
                  {first.evidence && <span className="font-mono">{first.evidence}</span>}
                  {first.item.auto_exclusion && (
                    <>
                      <span>·</span>
                      <span>{t(`home.auto.reason.${first.item.auto_exclusion}`)}</span>
                    </>
                  )}
                </div>
                <div className="mt-6 flex flex-wrap items-center gap-4">
                  <button
                    onClick={() => void open(first)}
                    disabled={unavailable}
                    className="flex max-w-full items-center gap-3 rounded-lg bg-indigo-600 hover:bg-indigo-500 px-4 py-2.5 font-medium text-white disabled:opacity-50"
                  >
                    <span className="break-all">{first.label}</span>
                    <ArrowRight size={16} className="shrink-0" />
                  </button>
                  {holding !== first.item.key && (
                    <button
                      onClick={() => {
                        setReason('');
                        setHolding(first.item.key);
                      }}
                      className="flex items-center gap-1.5 text-xs text-slate-300 hover:text-white"
                    >
                      <Clock3 size={14} />
                      {t('home.hold')}
                    </button>
                  )}
                </div>
                {holding === first.item.key && (
                  <form
                    className="mt-3 flex flex-wrap items-center gap-3"
                    onSubmit={(e) => {
                      e.preventDefault();
                      setDeferred({ ...deferred, [first.item.key]: reason.trim() });
                      setHolding(null);
                    }}
                  >
                    <input
                      autoFocus
                      className={inputStyle + ' flex-1'}
                      placeholder={t('home.holdReason')}
                      value={reason}
                      onChange={(e) => setReason(e.target.value)}
                    />
                    <button type="submit" className="text-indigo-200">
                      {t('home.hold')}
                    </button>
                    <button type="button" onClick={() => setHolding(null)}>
                      {t('home.cancel')}
                    </button>
                  </form>
                )}
              </section>
            )}
            {!first && !reviewUnverified && !error && sourceErrors.length === 0 && pendingSources.length === 0 && (
              <div className="rounded-xl border border-slate-800 p-6 space-y-2">
                {paused.length ? <Clock3 /> : <CheckCircle2 className="text-teal-400" />}
                <h2 className="text-lg">{t(paused.length ? 'home.pending' : 'home.clear')}</h2>
                {delta.resolved > 0 && <p className="text-sm text-teal-300">{t('home.resolved', { count: delta.resolved })}</p>}
              </div>
            )}
            {reviewInProgress && (
              <section className="rounded-xl border border-indigo-400/25 bg-[#101726] px-4 py-4 flex flex-wrap items-center justify-between gap-3">
                <div className="min-w-32 flex-1">
                  <div className="flex flex-wrap items-center gap-2 text-xs">
                    <span className="inline-flex items-center gap-1 rounded-md bg-indigo-500/15 px-2 py-0.5 font-semibold text-indigo-200">
                      <ClipboardCheck size={13} />
                      {t('home.review.badge')}
                    </span>
                    <span className="text-slate-300 font-medium break-words">
                      {reviewInProgress.title || t('nav.review.label')}
                    </span>
                  </div>
                  <div className="mt-1.5 flex flex-wrap gap-x-2 gap-y-0.5 text-[11px] text-slate-400">
                    <span>
                      {reviewInProgress.actionKind === 'missing_field' && reviewInProgress.nextMissing
                        ? t('home.review.missingHint', {
                            count: reviewInProgress.evaluation.missing.length,
                            label: reviewInProgress.nextMissing.label,
                          })
                        : reviewInProgress.evaluation.statusLabel}
                    </span>
                    <span>·</span>
                    <span>
                      {t('home.review.prSummary', {
                        total: reviewInProgress.prCount,
                        manual: reviewInProgress.manualCheckedCount,
                      })}
                    </span>
                    <span>·</span>
                    <span>{t('home.review.memoryNotice')}</span>
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => onOpenReview(reviewInProgress.targetFieldId)}
                  className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-400/40 bg-indigo-600/20 px-3 py-1.5 text-xs font-medium text-indigo-100 hover:bg-indigo-600/30 transition"
                >
                  <span>
                    {t(
                      reviewInProgress.actionKind === 'missing_field'
                        ? 'home.review.nextMissing'
                        : 'home.review.continue',
                    )}
                  </span>
                  <ChevronRight size={14} className="shrink-0" />
                </button>
              </section>
            )}
            {(expanded || canExpand) && (
              <section>
                <div className="flex items-center justify-between pt-3 pb-3">
                  <h2 className="text-sm font-semibold">
                    {t(expanded || !rest.length ? 'home.list' : 'home.nextList')}
                    <span className="ml-2 font-normal text-slate-400">
                      {expanded ? visible.length : rest.length || active.length}
                    </span>
                  </h2>
                  <button
                    className="text-xs text-indigo-300 hover:text-indigo-100"
                    onClick={() => setExpanded(!expanded)}
                  >
                    {t(expanded ? 'home.less' : 'home.show')}
                  </button>
                </div>
                {expanded && (
                  <div className="mb-3 flex flex-wrap gap-2">
                    <label className={inputStyle + ' flex items-center gap-2 flex-1 min-w-44'}>
                      <Search size={14} />
                      <input
                        className="flex-1 min-w-0 outline-none"
                        value={query}
                        onChange={(e) => setQuery(e.target.value)}
                        placeholder={t('home.search')}
                      />
                    </label>
                    <select
                      aria-label={t('home.priority')}
                      className={inputStyle}
                      value={priority}
                      onChange={(e) => setPriority(e.target.value)}
                    >
                      <option value="">{t('home.priority')}</option>
                      {priorities.map((p) => (
                        <option key={p} value={p}>
                          {t(`home.${p}`)}
                        </option>
                      ))}
                    </select>
                    <select
                      aria-label={t('home.source')}
                      className={inputStyle}
                      value={source}
                      onChange={(e) => setSource(e.target.value)}
                    >
                      <option value="">{t('home.source')}</option>
                      {availableSources.map((s) => (
                        <option key={s} value={s}>
                          {sourceLabel(s)}
                        </option>
                      ))}
                      {reviewUnverified && <option value="review">{t('home.review.badge')}</option>}
                    </select>
                    <select
                      aria-label={t('home.why')}
                      className={inputStyle}
                      value={reach}
                      onChange={(e) => setReach(e.target.value)}
                    >
                      <option value="">{t('home.why')}</option>
                      {(['root', 'multiple', 'local'] as const).map((r) => (
                        <option key={r} value={r}>
                          {t(`home.${r}`)}
                        </option>
                      ))}
                    </select>
                    <select
                      aria-label={t('home.action')}
                      className={inputStyle}
                      value={action}
                      onChange={(e) => setAction(e.target.value)}
                    >
                      <option value="">{t('home.action')}</option>
                      <option value="preview">{t('home.preview')}</option>
                      <option value="inspect">{t('home.check')}</option>
                    </select>
                    <select
                      aria-label={t('home.autoFilter')}
                      className={inputStyle}
                      value={autoFilter}
                      onChange={(e) => setAutoFilter(e.target.value)}
                    >
                      <option value="">{t('home.autoFilter')}</option>
                      <option value="eligible">{t('home.autoFilter.eligible')}</option>
                      <option value="manual">{t('home.autoFilter.manual')}</option>
                    </select>
                  </div>
                )}
                {visible.length > 0 || (expanded && reviewMatchesFilter) ? (
                  <div className="rounded-xl border border-[#202a3c] bg-[#0f1521] divide-y divide-[#202a3c]">
                    {visible.map(listRow)}
                    {expanded && reviewMatchesFilter && reviewUnverified && reviewUnverifiedRow(reviewUnverified)}
                  </div>
                ) : (
                  expanded && <p className="py-5 text-slate-400">{t('home.empty')}</p>
                )}
              </section>
            )}
            {!expanded &&
              section(
                t('home.unknown'),
                unknownEntries,
                reviewUnverified ? 1 : 0,
                reviewUnverified ? reviewUnverifiedRow(reviewUnverified) : null,
                !!reviewUnverified,
              )}
            {section(t('home.deferred'), paused)}
            {section(t('home.sample'), samples)}

            {/* 完全Auto（開始前の対象・差分・停止条件提示 / 実行中 / 実行結果4分類） */}
            <section className="rounded-xl border border-[#202a3c] bg-[#0e1420] p-4 space-y-3">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2.5 text-xs">
                  <span className="inline-flex items-center gap-1.5 font-semibold text-slate-200">
                    <Sparkles size={14} className="text-emerald-400" />
                    {t('home.auto.title')}
                  </span>
                  <span className="text-slate-100 font-medium">
                    {activeAutoRun
                      ? t('home.auto.runningProgress', {
                          resolved: activeAutoRun.items.filter((i) => i.status === 'resolved').length,
                          remaining: activeAutoRun.remaining_count,
                        })
                      : auto_preview.status === 'pending'
                        ? t('home.auto.scanning')
                        : t('home.auto.count', { count: auto_preview.candidates.length })}
                  </span>
                  <span className="rounded bg-slate-800 px-1.5 py-0.5 text-[10.5px] text-slate-400">
                    {t('home.auto.stopRule', {
                      items: auto_preview.stop_conditions.max_items,
                      minutes: auto_preview.stop_conditions.max_minutes,
                    })}
                  </span>
                </div>
                <div className="flex items-center gap-3">
                  {auto_preview.status === 'ready' && (
                    <button
                      type="button"
                      onClick={() => setShowExclusionReasons((v) => !v)}
                      className="text-xs text-indigo-300 hover:text-indigo-100"
                    >
                      {t(showExclusionReasons ? 'home.auto.hideReasons' : 'home.auto.reasons')}
                      {auto_preview.excluded.length > 0 && ` (${auto_preview.excluded.length})`}
                    </button>
                  )}
                  {activeAutoRun ? (
                    <button
                      type="button"
                      disabled={stoppingAuto || activeAutoRun.stop_requested}
                      onClick={() => void onStopAuto()}
                      className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 px-3 py-1.5 text-xs font-semibold text-white disabled:opacity-60"
                    >
                      <Square size={12} className="fill-current" />
                      {t(activeAutoRun.stop_requested || stoppingAuto ? 'home.auto.stopping' : 'home.auto.stop')}
                    </button>
                  ) : (
                    auto_preview.status === 'ready' &&
                    auto_preview.candidates.length > 0 && (
                      <button
                        type="button"
                        disabled={
                          unavailable ||
                          enriching ||
                          startingAuto ||
                          !!unverifiedAutoRun ||
                          sourceErrors.length > 0
                        }
                        onClick={() => void onStartAuto(auto_preview.candidates)}
                        className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 px-3.5 py-1.5 text-xs font-semibold text-white disabled:opacity-50 transition"
                      >
                        {startingAuto ? (
                          <Loader2 size={13} className="animate-spin" />
                        ) : (
                          <Play size={12} className="fill-current" />
                        )}
                        {t(startingAuto ? 'home.auto.starting' : 'home.auto.start')}
                      </button>
                    )
                  )}
                </div>
              </div>

              {activeAutoRun && (
                <div className="rounded-lg border border-emerald-500/35 bg-emerald-950/25 px-3.5 py-3 text-xs space-y-1.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <Loader2 size={14} className="animate-spin text-emerald-400 shrink-0" />
                    <span className="font-semibold text-emerald-200">
                      {t(`home.auto.phase.${activeAutoRun.current_item?.phase ?? activeAutoRun.phase}`)}
                    </span>
                    {activeAutoRun.current_item && (
                      <span className="font-mono text-slate-100 break-all">
                        {activeAutoRun.current_item.rule_id} · {activeAutoRun.current_item.path}
                      </span>
                    )}
                  </div>
                  {activeAutoRun.current_item?.verification && (
                    <div className="text-[11px] text-slate-300">
                      {activeAutoRun.current_item.verification}
                    </div>
                  )}
                </div>
              )}

              {!activeAutoRun && auto_preview.status === 'ready' && auto_preview.candidates.length === 0 && (
                <div className="text-xs text-slate-400">{t('home.auto.zeroHint')}</div>
              )}

              {!activeAutoRun && auto_preview.candidates.length > 0 && (
                <>
                  <div className="text-[11.5px] text-slate-300">
                    {t('home.auto.startScope', {
                      count: auto_preview.candidates.length,
                      items: auto_preview.stop_conditions.max_items,
                      minutes: auto_preview.stop_conditions.max_minutes,
                    })}
                  </div>
                  <div className="divide-y divide-slate-800 rounded-lg border border-emerald-500/25 bg-[#0b121c]">
                    {auto_preview.candidates.map((cand) => (
                      <div key={cand.item_key} className="flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5 text-xs">
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 font-mono text-[10.5px] text-emerald-300">
                              {cand.rule_id}
                            </span>
                            <span className="font-mono text-slate-200 break-all">{cand.path}</span>
                          </div>
                          <div className="mt-1 flex flex-wrap gap-x-2 text-[11px] text-slate-400">
                            <span>{cand.verification}</span>
                            <span className="font-mono text-slate-500">
                              {cand.before_sha256.slice(0, 7)} → {cand.after_sha256.slice(0, 7)}
                            </span>
                          </div>
                        </div>
                        <button
                          type="button"
                          disabled={unavailable}
                          onClick={() => onStagePlan(cand.plan)}
                          className="inline-flex items-center gap-1.5 rounded-md border border-emerald-500/40 bg-emerald-500/10 px-2.5 py-1 text-xs font-medium text-emerald-200 hover:bg-emerald-500/20 disabled:opacity-50"
                        >
                          <FileDiff size={13} />
                          {t('home.auto.previewCandidate')}
                        </button>
                      </div>
                    ))}
                  </div>
                </>
              )}

              {showExclusionReasons && (
                <div className="space-y-2 rounded-lg border border-slate-800 bg-[#0b1019] p-3 text-xs">
                  <div className="text-[11px] text-slate-400">
                    {t('home.auto.stopRule', {
                      items: auto_preview.stop_conditions.max_items,
                      minutes: auto_preview.stop_conditions.max_minutes,
                    })}
                  </div>
                  {auto_preview.excluded.length === 0 ? (
                    <div className="text-slate-400">{t('home.auto.noneExcluded')}</div>
                  ) : (
                    <ul className="divide-y divide-slate-800/80">
                      {auto_preview.excluded.map((ex) => (
                        <li key={ex.item_key} className="py-1.5 flex flex-wrap items-baseline justify-between gap-2">
                          <span className="font-mono text-[11px] text-slate-300 break-all">
                            {ex.code}
                            {ex.path ? ` · ${ex.path}` : ''}
                          </span>
                          <span className="text-[11px] text-slate-400">
                            {t(`home.auto.reason.${ex.reason}`)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              )}

              {/* 完了・停止後の4分類サマリ（解消 / 人の判断待ち / 復元 / 未着手） */}
              {!activeAutoRun && latestFinishedAutoRun && (
                <div className="rounded-lg border border-slate-800 bg-[#0b1019] p-3.5 space-y-3 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-semibold text-slate-200">{t('home.auto.result.title')}</span>
                      <span
                        className={`rounded px-1.5 py-0.5 text-[10.5px] font-semibold ${
                          latestFinishedAutoRun.status === 'completed'
                            ? 'bg-emerald-500/15 text-emerald-300'
                            : latestFinishedAutoRun.status === 'stopped'
                              ? 'bg-amber-500/15 text-amber-200'
                              : 'bg-rose-500/15 text-rose-300'
                        }`}
                      >
                        {t(`home.auto.status.${latestFinishedAutoRun.status}`)}
                      </span>
                      {latestFinishedAutoRun.finished_at && (
                        <span className="text-[11px] text-slate-500">
                          {new Date(latestFinishedAutoRun.finished_at).toLocaleTimeString(locale)}
                        </span>
                      )}
                    </div>
                    <div className="flex flex-wrap gap-2 text-[11px] text-slate-400 tabular-nums">
                      <span>{t('home.auto.result.resolved')} {autoBuckets.resolved.length}</span>
                      <span>·</span>
                      <span>{t('home.auto.result.needsHuman')} {autoBuckets.needsHuman.length}</span>
                      <span>·</span>
                      <span>{t('home.auto.result.rolledBack')} {autoBuckets.rolledBack.length}</span>
                      <span>·</span>
                      <span>{t('home.auto.result.pending')} {autoBuckets.pending.length}</span>
                    </div>
                  </div>

                  {latestFinishedAutoRun.stop_reason && (
                    <div className="text-[11.5px] text-slate-300">
                      {t(`home.auto.stopReason.${latestFinishedAutoRun.stop_reason}`)}
                      {latestFinishedAutoRun.stop_detail && (
                        <span className="text-slate-400"> — {latestFinishedAutoRun.stop_detail}</span>
                      )}
                    </div>
                  )}

                  {autoBuckets.resolved.length > 0 && (
                    <div className="space-y-1">
                      <div className="text-[11px] font-semibold text-emerald-300">
                        {t('home.auto.result.resolved')} ({autoBuckets.resolved.length})
                      </div>
                      <div className="divide-y divide-slate-800/80 rounded border border-emerald-500/20 bg-[#0d1520]">
                        {autoBuckets.resolved.map((step) => (
                          <div key={`${step.item_key}-resolved`} className="px-3 py-2 flex flex-wrap items-center justify-between gap-2">
                            <div className="min-w-0 flex-1">
                              <div className="font-mono text-slate-200 break-all">
                                {step.rule_id} · {step.path}
                              </div>
                              {step.detail && <div className="text-[11px] text-slate-400 mt-0.5">{step.detail}</div>}
                            </div>
                            {step.snapshot_id && (
                              <button
                                type="button"
                                disabled={loading || !!rollingBackId}
                                onClick={() => void onRollback(step.snapshot_id!)}
                                className="inline-flex items-center gap-1 rounded border border-slate-700 bg-[#151e30] px-2 py-1 text-[11px] text-slate-200 hover:bg-rose-600/80 hover:border-rose-500 hover:text-white disabled:opacity-50"
                              >
                                <RotateCcw size={12} />
                                {t('home.history.rollback')}
                              </button>
                            )}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {autoBuckets.rolledBack.length > 0 && (
                    <div className="space-y-1">
                      <div className="text-[11px] font-semibold text-rose-300">
                        {t('home.auto.result.rolledBack')} ({autoBuckets.rolledBack.length})
                      </div>
                      <div className="divide-y divide-slate-800/80 rounded border border-rose-500/25 bg-[#150e16]">
                        {autoBuckets.rolledBack.map((step) => {
                          const diffKey = `${latestFinishedAutoRun.id}:${step.item_key}`;
                          const diffOpen = !!expandedConflictDiffs[diffKey];
                          const conflicts = step.rollback_conflicts ?? [];
                          return (
                            <div key={`${step.item_key}-rb`} className="px-3 py-2 space-y-1.5">
                              <div className="flex flex-wrap items-center justify-between gap-2">
                                <div className="flex flex-wrap items-center gap-2 min-w-0">
                                  <span className="font-mono text-slate-200 break-all">
                                    {step.rule_id} · {step.path}
                                  </span>
                                  {step.status === 'rollback_deferred' && (
                                    <span className="rounded bg-amber-500/20 px-1.5 py-0.5 text-[10.5px] font-semibold text-amber-200">
                                      {t('home.auto.result.rollbackDeferredTag')}
                                    </span>
                                  )}
                                </div>
                                {conflicts.length > 0 && (
                                  <button
                                    type="button"
                                    onClick={() =>
                                      setExpandedConflictDiffs((prev) => ({
                                        ...prev,
                                        [diffKey]: !prev[diffKey],
                                      }))
                                    }
                                    className="text-[11px] text-amber-200 hover:text-amber-100"
                                  >
                                    {t(diffOpen ? 'home.auto.result.hideDiff' : 'home.auto.result.showDiff')}
                                  </button>
                                )}
                              </div>
                              {step.detail && (
                                <div className="text-[11px] text-rose-200/90 break-words">{step.detail}</div>
                              )}
                              {diffOpen &&
                                conflicts.map((c) => (
                                  <div
                                    key={c.rel_path}
                                    className="rounded border border-amber-500/30 bg-[#0b0e16] p-2 space-y-1"
                                  >
                                    <div className="text-[11px] text-amber-200">
                                      {c.rel_path}: {c.reason}
                                    </div>
                                    <pre className="overflow-x-auto text-[11px] font-mono leading-relaxed text-slate-200 whitespace-pre-wrap">
                                      {c.unified_diff}
                                    </pre>
                                  </div>
                                ))}
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}

                  {autoBuckets.needsHuman.length > 0 && (
                    <div className="space-y-1">
                      <div className="text-[11px] font-semibold text-amber-200">
                        {t('home.auto.result.needsHuman')} ({autoBuckets.needsHuman.length})
                      </div>
                      <div className="divide-y divide-slate-800/80 rounded border border-amber-500/20 bg-[#14131a]">
                        {autoBuckets.needsHuman.map((step) => (
                          <div key={`${step.item_key}-human`} className="px-3 py-2">
                            <div className="font-mono text-slate-200 break-all">
                              {step.rule_id} · {step.path}
                            </div>
                            {step.detail && <div className="text-[11px] text-slate-400 mt-0.5">{step.detail}</div>}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {autoBuckets.pending.length > 0 && (
                    <div className="space-y-1">
                      <div className="text-[11px] font-semibold text-slate-400">
                        {t('home.auto.result.pending')} ({autoBuckets.pending.length})
                      </div>
                      <div className="divide-y divide-slate-800/80 rounded border border-slate-800 bg-[#0d111a]">
                        {autoBuckets.pending.map((step) => (
                          <div key={`${step.item_key}-pending`} className="px-3 py-2 font-mono text-slate-300 break-all">
                            {step.rule_id} · {step.path}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {first && (
                    <div className="text-[11px] text-indigo-300/90 pt-0.5">
                      {t('home.auto.result.backToTop')}
                    </div>
                  )}
                </div>
              )}
            </section>

            {/* 履歴（適用スナップショットと即時復元） */}
            <section className="rounded-xl border border-[#202a3c] bg-[#0e1420] p-4 space-y-2.5">
              <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                <div className="flex items-center gap-2.5">
                  <span className="inline-flex items-center gap-1.5 font-semibold text-slate-200">
                    <History size={14} className="text-sky-400" />
                    {t('home.history.title')}
                  </span>
                  <span className="text-slate-400">
                    {snapshots.length === 0
                      ? t('home.history.empty')
                      : t('home.history.count', { count: snapshots.length })}
                  </span>
                </div>
                {snapshots.length > 0 && (
                  <button
                    type="button"
                    onClick={onOpenSnapshots}
                    className="text-xs text-indigo-300 hover:text-indigo-100"
                  >
                    {t('home.history.openAll')}
                  </button>
                )}
              </div>

              {recentSnapshots.length > 0 && (
                <div className="divide-y divide-slate-800 rounded-lg border border-slate-800/90 bg-[#0b1019]">
                  {recentSnapshots.map((snap) => {
                    const busy = rollingBackId === snap.id;
                    return (
                      <div key={snap.id} className="flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5 text-xs">
                        <div className="min-w-0 flex-1">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-mono text-[10.5px] text-sky-300">{snap.id}</span>
                            <span className="text-slate-200 font-medium break-words">{snap.title}</span>
                          </div>
                          <div className="mt-0.5 font-mono text-[11px] text-slate-400 truncate">
                            {snap.files.join(', ')}
                          </div>
                        </div>
                        <button
                          type="button"
                          disabled={loading || !!rollingBackId || !!activeAutoRun}
                          onClick={() => void onRollback(snap.id)}
                          className="inline-flex items-center gap-1.5 rounded-md border border-slate-700 bg-[#151e30] px-2.5 py-1 text-xs font-medium text-slate-200 hover:bg-rose-600/80 hover:border-rose-500 hover:text-white disabled:opacity-50 transition"
                        >
                          <RotateCcw size={13} className={busy ? 'animate-spin' : ''} />
                          {t(busy ? 'home.history.rollingBack' : 'home.history.rollback')}
                        </button>
                      </div>
                    );
                  })}
                </div>
              )}
            </section>
          </div>
          <nav
            aria-label={t('home.tools')}
            className="rounded-xl border border-[#202a3c] bg-[#0e141f] px-4 pt-4 pb-3 self-start"
          >
            <h2 className="font-semibold text-sm px-1">{t('home.tools')}</h2>
            {NAV_ITEMS.map(
              ({ id, icon: Icon, group, labelKey, shortKey }, i) =>
                id !== 'console' && (
                  <div key={id}>
                    {NAV_ITEMS[i - 1]?.group !== group && (
                      <h3 className="mt-4 mb-1 text-[11px] px-1 text-slate-400">{t(group)}</h3>
                    )}
                    <button
                      className="group w-full flex items-center gap-2 rounded-md p-2 hover:bg-indigo-500/10 text-left"
                      title={t(labelKey)}
                      onClick={() => onNavigate(id)}
                    >
                      <Icon size={15} className="text-indigo-300 shrink-0" />
                      <span className="text-xs font-medium">{t(shortKey)}</span>
                      <span className="ml-auto text-right text-[11px] text-slate-400 group-hover:text-indigo-200">
                        {t(`home.tools.${id}`)}
                      </span>
                    </button>
                  </div>
                ),
            )}
          </nav>
        </div>
      </div>
    </div>
  );
}
