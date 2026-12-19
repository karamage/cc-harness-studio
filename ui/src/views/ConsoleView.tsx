import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import {
  ArrowRight,
  CheckCircle2,
  ChevronRight,
  ClipboardCheck,
  Clock3,
  FileCode2,
  ListOrdered,
  RefreshCw,
  Search,
  Undo2,
} from 'lucide-react';
import { useI18n } from '../i18n';
import { NAV_ITEMS } from '../navigation';
import type { ConsoleReviewSummary } from '../review/model';
import type { Diagnostic, Improvement, Overview, StudioView } from '../types';

type Props = {
  overview: Overview;
  loading: boolean;
  error: string;
  reviewSummary: ConsoleReviewSummary | null;
  onOpenReview: (targetFieldId?: string | null) => void;
  onRefresh: () => void;
  onNavigate: (view: StudioView, focus?: Improvement) => void;
  onPreview: (item: Improvement, fixId?: string) => Promise<void>;
};

const tones = {
  critical: 'text-rose-300 bg-rose-400/10',
  warning: 'text-amber-300 bg-amber-400/10',
  improvement: 'text-sky-300 bg-sky-400/10',
  unknown: 'text-slate-300 bg-slate-400/10',
};
const priorities = Object.keys(tones) as Improvement['priority'][];
const inputStyle = 'rounded-lg border border-slate-700/70 bg-[#0d1320] px-2.5 py-2 text-xs text-slate-300';

function destination(d?: Diagnostic): StudioView {
  if (d?.broken_import) return 'topology';
  if (d?.target_node_id?.startsWith('wf:')) return 'loops';
  if (d?.category === 'Guardrails') return 'guardrails';
  if (d?.target_node_id) return 'context';
  return 'lab';
}

export function ConsoleView({
  overview,
  loading,
  error,
  reviewSummary,
  onOpenReview,
  onRefresh,
  onNavigate,
  onPreview,
}: Props) {
  const { t, locale } = useI18n();
  const { graph, items, doctor, doctor_error } = overview;
  const [deferred, setDeferred] = useState<Record<string, string>>({});
  const [holding, setHolding] = useState<string | null>(null);
  const [reason, setReason] = useState('');
  const [expanded, setExpanded] = useState(false);
  const [query, setQuery] = useState('');
  const [priority, setPriority] = useState('');
  const [source, setSource] = useState('');
  const [reach, setReach] = useState('');
  const [action, setAction] = useState('');
  const [previewing, setPreviewing] = useState(false);
  const [resolved, setResolved] = useState(0);
  const previous = useRef<Set<string> | null>(null);

  const rows = useMemo(() => {
    const diagnostics = new Map(graph.diagnostics.map((d) => [d.id, d]));
    const rules = new Map(doctor?.results.map((r) => [r.id, r]));
    return items.map((item) => {
      const d = diagnostics.get(item.diagnostic_id ?? '');
      const rule = rules.get(item.rule_id ?? '');
      const ref = d?.broken_import;
      const title = ref
        ? t('home.reference', { path: item.path })
        : (d?.title ?? (locale === 'ja' ? rule?.title_ja : rule?.title_en));
      const detail = ref
        ? t('home.missing', { ref: ref.raw_ref })
        : (d?.detail ?? (locale === 'ja' ? rule?.message : rule?.message_en));
      const fixable = item.preview;
      const label = fixable
        ? t(rule?.id === 'CTX-001' ? 'home.create' : 'home.preview')
        : (rule || ref) && item.line
          ? t('home.open', { path: item.path, line: item.line })
          : t(rule ? 'home.check' : 'home.details');
      const evidence = [d?.code, rule?.id].filter(Boolean).join(' + ');
      return { item, d, rule, title, detail, fixable, label, evidence };
    });
  }, [graph, items, doctor, locale, t]);
  type Row = (typeof rows)[number];

  useEffect(() => {
    if (doctor_error) return;
    const keys = new Set(items.filter((i) => !i.sample).map((i) => i.key));
    if (previous.current) setResolved([...previous.current].filter((key) => !keys.has(key)).length);
    previous.current = keys;
  }, [items, doctor_error]);

  const current = rows.filter(({ item }) => !item.sample);
  const samples = rows.filter(({ item }) => item.sample);
  const paused = current.filter(({ item }) => item.key in deferred);
  const active = current.filter(({ item }) => !(item.key in deferred));
  const issues = active.filter(({ item }) => item.priority !== 'unknown');
  const unknown = active.filter(({ item }) => item.priority === 'unknown');
  const first = issues[0] ?? unknown[0];
  const rest = issues.slice(1);
  const canExpand = active.length > 1;
  const matches = ({ item, d, rule, title, detail, fixable, evidence }: Row) =>
    (!priority || item.priority === priority) &&
    (!reach || item.reach === reach) &&
    (!source || (source === 'core' ? d : source === 'doctor' ? rule : false)) &&
    (!action || (action === 'preview') === fixable) &&
    [item.path, title, detail, evidence].join(' ').toLowerCase().includes(query.trim().toLowerCase());
  const visible = expanded ? active.filter(matches) : rest.slice(0, 2);
  const unavailable = !!error || loading || previewing;

  async function open(row: Row) {
    if (!row.fixable) {
      onNavigate(row.rule ? 'doctor' : destination(row.d), row.item);
      return;
    }
    setPreviewing(true);
    try {
      await onPreview(row.item, row.d?.quick_fix_id ?? undefined);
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
    const { item, title, evidence, label } = row;
    const held = item.key in deferred;
    return (
      <div key={item.key} className="flex flex-wrap items-center gap-3 px-4 py-4 hover:bg-slate-700/10">
        {badge(row)}
        <div className="min-w-32 flex-1">
          <div className="font-medium text-slate-100 break-words">{title}</div>
          <div className="mt-1 flex flex-wrap gap-x-2 text-[11px] text-slate-400">
            <span className="font-mono break-all">
              {item.path}
              {item.line ? ':' + item.line : ''}
            </span>
            <span>{evidence}</span>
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

  return (
    <div className="h-full overflow-auto bg-[#090d15]">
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
              <RefreshCw size={14} className={loading ? 'animate-spin' : ''} />
              {t(loading ? 'home.scanning' : 'home.recheck')}
            </button>
          </div>
        </div>
        {(error || doctor_error) && (
          <div role="alert" className="mb-4 rounded-lg bg-amber-500/10 p-4 text-amber-200">
            {t(error ? 'home.failed' : 'home.partial')} {error || doctor_error}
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
                  <span>{first.rule && first.d ? t('home.both') : first.rule ? 'Doctor' : t('home.core')}</span>
                  <span className="font-mono">{first.evidence}</span>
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
            {!first && !reviewUnverified && !error && !doctor_error && (
              <div className="rounded-xl border border-slate-800 p-6 space-y-2">
                {paused.length ? <Clock3 /> : <CheckCircle2 className="text-teal-400" />}
                <h2 className="text-lg">{t(paused.length ? 'home.pending' : 'home.clear')}</h2>
                {resolved > 0 && <p>{t('home.resolved', { count: resolved })}</p>}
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
                      <option value="core">{t('home.core')}</option>
                      <option value="doctor">Doctor</option>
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
