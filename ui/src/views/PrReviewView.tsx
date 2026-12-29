import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowRight,
  Bot,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronRight,
  ClipboardCopy,
  Copy,
  Download,
  ExternalLink,
  FileCheck2,
  FileCode2,
  GitPullRequest,
  History,
  Layers,
  ListChecks,
  Loader2,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Shield,
  Sparkles,
  Trash2,
  Upload,
  Wrench,
  X,
} from 'lucide-react';
import { useI18n, type Locale } from '../i18n';
import { copyText as writeClipboard } from '../clipboard';
import type { HarnessGraph, StudioView, TransactionPlan } from '../types';
import { prReviewApi } from '../pr-review/api';
import {
  CATEGORY_LABELS,
  MECHANIZABILITY_META,
  MECHANISM_LABELS,
  PAST_BUG_META,
  STATUS_META,
  pastBugKind,
  type AiPlanResult,
  type AiPreflightReport,
  type ApplyTargetKind,
  type ImprovementActionItem,
  type ImprovementStatus,
  type Mechanizability,
  type MechanismKind,
  type PatternCategory,
  type PrReviewPreflight,
  type PrReviewWorkspaceState,
  type RecurringPattern,
  type ReviewSignal,
  type ScanEngine,
} from '../pr-review/types';

type TabId = 'improvements' | 'patterns' | 'prs' | 'history';

export interface PrReviewViewProps {
  graph: HarnessGraph;
  onStagePlan: (plan: TransactionPlan) => void;
  onJumpToView: (view: StudioView) => void;
  onStateUpdated?: (state: PrReviewWorkspaceState) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

const PRIORITY_BADGE: Record<string, string> = {
  high: 'bg-rose-500/15 text-rose-300 border-rose-500/40',
  medium: 'bg-amber-500/15 text-amber-300 border-amber-500/40',
  low: 'bg-slate-600/25 text-slate-300 border-slate-600/50',
};

const ALL_STATUSES: ImprovementStatus[] = [
  'open',
  'in_progress',
  'implemented',
  'verified',
  'wont_fix',
];

const ALL_CATEGORIES = Object.keys(CATEGORY_LABELS) as PatternCategory[];
const ALL_MECHANISMS = Object.keys(MECHANISM_LABELS) as MechanismKind[];

function formatDateTime(iso: string | null | undefined): string {
  if (!iso) return '-';
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return d.toLocaleString(undefined, {
    month: '2-digit',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
}

function buildGithubIssueMarkdown(
  item: ImprovementActionItem,
  pattern: RecurringPattern | undefined,
  repoSlug: string | null,
  locale: Locale,
): string {
  const tr = (en: string, ja: string) => (locale === 'ja' ? ja : en);
  const prs = item.evidence_prs.map((n) => `#${n}`).join(', ') || tr('none', 'なし');
  const paths =
    item.affected_paths.map((p) => `\`${p}\``).join(', ') ||
    tr('the whole repository', 'リポジトリ全体');
  const evidence = pattern
    ? pattern.signals
        .slice(0, 5)
        .map((s) => `- PR #${s.pr_number} (${s.author}): ${s.excerpt}`)
        .join('\n')
    : `- ${tr('Target PRs', '対象 PR')}: ${prs}`;
  const { baseline_pr_count: first, latest_pr_count: latest } = item;

  return [
    `## [${tr('Automate PR review', 'PRレビュー機械化')}] ${item.title}`,
    '',
    `- **${tr('Repository', 'リポジトリ')}**: ${repoSlug ?? '-'}`,
    `- **${tr('Category', 'カテゴリ')}**: ${CATEGORY_LABELS[item.category][locale]}`,
    `- **${tr('Automation level', '機械化レベル')}**: ${MECHANIZABILITY_META[item.mechanizability][locale]}`,
    `- **${tr('Recommended means', '推奨手段')}**: ${MECHANISM_LABELS[item.mechanism][locale]}`,
    tr(
      `- **PRs affected**: first ${first} PRs / latest ${latest} PRs (${prs})`,
      `- **発生PR数**: 初回 ${first} PRs / 最新 ${latest} PRs (${prs})`,
    ),
    `- **${tr('Target paths', '対象パス')}**: ${paths}`,
    '',
    `### ${tr('Background and gap in existing checks', '背景・既存チェックとのギャップ')}`,
    item.description,
    '',
    `> ${tr('Existing gap', '既存ギャップ')}: ${item.existing_gap}`,
    '',
    `### ${tr('Automated check to introduce', '導入する機械的チェック案')}`,
    '```',
    item.suggested_check_snippet || tr('# Describe the check', '# チェック内容を記載'),
    '```',
    '',
    `### ${tr('Past PR feedback behind this item', '根拠となった過去PRの指摘')}`,
    evidence,
    '',
    `### ${tr('Definition of done', '完了条件')}`,
    tr(
      '- [ ] Introduce an automated check (linter / CI / hook / test, etc.)',
      '- [ ] 機械的チェック（Linter / CI / Hook / テスト等）を導入する',
    ),
    tr(
      '- [ ] Confirm that the pattern recurs 0 times in the next PR review diagnosis',
      '- [ ] 次回の PR レビュー診断で同パターンの再発が 0 件であることを確認する',
    ),
  ].join('\n');
}

function PastBugBadge({ signals, en }: { signals?: ReviewSignal[]; en: boolean }) {
  const kind = pastBugKind(signals);
  if (!kind) return null;
  const meta = PAST_BUG_META[kind];
  return (
    <span
      className={`px-2 py-0.5 rounded border text-[10.5px] font-semibold whitespace-nowrap ${meta.badgeClass}`}
    >
      {en ? meta.en : meta.ja}
    </span>
  );
}

export function PrReviewView({
  graph,
  onStagePlan,
  onJumpToView,
  onStateUpdated,
  notify,
}: PrReviewViewProps) {
  const { locale } = useI18n();
  const en = locale === 'en';
  const tr = (enText: string, jaText: string) => (locale === 'ja' ? jaText : enText);

  const [preflight, setPreflight] = useState<PrReviewPreflight | null>(null);
  const [state, setState] = useState<PrReviewWorkspaceState | null>(null);
  const [loading, setLoading] = useState(true);
  const [scanning, setScanning] = useState(false);
  const [aiRunning, setAiRunning] = useState(false);
  const [error, setError] = useState('');

  // スキャン設定
  const [repoSlugInput, setRepoSlugInput] = useState('');
  const [days, setDays] = useState(30);
  const [includeBots, setIncludeBots] = useState(false);
  const [engine, setEngine] = useState<ScanEngine>('rules');
  const [aiChecking, setAiChecking] = useState(false);
  const [aiCheckError, setAiCheckError] = useState('');

  // タブ & フィルタ
  const [tab, setTab] = useState<TabId>('improvements');
  const [statusFilter, setStatusFilter] = useState<string>('');
  const [mechFilter, setMechFilter] = useState<string>('');
  const [sourceFilter, setSourceFilter] = useState<string>('');
  const [searchQuery, setSearchQuery] = useState('');
  const [expandedIds, setExpandedIds] = useState<Record<string, boolean>>({});
  const [selectedPrNo, setSelectedPrNo] = useState<number | null>(null);

  // インライン編集バッファ
  const [editingFields, setEditingFields] = useState<
    Record<string, { owner: string; implementation_pr: string; notes: string }>
  >({});
  const [savingId, setSavingId] = useState<string | null>(null);
  const [previewingKey, setPreviewingKey] = useState<string | null>(null);
  // AI 修正案（claude -p 読み取り専用）の実行中 ID と、改善アイテムごとの結果
  const [aiPlanningId, setAiPlanningId] = useState<string | null>(null);
  const [aiPlans, setAiPlans] = useState<Record<string, AiPlanResult>>({});
  // 修正プロンプトのコピー完了表示キー
  const [copiedPromptKey, setCopiedPromptKey] = useState<string | null>(null);
  const copiedTimerRef = useRef<number | null>(null);

  useEffect(
    () => () => {
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
    },
    [],
  );

  // モーダル: 手動追加 / レポート出力 / JSONインポート
  const [showAddForm, setShowAddForm] = useState(false);
  const [newTitle, setNewTitle] = useState('');
  const [newDesc, setNewDesc] = useState('');
  const [newCat, setNewCat] = useState<PatternCategory>('test_coverage');
  const [newMech, setNewMech] = useState<Mechanizability>('full_auto');
  const [newMechanism, setNewMechanism] = useState<MechanismKind>('ci_check');
  const [newPriority, setNewPriority] = useState('high');
  const [newOwner, setNewOwner] = useState('');
  const [newSnippet, setNewSnippet] = useState('');

  const [exportModal, setExportModal] = useState<{ markdown: string; filename: string } | null>(
    null,
  );
  const [showImportModal, setShowImportModal] = useState(false);
  const [importJsonText, setImportJsonText] = useState('');
  const [showResetModal, setShowResetModal] = useState(false);
  const [resetting, setResetting] = useState(false);

  const applyState = useCallback(
    (next: PrReviewWorkspaceState) => {
      setState(next);
      onStateUpdated?.(next);
    },
    [onStateUpdated],
  );

  const loadInitial = useCallback(async () => {
    setLoading(true);
    setError('');
    try {
      const [pf, st] = await Promise.all([prReviewApi.preflight(), prReviewApi.getState()]);
      setPreflight(pf);
      applyState(st);
      setRepoSlugInput(st.repo_slug ?? pf.detected_repo ?? '');
      setDays(st.days || 30);
      setIncludeBots(st.include_bots);
      setEngine(pf.claude_available ? st.scan_engine : 'rules');
      setAiCheckError('');
      if (st.improvements.length > 0) {
        setExpandedIds({ [st.improvements[0].id]: true });
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }, [applyState]);

  useEffect(() => {
    void loadInitial();
  }, [graph.repo_root, loadInitial]);

  // 診断の文言はサーバーが返すので、言語が変わったら読み直す。
  // 実行中の処理は開始時の言語で結果を返すため、終わるのを待ってから読み直す。
  const stateLocale = useRef(locale);
  const busy = loading || scanning || aiRunning || aiChecking || savingId !== null;
  useEffect(() => {
    if (busy || stateLocale.current === locale) return;
    stateLocale.current = locale;
    Promise.all([prReviewApi.preflight(), prReviewApi.getState()])
      .then(([pf, st]) => {
        if (stateLocale.current !== locale) return;
        setPreflight(pf);
        applyState(st);
      })
      .catch((e) => setError(String(e)));
  }, [locale, busy, applyState]);

  const handleScan = async (demoMode: boolean) => {
    setScanning(true);
    setError('');
    try {
      const next = await prReviewApi.scan({
        repo_slug: repoSlugInput.trim() || null,
        days,
        include_bots: includeBots,
        demo_mode: demoMode,
        engine,
      });
      applyState(next);
      if (next.repo_slug && !repoSlugInput.trim()) {
        setRepoSlugInput(next.repo_slug);
      }
      if (next.improvements.length > 0) {
        setExpandedIds({ [next.improvements[0].id]: true });
      }
      notify(
        'ok',
        demoMode
          ? en
            ? `Loaded demo scan (${next.summary.total_prs} PRs, ${next.summary.recurring_pattern_count} patterns)`
            : `デモデータで診断しました（${next.summary.total_prs} PR / 反復パターン ${next.summary.recurring_pattern_count}件）`
          : en
            ? `Scanned ${next.summary.total_prs} PRs over last ${next.days} days (${next.summary.recurring_pattern_count} recurring patterns)`
            : `直近${next.days}日の ${next.summary.total_prs} PR を調査しました（反復パターン ${next.summary.recurring_pattern_count}件）`,
      );
    } catch (e) {
      const msg = String(e);
      setError(msg);
      notify('err', msg);
    } finally {
      setScanning(false);
    }
  };

  const handleAiPreflight = async () => {
    setAiChecking(true);
    setAiCheckError('');
    try {
      applyState(await prReviewApi.aiPreflight());
      notify('ok', en ? 'AI environment check completed' : 'AI 環境チェックが完了しました');
    } catch (e) {
      const msg = String(e);
      setAiCheckError(msg);
      notify('err', msg);
    } finally {
      setAiChecking(false);
    }
  };

  const handleAiDeepAnalyze = async () => {
    setAiRunning(true);
    setError('');
    try {
      const next = await prReviewApi.aiAnalyze();
      applyState(next);
      setTab('patterns');
      notify(
        'ok',
        en
          ? 'Completed read-only AI deep analysis'
          : '読み取り専用 AI 深掘り分析が完了しました',
      );
    } catch (e) {
      notify('err', String(e));
    } finally {
      setAiRunning(false);
    }
  };

  const handleStatusChange = async (id: string, status: ImprovementStatus) => {
    setSavingId(id);
    try {
      const next = await prReviewApi.updateImprovement({ id, status });
      applyState(next);
      notify(
        'ok',
        en
          ? `Status updated to ${STATUS_META[status].en}`
          : `ステータスを「${STATUS_META[status].ja}」に更新しました`,
      );
    } catch (e) {
      notify('err', String(e));
    } finally {
      setSavingId(null);
    }
  };

  const handleSaveDetails = async (item: ImprovementActionItem) => {
    const draft = editingFields[item.id];
    if (!draft) return;
    setSavingId(item.id);
    try {
      const next = await prReviewApi.updateImprovement({
        id: item.id,
        owner: draft.owner,
        implementation_pr: draft.implementation_pr,
        notes: draft.notes,
      });
      applyState(next);
      notify('ok', en ? 'Saved improvement notes' : '担当・導入PR・メモを保存しました');
    } catch (e) {
      notify('err', String(e));
    } finally {
      setSavingId(null);
    }
  };

  const handleDeleteImprovement = async (id: string) => {
    try {
      const next = await prReviewApi.deleteImprovement(id);
      applyState(next);
      notify('ok', en ? 'Removed improvement item' : '改善項目を削除しました');
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handleCreateImprovement = async () => {
    if (!newTitle.trim()) return;
    try {
      const next = await prReviewApi.createImprovement({
        title: newTitle.trim(),
        description: newDesc.trim(),
        category: newCat,
        mechanizability: newMech,
        mechanism: newMechanism,
        priority: newPriority,
        owner: newOwner.trim(),
        suggested_check_snippet: newSnippet.trim(),
      });
      applyState(next);
      setShowAddForm(false);
      setNewTitle('');
      setNewDesc('');
      setNewOwner('');
      setNewSnippet('');
      notify('ok', en ? 'Added improvement item' : '改善項目をバックログに追加しました');
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handlePreviewPlan = async (improvementId: string, target: ApplyTargetKind) => {
    const key = `${improvementId}:${target}`;
    setPreviewingKey(key);
    try {
      const plan = await prReviewApi.previewPlan(improvementId, target);
      onStagePlan(plan);
    } catch (e) {
      notify('err', String(e));
    } finally {
      setPreviewingKey(null);
    }
  };

  const handleAiPlan = async (improvementId: string) => {
    setAiPlanningId(improvementId);
    try {
      const res = await prReviewApi.aiPlan(improvementId);
      setAiPlans((prev) => ({ ...prev, [improvementId]: res }));
      if (res.plan) {
        onStagePlan(res.plan);
        notify(
          'ok',
          en
            ? 'AI proposal is ready. Review the diff before applying.'
            : 'AI 修正案を作成しました。Diff を確認してから適用してください',
        );
      } else {
        notify(
          'ok',
          en
            ? 'AI proposed no applicable diff. See the result below.'
            : 'AI は Diff にできる変更を提案しませんでした。結果を確認してください',
        );
      }
    } catch (e) {
      notify('err', String(e));
    } finally {
      setAiPlanningId(null);
    }
  };

  const handleExportReport = async () => {
    try {
      const res = await prReviewApi.exportMarkdown();
      setExportModal(res);
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handleImportJson = async () => {
    try {
      const parsed = JSON.parse(importJsonText);
      const prs = Array.isArray(parsed) ? parsed : parsed.prs;
      if (!Array.isArray(prs) || prs.length === 0) {
        notify('err', tr('Enter an array of PRs (`RawPullRequest[]` or `{ prs: [...] }`)', 'PR 配列 (`RawPullRequest[]` または `{ prs: [...] }`) を入力してください'));
        return;
      }
      setScanning(true);
      const next = await prReviewApi.importPrs({
        repo_slug: repoSlugInput.trim() || null,
        days,
        include_bots: includeBots,
        prs,
        engine,
      });
      applyState(next);
      setShowImportModal(false);
      setImportJsonText('');
      notify(
        'ok',
        tr(
          `Analyzed ${next.summary.total_prs} PRs from JSON`,
          `${next.summary.total_prs} 件の PR JSON を解析しました`,
        ),
      );
    } catch (e) {
      notify('err', String(e));
    } finally {
      setScanning(false);
    }
  };

  const handleReset = async () => {
    setResetting(true);
    try {
      const next = await prReviewApi.resetState();
      applyState(next);
      // 調査条件・絞り込み・編集中の内容も初期状態に戻す
      setRepoSlugInput(next.repo_slug ?? preflight?.detected_repo ?? '');
      setDays(next.days);
      setIncludeBots(next.include_bots);
      setEngine(next.scan_engine);
      setError('');
      setAiCheckError('');
      setTab('improvements');
      setStatusFilter('');
      setMechFilter('');
      setSourceFilter('');
      setSearchQuery('');
      setExpandedIds({});
      setSelectedPrNo(null);
      setEditingFields({});
      setAiPlans({});
      setShowAddForm(false);
      setShowResetModal(false);
      notify('ok', en ? 'PR diagnosis has been reset' : 'PR 診断をリセットしました');
    } catch (e) {
      notify('err', String(e));
    } finally {
      setResetting(false);
    }
  };

  const copyText = async (text: string, label: string) => {
    try {
      await writeClipboard(text);
      notify('ok', tr(`Copied ${label}`, `${label}をコピーしました`));
    } catch {
      notify('err', tr('Failed to copy to the clipboard', 'クリップボードへのコピーに失敗しました'));
    }
  };

  const handleCopyFixPrompt = async (
    key: string,
    payload: { improvement_id?: string; pattern_id?: string },
    labelEn: string,
    labelJa: string,
  ) => {
    try {
      // クリック直後に書き込みを始めないと WebKit が NotAllowedError を返す
      await writeClipboard(prReviewApi.fixPrompt(payload).then((res) => res.prompt));
      setCopiedPromptKey(key);
      if (copiedTimerRef.current !== null) {
        window.clearTimeout(copiedTimerRef.current);
      }
      copiedTimerRef.current = window.setTimeout(() => {
        setCopiedPromptKey((cur) => (cur === key ? null : cur));
      }, 1800);
      notify(
        'ok',
        en
          ? `Copied fix prompt for ${labelEn} (ready for Claude Code / Codex)`
          : `${labelJa}の修正プロンプトをコピーしました（Claude Code / Codex へそのまま貼り付けできます）`,
      );
    } catch (e) {
      notify('err', String(e));
    }
  };

  const patternById = useMemo(() => {
    const map = new Map<string, RecurringPattern>();
    for (const p of state?.patterns ?? []) {
      map.set(p.id, p);
    }
    return map;
  }, [state?.patterns]);

  const filteredImprovements = useMemo(() => {
    const list = state?.improvements ?? [];
    const q = searchQuery.trim().toLowerCase();
    return list.filter((item) => {
      if (statusFilter && item.status !== statusFilter) return false;
      if (mechFilter && item.mechanizability !== mechFilter) return false;
      if (sourceFilter) {
        const pat = item.pattern_id ? patternById.get(item.pattern_id) : undefined;
        const isPastBug = pastBugKind(pat?.signals) !== null;
        if (isPastBug !== (sourceFilter === 'past_bug')) return false;
      }
      if (q) {
        const hay = [
          item.title,
          item.description,
          item.existing_gap,
          item.owner,
          item.notes,
          CATEGORY_LABELS[item.category][locale],
          ...item.affected_paths,
        ]
          .join(' ')
          .toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [state?.improvements, patternById, statusFilter, mechFilter, sourceFilter, searchQuery, locale]);

  const signalsForSelectedPr = useMemo(() => {
    if (selectedPrNo === null || !state) return [];
    return state.patterns.flatMap((p) =>
      p.signals
        .filter((s) => s.pr_number === selectedPrNo)
        .map((s) => ({ signal: s, pattern: p })),
    );
  }, [selectedPrNo, state]);

  const toggleExpand = (item: ImprovementActionItem) => {
    setExpandedIds((prev) => {
      const nextOpen = !prev[item.id];
      if (nextOpen && !editingFields[item.id]) {
        setEditingFields((f) => ({
          ...f,
          [item.id]: {
            owner: item.owner,
            implementation_pr: item.implementation_pr,
            notes: item.notes,
          },
        }));
      }
      return { ...prev, [item.id]: nextOpen };
    });
  };

  const summary = state?.summary;
  const hasScanned = Boolean(state?.last_scanned_at);
  // 調査前でも AI 環境チェックの結果だけが保存されていることがある
  const hasSavedData =
    hasScanned || Boolean(state?.ai_preflight) || (state?.improvements.length ?? 0) > 0;
  // 実行中の処理が完了時に古い状態を書き戻すため、その間はリセットさせない
  const resetBlocked =
    scanning || aiRunning || aiChecking || aiPlanningId !== null || savingId !== null || resetting;
  const actionableImprovementCount = useMemo(
    () =>
      (state?.improvements ?? []).filter(
        (i) => i.status === 'open' || i.status === 'in_progress' || i.recurrence_alert,
      ).length,
    [state?.improvements],
  );
  const completedCount = (summary?.implemented_count ?? 0) + (summary?.verified_count ?? 0);
  const activeBacklogTotal =
    (summary?.open_count ?? 0) +
    (summary?.in_progress_count ?? 0) +
    (summary?.implemented_count ?? 0) +
    (summary?.verified_count ?? 0);
  const completionPct =
    activeBacklogTotal > 0 ? Math.round((completedCount / activeBacklogTotal) * 100) : 0;

  return (
    <div className="h-full overflow-y-auto bg-[#090d15] text-slate-100">
      <div className="max-w-[1320px] mx-auto px-5 sm:px-7 py-6 space-y-5">
        {/* 1. ヘッダー＆スキャン操作バー */}
        <section className="rounded-2xl border border-[#1d2638] bg-[#0d1320] p-5 space-y-4">
          <div className="flex flex-wrap items-start justify-between gap-4">
            <div className="space-y-1">
              <div className="flex flex-wrap items-center gap-2.5">
                <GitPullRequest className="w-5 h-5 text-indigo-400" />
                <h1 className="text-lg font-bold tracking-tight text-white">
                  {en ? 'PR Review Diagnosis & Improvement Loop' : 'PRレビュー診断 ＆ 機械化改善ループ'}
                </h1>
                {state?.data_source === 'demo_sample' && (
                  <span className="px-2 py-0.5 rounded-full text-[11px] font-medium bg-indigo-500/20 text-indigo-200 border border-indigo-500/40">
                    {tr('Showing demo data', 'デモデータ表示中')}
                  </span>
                )}
                {state?.last_scanned_at && (
                  <span className="text-[11px] text-slate-400">
                    {tr('Last scanned', '最終調査')}: {formatDateTime(state.last_scanned_at)}
                  </span>
                )}
              </div>
              <p className="text-xs text-slate-400 leading-relaxed">
                {en
                  ? 'Inspects PRs from the last month, clusters repeated review feedback & manual checks, assesses mechanical check replacement, and tracks improvements across rescans.'
                  : '対象リポジトリの直近1ヶ月のPRとレビュー指摘・確認事項を自動調査し、機械的チェックへ置き換えられる反復パターンを抽出して、改善バックログと再発追跡で継続的に改善を回します。過去の障害やバグの修正 PR も拾って静的チェックで止める案を出します。'}
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              {hasScanned && (
                <>
                  <button
                    type="button"
                    disabled={actionableImprovementCount === 0}
                    onClick={() =>
                      void handleCopyFixPrompt(
                        'all',
                        {},
                        'all open findings',
                        '未対応の指摘一覧',
                      )
                    }
                    title={
                      actionableImprovementCount > 0
                        ? en
                          ? 'Copy an LLM-ready fix prompt for all open or recurring findings'
                          : '未着手・対応中・再発中の全指摘をまとめた AI 修正プロンプトをクリップボードにコピー'
                        : en
                          ? 'No open or recurring findings'
                          : '未対応または再発中の指摘がありません'
                    }
                    className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600/90 hover:bg-emerald-500 disabled:opacity-40 px-3 py-1.5 text-xs font-medium text-white shadow-sm transition"
                  >
                    {copiedPromptKey === 'all' ? (
                      <Check className="w-3.5 h-3.5" />
                    ) : (
                      <Sparkles className="w-3.5 h-3.5" />
                    )}
                    <span>
                      {copiedPromptKey === 'all'
                        ? en
                          ? 'Copied!'
                          : 'コピー完了'
                        : en
                          ? 'Copy Fix Prompt'
                          : 'AI 修正プロンプト'}
                    </span>
                  </button>
                  <button
                    type="button"
                    disabled={aiRunning || !preflight?.claude_available}
                    onClick={() => void handleAiDeepAnalyze()}
                    title={
                      preflight?.claude_available
                        ? tr('Run a deeper pattern analysis with claude -p (isolated, read-only)', 'claude -p（読み取り専用隔離）でさらに深いパターン分析を実行')
                        : (preflight?.claude_issue ?? '')
                    }
                    className="inline-flex items-center gap-1.5 rounded-lg border border-violet-500/40 bg-violet-500/15 hover:bg-violet-500/25 px-3 py-1.5 text-xs font-medium text-violet-200 disabled:opacity-45 transition"
                  >
                    {aiRunning ? (
                      <Loader2 className="w-3.5 h-3.5 animate-spin" />
                    ) : (
                      <Sparkles className="w-3.5 h-3.5" />
                    )}
                    {tr('AI deep analysis', 'AI深掘り分析')}
                  </button>
                  <button
                    type="button"
                    onClick={() => void handleExportReport()}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-[#131a29] hover:bg-[#1a2438] px-3 py-1.5 text-xs font-medium text-slate-200 transition"
                  >
                    <Download className="w-3.5 h-3.5" />
                    {tr('Report (MD)', 'レポート (MD)')}
                  </button>
                </>
              )}
              <button
                type="button"
                onClick={() => setShowImportModal(true)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-[#131a29] hover:bg-[#1a2438] px-3 py-1.5 text-xs font-medium text-slate-300 transition"
              >
                <Upload className="w-3.5 h-3.5" />
                {tr('Import JSON', 'JSON取込')}
              </button>
              <button
                type="button"
                disabled={scanning}
                onClick={() => void handleScan(true)}
                className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-[#131a29] hover:bg-[#1a2438] px-3 py-1.5 text-xs font-medium text-slate-200 transition"
              >
                {tr('Try demo data', 'デモデータで試す')}
              </button>
              {hasSavedData && (
                <button
                  type="button"
                  disabled={resetBlocked}
                  onClick={() => setShowResetModal(true)}
                  title={
                    en
                      ? 'Delete the saved diagnosis and start over'
                      : '保存済みの診断結果を消して最初からやり直す'
                  }
                  className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-[#131a29] hover:border-rose-500/40 hover:text-rose-300 disabled:opacity-45 px-3 py-1.5 text-xs font-medium text-slate-300 transition"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                  {en ? 'Reset' : 'リセット'}
                </button>
              )}
            </div>
          </div>

          {/* スキャン条件バー */}
          <div className="flex flex-wrap items-center gap-2.5 pt-1 border-t border-[#182133]">
            <div className="flex items-center gap-2 flex-1 min-w-[220px] max-w-md">
              <label htmlFor="pr-repo-slug" className="text-[11px] font-medium text-slate-400 shrink-0">
                {tr('GitHub repo', '対象 GitHub Repo')}
              </label>
              <input
                id="pr-repo-slug"
                type="text"
                value={repoSlugInput}
                onChange={(e) => setRepoSlugInput(e.target.value)}
                placeholder="owner/repo"
                className="w-full rounded-lg border border-slate-700/80 bg-[#090d16] px-3 py-1.5 font-mono text-xs text-slate-100 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
              />
            </div>

            <div className="flex items-center gap-1.5">
              <label htmlFor="pr-days-select" className="text-[11px] font-medium text-slate-400">
                {tr('Period', '期間')}
              </label>
              <select
                id="pr-days-select"
                value={days}
                onChange={(e) => setDays(Number(e.target.value))}
                className="rounded-lg border border-slate-700/80 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-200 focus:border-indigo-500 focus:outline-none"
              >
                <option value={14}>{tr('Last 14 days', '直近 14 日')}</option>
                <option value={30}>{tr('Last 30 days (1 month)', '直近 30 日（1ヶ月）')}</option>
                <option value={60}>{tr('Last 60 days (2 months)', '直近 60 日（2ヶ月）')}</option>
                <option value={90}>{tr('Last 90 days (3 months)', '直近 90 日（3ヶ月）')}</option>
              </select>
            </div>

            <label className="inline-flex items-center gap-1.5 text-xs text-slate-300 cursor-pointer select-none px-2">
              <input
                type="checkbox"
                checked={includeBots}
                onChange={(e) => setIncludeBots(e.target.checked)}
                className="rounded border-slate-600 bg-[#090d16] text-indigo-500"
              />
              <Bot className="w-3.5 h-3.5 text-slate-400" />
              {tr('Include bot comments', 'Botコメントも含める')}
            </label>

            <div className="flex items-center gap-1.5">
              <label htmlFor="pr-engine-select" className="text-[11px] font-medium text-slate-400">
                {en ? 'Engine' : '分類方法'}
              </label>
              <select
                id="pr-engine-select"
                value={engine}
                disabled={scanning}
                onChange={(e) => setEngine(e.target.value as ScanEngine)}
                title={
                  en
                    ? 'AI mode sends review comments to claude -p (read-only) and can take several minutes'
                    : 'AI はレビュー指摘を claude -p（読み取り専用）に渡して分類します。数分かかることがあります'
                }
                className="rounded-lg border border-slate-700/80 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-200 focus:border-indigo-500 focus:outline-none"
              >
                <option value="rules">{en ? 'Rules (fast)' : 'ルールベース（高速）'}</option>
                <option value="ai" disabled={!preflight?.claude_available}>
                  {en ? 'AI (claude -p)' : 'AI（claude -p）'}
                </option>
              </select>
            </div>

            <button
              type="button"
              disabled={scanning}
              onClick={() => void handleScan(false)}
              className="ml-auto inline-flex items-center gap-2 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-60 px-4 py-1.5 text-xs font-semibold text-white shadow-sm transition"
            >
              {scanning ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <RefreshCw className="w-3.5 h-3.5" />
              )}
              {scanning
                ? engine === 'ai'
                  ? tr('Scanning PRs with AI…', 'AIでPRを調査中…')
                  : tr('Scanning PRs…', 'PRを調査中…')
                : hasScanned
                  ? tr(`Rescan last ${days} days`, `直近${days}日のPRを再調査`)
                  : tr(`Scan last ${days} days`, `直近${days}日のPRを調査`)}
            </button>
          </div>

          {/* 環境チェック状況 & 警告 */}
          {preflight && (
            <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[11px] text-slate-400">
              <span className="inline-flex items-center gap-1.5">
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    preflight.gh_authenticated ? 'bg-emerald-400' : 'bg-amber-400'
                  }`}
                />
                gh CLI:{' '}
                <strong className="text-slate-200">
                  {preflight.gh_authenticated
                    ? `${tr('logged in', '認証済')}${preflight.gh_user ? ` (${preflight.gh_user})` : ''}`
                    : preflight.gh_available
                      ? tr('not logged in', '未ログイン')
                      : tr('not installed', '未導入')}
                </strong>
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    preflight.detected_repo ? 'bg-emerald-400' : 'bg-slate-500'
                  }`}
                />
                {tr('Detected remote', '検出リモート')}:{' '}
                <strong className="font-mono text-slate-200">
                  {preflight.detected_repo ?? tr('not detected', '未検出')}
                </strong>
              </span>
              <span className="inline-flex items-center gap-1.5">
                <span
                  className={`w-1.5 h-1.5 rounded-full ${
                    preflight.claude_available ? 'bg-violet-400' : 'bg-slate-600'
                  }`}
                />
                {tr('AI deep analysis', 'AI深掘り')}:{' '}
                <strong className="text-slate-200">
                  {preflight.claude_available ? tr('available', '利用可能') : tr('unavailable (using the static engine)', '利用不可（静的エンジンで動作）')}
                </strong>
              </span>
              <button
                type="button"
                disabled={aiChecking || !preflight.claude_available}
                onClick={() => void handleAiPreflight()}
                title={
                  preflight.claude_available
                    ? en
                      ? 'Runs claude -p once (read-only) to verify login and inspect CI, linters and hooks'
                      : 'claude -p を読み取り専用で 1 回実行し、ログイン状態と CI・Linter・フックの設定を確認します'
                    : (preflight.claude_issue ?? '')
                }
                className="inline-flex items-center gap-1.5 rounded-lg border border-violet-500/40 bg-violet-500/15 hover:bg-violet-500/25 px-2.5 py-1 text-[11px] font-medium text-violet-200 disabled:opacity-45 transition"
              >
                {aiChecking ? (
                  <Loader2 className="w-3 h-3 animate-spin" />
                ) : (
                  <Shield className="w-3 h-3" />
                )}
                {aiChecking
                  ? en
                    ? 'Checking…'
                    : 'AIで環境を確認中…'
                  : en
                    ? 'AI environment check'
                    : 'AIで環境チェック'}
              </button>
            </div>
          )}

          {/* ボタンを押せない理由は、ツールチップだけでなく画面にも出す */}
          {preflight?.claude_issue && (
            <div className="flex items-start gap-2 rounded-xl border border-amber-500/30 bg-amber-500/8 px-3.5 py-2.5 text-xs text-amber-200/90 break-words">
              <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5 text-amber-400" />
              <span>{preflight.claude_issue}</span>
            </div>
          )}

          {aiCheckError && (
            <div
              role="alert"
              className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-200 break-words"
            >
              {en ? 'AI environment check failed: ' : 'AI 環境チェックに失敗しました: '}
              {aiCheckError}
            </div>
          )}

          {state?.ai_preflight && <AiPreflightPanel report={state.ai_preflight} en={en} />}

          {preflight && preflight.warnings.length > 0 && !hasScanned && (
            <div className="rounded-xl border border-amber-500/30 bg-amber-500/8 px-3.5 py-2.5 text-xs text-amber-200/90 space-y-1">
              {preflight.warnings.map((w, i) => (
                <div key={i} className="flex items-start gap-2">
                  <AlertTriangle className="w-3.5 h-3.5 shrink-0 mt-0.5 text-amber-400" />
                  <span>{w}</span>
                </div>
              ))}
            </div>
          )}

          {error && (
            <div
              role="alert"
              className="rounded-xl border border-rose-500/40 bg-rose-500/10 px-3.5 py-2.5 text-xs text-rose-200 flex items-start gap-2"
            >
              <AlertTriangle className="w-4 h-4 shrink-0 mt-0.5 text-rose-400" />
              <span className="break-words">{error}</span>
            </div>
          )}
        </section>

        {loading ? (
          <div className="py-16 flex items-center justify-center gap-2 text-xs text-slate-400">
            <Loader2 className="w-4 h-4 animate-spin text-indigo-400" />
            {tr('Loading diagnosis…', '診断状態を読み込み中…')}
          </div>
        ) : !hasScanned ? (
          /* 初回未調査のガイド画面 */
          <section className="rounded-2xl border border-dashed border-[#243047] bg-[#0c111d] p-8 text-center space-y-5">
            <div className="mx-auto w-12 h-12 rounded-2xl bg-indigo-500/15 border border-indigo-500/30 flex items-center justify-center">
              <GitPullRequest className="w-6 h-6 text-indigo-300" />
            </div>
            <div className="max-w-xl mx-auto space-y-2">
              <h2 className="text-base font-bold text-white">
                {tr('Find the feedback and manual checks repeated in every PR', '直近1ヶ月のPRから「毎回同じ指摘・手確認」を洗い出しましょう')}
              </h2>
              <p className="text-xs text-slate-400 leading-relaxed">
                {tr(
                  'Scans review comments, review summaries and PR checklists, extracts feedback that a linter, CI, Claude Hook or regression test could replace, and tracks it as an improvement backlog.',
                  '対象リポジトリのレビューコメント・レビュー本文・PRチェックリストを横断調査し、 Linter / CI / Claude Hook / 回帰テストへ置き換えられる指摘を自動抽出して、改善バックログとして回せます。',
                )}
              </p>
            </div>
            <div className="flex flex-wrap items-center justify-center gap-3">
              <button
                type="button"
                disabled={scanning}
                onClick={() => void handleScan(false)}
                className="inline-flex items-center gap-2 rounded-xl bg-indigo-600 hover:bg-indigo-500 px-5 py-2.5 text-xs font-semibold text-white transition"
              >
                <RefreshCw className="w-4 h-4" />
                {tr(`Scan PRs from the last ${days} days`, `直近${days}日のPRを調査する`)}
              </button>
              <button
                type="button"
                disabled={scanning}
                onClick={() => void handleScan(true)}
                className="inline-flex items-center gap-2 rounded-xl border border-slate-700 bg-[#141c2c] hover:bg-[#1c263b] px-4 py-2.5 text-xs font-medium text-slate-200 transition"
              >
                {tr('Try it with sample PRs (one month)', 'サンプルPR（1ヶ月分）で体験する')}
              </button>
            </div>

            {state && (
              <div className="max-w-2xl mx-auto pt-4 border-t border-[#1a2335] text-left">
                <div className="text-[11px] font-semibold text-slate-400 mb-2">
                  {tr('Existing checks in this repository (scanned automatically)', '対象リポジトリの既存チェック資産（自動スキャン済み）')}
                </div>
                <InventoryPills inventory={state.inventory} locale={locale} />
              </div>
            )}
          </section>
        ) : (
          state &&
          summary && (
            <>
              {state.ai_scan && (
                <section className="rounded-xl border border-violet-500/35 bg-violet-950/15 px-4 py-3 space-y-1.5">
                  <div className="flex flex-wrap items-center gap-2 text-xs font-semibold text-violet-200">
                    <Sparkles className="w-3.5 h-3.5 text-violet-400" />
                    {en ? 'Classified by claude -p' : 'claude -p による分類'}
                    <span className="font-normal text-[11px] text-slate-400">
                      {en
                        ? `model: ${state.ai_scan.model} / ${state.ai_scan.analyzed_signals} of ${state.ai_scan.total_signals} comments`
                        : `モデル: ${state.ai_scan.model} / 指摘 ${state.ai_scan.total_signals} 件中 ${state.ai_scan.analyzed_signals} 件を分析`}
                    </span>
                  </div>
                  <p className="text-xs text-slate-200 leading-relaxed">{state.ai_scan.summary}</p>
                  {state.ai_scan.analyzed_signals < state.ai_scan.total_signals && (
                    <p className="text-[11px] text-amber-300">
                      {en
                        ? 'Older comments exceeded the input limit and were not analyzed. Try a shorter period.'
                        : '入力上限を超えた古い指摘は分析していません。すべて分析するには期間を短くしてください。'}
                    </p>
                  )}
                </section>
              )}

              {/* 2. KPI サマリカード（4枚） */}
              <section className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 gap-3.5">
                <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-4 space-y-1.5">
                  <div className="text-[11px] font-medium text-slate-400">
                    {tr(`PRs scanned (last ${state.days} days)`, `調査対象 PR（直近${state.days}日）`)}
                  </div>
                  <div className="flex items-baseline gap-2">
                    <span className="text-2xl font-bold tabular-nums text-white">
                      {summary.total_prs}
                    </span>
                    <span className="text-xs text-slate-400">
                      {tr(
                        `PRs (${summary.prs_with_signals} with feedback)`,
                        `PRs（指摘あり ${summary.prs_with_signals}）`,
                      )}
                    </span>
                  </div>
                  <div className="text-[11px] text-slate-400">
                    {tr('Feedback and checks found', '抽出された指摘・確認事項')}:{' '}
                    <strong className="text-slate-200">
                      {tr(`${summary.total_signals}`, `${summary.total_signals}件`)}
                    </strong>
                  </div>
                  <div className="text-[11px] text-slate-400">
                    {en ? 'Past incidents ' : '過去の障害 '}
                    <strong className="text-rose-300">{summary.incident_fix_count}</strong>
                    {en ? ' / bugs ' : ' / バグ '}
                    <strong className="text-orange-300">{summary.bug_fix_count}</strong>
                  </div>
                </div>

                <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-4 space-y-1.5">
                  <div className="text-[11px] font-medium text-slate-400">
                    {tr('Can be replaced by automated checks', '機械的チェック置換可能率')}
                  </div>
                  <div className="flex items-baseline gap-2">
                    <span className="text-2xl font-bold tabular-nums text-emerald-300">
                      {summary.mechanizable_ratio_pct}%
                    </span>
                    <span className="text-xs text-slate-400">
                      ({summary.recurring_pattern_count} {tr('recurring patterns', '反復パターン')})
                    </span>
                  </div>
                  <div className="flex items-center gap-2 text-[11px]">
                    <span className="text-emerald-300">{tr('Full', '完全')} {summary.full_auto_patterns}</span>
                    <span className="text-slate-600">·</span>
                    <span className="text-sky-300">{tr('Semi', '半自動')} {summary.semi_auto_patterns}</span>
                    <span className="text-slate-600">·</span>
                    <span className="text-amber-300">{tr('Human', '人手')} {summary.human_only_patterns}</span>
                  </div>
                </div>

                <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-4 space-y-2">
                  <div className="flex items-center justify-between text-[11px]">
                    <span className="font-medium text-slate-400">{tr('Improvement progress', '改善サイクル進捗')}</span>
                    <span className="font-mono font-semibold text-indigo-300">{completionPct}%</span>
                  </div>
                  <div className="w-full h-2 rounded-full bg-[#162033] overflow-hidden">
                    <div
                      className="h-full rounded-full bg-gradient-to-r from-indigo-500 to-emerald-400 transition-all"
                      style={{ width: `${completionPct}%` }}
                    />
                  </div>
                  <div className="flex flex-wrap gap-x-2.5 gap-y-0.5 text-[11px] text-slate-400">
                    <span>{tr('Open', '未着手')} <strong className="text-slate-200">{summary.open_count}</strong></span>
                    <span>{tr('In progress', '対応中')} <strong className="text-indigo-300">{summary.in_progress_count}</strong></span>
                    <span>{tr('Implemented', '導入済')} <strong className="text-sky-300">{summary.implemented_count}</strong></span>
                    <span>{tr('Verified', '検証済')} <strong className="text-emerald-300">{summary.verified_count}</strong></span>
                  </div>
                </div>

                <div
                  className={`rounded-xl border p-4 space-y-1.5 ${
                    summary.recurrence_alert_count > 0
                      ? 'border-rose-500/45 bg-rose-950/20'
                      : summary.ready_to_verify_count > 0
                        ? 'border-emerald-500/40 bg-emerald-950/15'
                        : 'border-[#1d2638] bg-[#0d1320]'
                  }`}
                >
                  <div className="text-[11px] font-medium text-slate-400">
                    {tr('Recurrence & verification', '再発検知 ＆ 検証ステータス')}
                  </div>
                  {summary.recurrence_alert_count > 0 ? (
                    <>
                      <div className="text-xl font-bold text-rose-300 flex items-center gap-1.5">
                        <AlertTriangle className="w-5 h-5" />
                        {tr(
                          `${summary.recurrence_alert_count} recurred`,
                          `再発 ${summary.recurrence_alert_count} 件`,
                        )}
                      </div>
                      <div className="text-[11px] text-rose-200/80">
                        {tr('Some PRs slipped past checks already in place', '導入済みチェックをすり抜けたPRが検出されました')}
                      </div>
                    </>
                  ) : summary.ready_to_verify_count > 0 ? (
                    <>
                      <div className="text-xl font-bold text-emerald-300 flex items-center gap-1.5">
                        <CheckCircle2 className="w-5 h-5" />
                        {tr(
                          `${summary.ready_to_verify_count} ready to verify`,
                          `検証可能 ${summary.ready_to_verify_count} 件`,
                        )}
                      </div>
                      <div className="text-[11px] text-emerald-200/80">
                        {tr('No recurrence since the checks were introduced. Ready to mark as verified', '導入済みチェックの再発 0 件！検証済みへ昇格できます')}
                      </div>
                    </>
                  ) : (
                    <>
                      <div className="text-xl font-bold text-slate-200">{tr('No recurrence', '再発 0 件')}</div>
                      <div className="text-[11px] text-slate-400">
                        {tr('Rescan after introducing checks to verify their effect', 'チェック導入後に再調査すると効果を自動検証します')}
                      </div>
                    </>
                  )}
                </div>
              </section>

              {/* 3. タブナビゲーション */}
              <div className="flex flex-wrap items-center justify-between gap-3 border-b border-[#1c2537] pb-2">
                <div className="flex flex-wrap items-center gap-1.5">
                  {(
                    [
                      {
                        id: 'improvements',
                        label: `${tr('Improvement backlog', '改善バックログ')} (${state.improvements.length})`,
                        icon: ListChecks,
                      },
                      {
                        id: 'patterns',
                        label: `${tr('Recurring patterns', '反復パターン分析')} (${state.patterns.length})`,
                        icon: Layers,
                      },
                      {
                        id: 'prs',
                        label: `${tr('Scanned PRs', '調査対象PR')} (${state.prs.length})`,
                        icon: GitPullRequest,
                      },
                      {
                        id: 'history',
                        label: `${tr('History', '改善推移')} (${state.snapshots.length})`,
                        icon: History,
                      },
                    ] as const
                  ).map((tItem) => {
                    const Icon = tItem.icon;
                    const active = tab === tItem.id;
                    return (
                      <button
                        key={tItem.id}
                        type="button"
                        onClick={() => setTab(tItem.id)}
                        className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition ${
                          active
                            ? 'bg-indigo-600/20 text-indigo-200 border border-indigo-500/45'
                            : 'text-slate-400 hover:text-slate-200 hover:bg-[#131b2b] border border-transparent'
                        }`}
                      >
                        <Icon className="w-3.5 h-3.5" />
                        {tItem.label}
                      </button>
                    );
                  })}
                </div>

                {tab === 'improvements' && (
                  <button
                    type="button"
                    onClick={() => setShowAddForm((v) => !v)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-indigo-500/40 bg-indigo-500/15 hover:bg-indigo-500/25 px-3 py-1.5 text-xs font-medium text-indigo-200 transition"
                  >
                    <Plus className="w-3.5 h-3.5" />
                    {tr('Add item', '改善項目を手動追加')}
                  </button>
                )}
              </div>

              {/* 4. タブ別コンテンツ */}
              {tab === 'improvements' && (
                <section className="space-y-4">
                  {/* 手動追加フォーム */}
                  {showAddForm && (
                    <div className="rounded-xl border border-indigo-500/35 bg-[#0f1626] p-4 space-y-3">
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-semibold text-indigo-200">
                          {tr('Add an improvement item to the backlog', '新しい改善項目をバックログに追加')}
                        </span>
                        <button
                          type="button"
                          onClick={() => setShowAddForm(false)}
                          className="text-slate-400 hover:text-slate-200"
                        >
                          <X className="w-4 h-4" />
                        </button>
                      </div>
                      <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                        <input
                          type="text"
                          value={newTitle}
                          onChange={(e) => setNewTitle(e.target.value)}
                          placeholder={tr('Title (e.g. Add a NOT NULL check for SQL migrations to CI)', '改善タイトル（例: SQLマイグレーションのNOT NULLチェックをCI追加）')}
                          className="rounded-lg border border-slate-700 bg-[#090d16] px-3 py-2 text-xs text-slate-100"
                        />
                        <input
                          type="text"
                          value={newOwner}
                          onChange={(e) => setNewOwner(e.target.value)}
                          placeholder={tr('Owner (optional)', '担当者（任意）')}
                          className="rounded-lg border border-slate-700 bg-[#090d16] px-3 py-2 text-xs text-slate-100"
                        />
                      </div>
                      <div className="grid grid-cols-2 md:grid-cols-4 gap-2.5">
                        <select
                          value={newCat}
                          onChange={(e) => setNewCat(e.target.value as PatternCategory)}
                          className="rounded-lg border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-200"
                        >
                          {ALL_CATEGORIES.map((c) => (
                            <option key={c} value={c}>
                              {CATEGORY_LABELS[c][locale]}
                            </option>
                          ))}
                        </select>
                        <select
                          value={newMech}
                          onChange={(e) => setNewMech(e.target.value as Mechanizability)}
                          className="rounded-lg border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-200"
                        >
                          <option value="full_auto">{MECHANIZABILITY_META.full_auto[locale]}</option>
                          <option value="semi_auto">{MECHANIZABILITY_META.semi_auto[locale]}</option>
                          <option value="human_only">{MECHANIZABILITY_META.human_only[locale]}</option>
                        </select>
                        <select
                          value={newMechanism}
                          onChange={(e) => setNewMechanism(e.target.value as MechanismKind)}
                          className="rounded-lg border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-200"
                        >
                          {ALL_MECHANISMS.map((m) => (
                            <option key={m} value={m}>
                              {MECHANISM_LABELS[m][locale]}
                            </option>
                          ))}
                        </select>
                        <select
                          value={newPriority}
                          onChange={(e) => setNewPriority(e.target.value)}
                          className="rounded-lg border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-200"
                        >
                          <option value="high">{tr('Priority: HIGH', '優先度: HIGH')}</option>
                          <option value="medium">{tr('Priority: MEDIUM', '優先度: MEDIUM')}</option>
                          <option value="low">{tr('Priority: LOW', '優先度: LOW')}</option>
                        </select>
                      </div>
                      <textarea
                        rows={2}
                        value={newDesc}
                        onChange={(e) => setNewDesc(e.target.value)}
                        placeholder={tr('Background: why should this be automated?', '背景・なぜ機械化したいか')}
                        className="w-full rounded-lg border border-slate-700 bg-[#090d16] px-3 py-2 text-xs text-slate-100"
                      />
                      <textarea
                        rows={2}
                        value={newSnippet}
                        onChange={(e) => setNewSnippet(e.target.value)}
                        placeholder={tr('Command / linter rule / script to introduce (optional)', '導入予定のコマンド / Linterルール / スクリプト案（任意）')}
                        className="w-full rounded-lg border border-slate-700 bg-[#090d16] px-3 py-2 font-mono text-xs text-slate-100"
                      />
                      <div className="flex justify-end gap-2">
                        <button
                          type="button"
                          onClick={() => setShowAddForm(false)}
                          className="rounded-lg border border-slate-700 px-3 py-1.5 text-xs text-slate-300"
                        >
                          {tr('Cancel', 'キャンセル')}
                        </button>
                        <button
                          type="button"
                          onClick={() => void handleCreateImprovement()}
                          disabled={!newTitle.trim()}
                          className="rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 px-4 py-1.5 text-xs font-semibold text-white"
                        >
                          {tr('Add', '追加する')}
                        </button>
                      </div>
                    </div>
                  )}

                  {/* フィルタバー */}
                  <div className="flex flex-wrap items-center gap-2.5">
                    <div className="relative flex-1 min-w-[200px] max-w-sm">
                      <Search className="w-3.5 h-3.5 text-slate-500 absolute left-3 top-1/2 -translate-y-1/2" />
                      <input
                        type="text"
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        placeholder={tr('Filter by title, path or owner…', 'タイトル・パス・担当者で絞り込み…')}
                        className="w-full rounded-lg border border-slate-700/80 bg-[#0d1320] pl-8 pr-3 py-1.5 text-xs text-slate-200 placeholder:text-slate-500 focus:border-indigo-500 focus:outline-none"
                      />
                    </div>
                    <select
                      value={statusFilter}
                      onChange={(e) => setStatusFilter(e.target.value)}
                      className="rounded-lg border border-slate-700/80 bg-[#0d1320] px-2.5 py-1.5 text-xs text-slate-200"
                    >
                      <option value="">{tr('All statuses', 'すべてのステータス')}</option>
                      {ALL_STATUSES.map((s) => (
                        <option key={s} value={s}>
                          {STATUS_META[s][locale]}
                        </option>
                      ))}
                    </select>
                    <select
                      value={mechFilter}
                      onChange={(e) => setMechFilter(e.target.value)}
                      className="rounded-lg border border-slate-700/80 bg-[#0d1320] px-2.5 py-1.5 text-xs text-slate-200"
                    >
                      <option value="">{tr('All automation levels', 'すべての機械化レベル')}</option>
                      <option value="full_auto">{MECHANIZABILITY_META.full_auto[locale]}</option>
                      <option value="semi_auto">{MECHANIZABILITY_META.semi_auto[locale]}</option>
                      <option value="human_only">{MECHANIZABILITY_META.human_only[locale]}</option>
                    </select>
                    <select
                      value={sourceFilter}
                      onChange={(e) => setSourceFilter(e.target.value)}
                      aria-label={en ? 'Filter by evidence' : '根拠で絞り込み'}
                      className="rounded-lg border border-slate-700/80 bg-[#0d1320] px-2.5 py-1.5 text-xs text-slate-200"
                    >
                      <option value="">{en ? 'All evidence' : 'すべての根拠'}</option>
                      <option value="past_bug">{en ? 'Past incidents & bugs' : '過去の障害・バグ'}</option>
                      <option value="review">{en ? 'Reviews & others' : 'レビュー指摘など'}</option>
                    </select>
                  </div>

                  {/* 改善カード一覧 */}
                  {filteredImprovements.length === 0 ? (
                    <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-8 text-center text-xs text-slate-400">
                      {tr('No improvement items match the filters.', '条件に一致する改善項目がありません。')}
                    </div>
                  ) : (
                    <div className="space-y-3">
                      {filteredImprovements.map((item) => {
                        const expanded = Boolean(expandedIds[item.id]);
                        const pat = item.pattern_id ? patternById.get(item.pattern_id) : undefined;
                        const editBuf = editingFields[item.id] ?? {
                          owner: item.owner,
                          implementation_pr: item.implementation_pr,
                          notes: item.notes,
                        };
                        const mechMeta = MECHANIZABILITY_META[item.mechanizability];
                        const statusMeta = STATUS_META[item.status];

                        return (
                          <div
                            key={item.id}
                            className={`rounded-xl border bg-[#0d1320] overflow-hidden transition ${
                              item.recurrence_alert
                                ? 'border-rose-500/55'
                                : item.ready_to_verify
                                  ? 'border-emerald-500/45'
                                  : 'border-[#1d2638]'
                            }`}
                          >
                            {/* 再発アラート / 検証昇格バナー */}
                            {item.recurrence_alert && (
                              <div className="bg-rose-500/15 border-b border-rose-500/30 px-4 py-2 flex flex-wrap items-center justify-between gap-2 text-xs text-rose-200">
                                <span className="flex items-center gap-1.5 font-medium">
                                  <AlertTriangle className="w-3.5 h-3.5 text-rose-400" />
                                  {tr(
                                    `The same feedback recurred after the check was introduced (latest ${item.latest_pr_count} PRs). Review the check's conditions and scope.`,
                                    `導入後に同じ指摘が再発しました（最新 ${item.latest_pr_count} PRs）。チェック条件・適用範囲を見直してください。`,
                                  )}
                                </span>
                                <button
                                  type="button"
                                  onClick={() => void handleStatusChange(item.id, 'in_progress')}
                                  className="rounded bg-rose-600 hover:bg-rose-500 px-2.5 py-0.5 text-[11px] font-semibold text-white"
                                >
                                  {tr('Back to in progress', '対応中に戻す')}
                                </button>
                              </div>
                            )}
                            {item.ready_to_verify && !item.recurrence_alert && (
                              <div className="bg-emerald-500/12 border-b border-emerald-500/30 px-4 py-2 flex flex-wrap items-center justify-between gap-2 text-xs text-emerald-200">
                                <span className="flex items-center gap-1.5 font-medium">
                                  <CheckCircle2 className="w-3.5 h-3.5 text-emerald-400" />
                                  {tr(
                                    `No recurrence in the latest scan (first ${item.baseline_pr_count} PRs → 0 PRs). The automated check is working.`,
                                    `最新スキャンで再発 0 件（初回 ${item.baseline_pr_count} PRs → 0 PRs）！機械化の効果が確認できました。`,
                                  )}
                                </span>
                                <button
                                  type="button"
                                  onClick={() => void handleStatusChange(item.id, 'verified')}
                                  className="rounded bg-emerald-600 hover:bg-emerald-500 px-2.5 py-0.5 text-[11px] font-semibold text-white"
                                >
                                  {tr('Mark as verified', '検証済みに昇格')}
                                </button>
                              </div>
                            )}

                            {/* カードヘッダー */}
                            <div className="p-4 flex flex-wrap items-start gap-3">
                              <button
                                type="button"
                                onClick={() => toggleExpand(item)}
                                className="mt-0.5 text-slate-400 hover:text-slate-200 shrink-0"
                                aria-label={tr('Toggle details', '詳細を開閉')}
                              >
                                {expanded ? (
                                  <ChevronDown className="w-4 h-4" />
                                ) : (
                                  <ChevronRight className="w-4 h-4" />
                                )}
                              </button>

                              <div
                                className="flex-1 min-w-[240px] space-y-1.5 cursor-pointer"
                                onClick={() => toggleExpand(item)}
                              >
                                <div className="flex flex-wrap items-center gap-2">
                                  <span
                                    className={`px-1.5 py-0.5 rounded border text-[10px] font-bold uppercase ${
                                      PRIORITY_BADGE[item.priority] ?? PRIORITY_BADGE.medium
                                    }`}
                                  >
                                    {item.priority}
                                  </span>
                                  <PastBugBadge signals={pat?.signals} en={en} />
                                  <span
                                    className={`px-2 py-0.5 rounded border text-[10.5px] font-semibold ${mechMeta.badgeClass}`}
                                  >
                                    {mechMeta[locale]}
                                  </span>
                                  <span className="px-2 py-0.5 rounded bg-[#162033] border border-[#25334e] text-[10.5px] text-slate-300">
                                    {MECHANISM_LABELS[item.mechanism][locale]}
                                  </span>
                                  <span className="text-[11px] text-slate-400">
                                    {CATEGORY_LABELS[item.category][locale]}
                                  </span>
                                </div>

                                <div className="text-sm font-semibold text-white">
                                  {item.title}
                                </div>

                                <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-slate-400">
                                  <span>
                                    {tr('PRs affected', '発生PR推移')}:{' '}
                                    <strong className="text-slate-200">
                                      {tr(
                                        `first ${item.baseline_pr_count} → latest ${item.latest_pr_count} PRs`,
                                        `初回 ${item.baseline_pr_count} → 最新 ${item.latest_pr_count} PRs`,
                                      )}
                                    </strong>
                                  </span>
                                  {item.evidence_prs.length > 0 && (
                                    <span className="font-mono text-indigo-300/90">
                                      {item.evidence_prs
                                        .slice(0, 5)
                                        .map((n) => `#${n}`)
                                        .join(' ')}
                                    </span>
                                  )}
                                  {item.owner && (
                                    <span>
                                      {tr('Owner', '担当')}: <strong className="text-slate-200">{item.owner}</strong>
                                    </span>
                                  )}
                                  {item.implementation_pr && (
                                    <span>
                                      {tr('Implementation PR', '導入PR')}:{' '}
                                      <strong className="font-mono text-sky-300">
                                        {item.implementation_pr}
                                      </strong>
                                    </span>
                                  )}
                                </div>
                              </div>

                              {/* 右側: ステータス選択 */}
                              <div className="flex items-center gap-2 shrink-0">
                                <select
                                  aria-label={tr('Change status', 'ステータス変更')}
                                  disabled={savingId === item.id}
                                  value={item.status}
                                  onChange={(e) =>
                                    void handleStatusChange(
                                      item.id,
                                      e.target.value as ImprovementStatus,
                                    )
                                  }
                                  className={`rounded-lg border px-2.5 py-1 text-xs font-semibold focus:outline-none ${statusMeta.badgeClass}`}
                                >
                                  {ALL_STATUSES.map((s) => (
                                    <option
                                      key={s}
                                      value={s}
                                      className="bg-[#0d1320] text-slate-100"
                                    >
                                      {STATUS_META[s][locale]}
                                    </option>
                                  ))}
                                </select>
                              </div>
                            </div>

                            {/* 展開詳細パネル */}
                            {expanded && (
                              <div className="border-t border-[#182133] bg-[#0a0f1a] p-4 space-y-4">
                                <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
                                  {/* 左: 診断根拠 & 既存ギャップ & 根拠コメント */}
                                  <div className="space-y-3">
                                    <div className="space-y-1">
                                      <div className="text-[11px] font-semibold text-slate-400">
                                        {tr('Reason & gap in existing checks', '診断理由 ＆ 既存チェックとのギャップ')}
                                      </div>
                                      <p className="text-xs text-slate-200 leading-relaxed">
                                        {item.description}
                                      </p>
                                      <div className="rounded-lg border border-amber-500/25 bg-amber-500/8 px-3 py-2 text-[11px] text-amber-200/90">
                                        <strong>{tr('Existing gap:', '既存ギャップ:')}</strong> {item.existing_gap}
                                      </div>
                                    </div>

                                    {pat && pat.signals.length > 0 && (
                                      <div className="space-y-1.5">
                                        <div className="text-[11px] font-semibold text-slate-400">
                                          {tr(
                                            `Feedback and checks in recent PRs (${pat.signals.length})`,
                                            `根拠となった直近PRの指摘・確認（${pat.signals.length}件）`,
                                          )}
                                        </div>
                                        <div className="space-y-1.5 max-h-48 overflow-y-auto pr-1">
                                          {pat.signals.map((sig) => (
                                            <div
                                              key={sig.id}
                                              className="rounded-lg border border-[#1a2438] bg-[#0d1320] p-2.5 text-[11px] space-y-1"
                                            >
                                              <div className="flex flex-wrap items-center justify-between gap-2">
                                                <a
                                                  href={sig.pr_url}
                                                  target="_blank"
                                                  rel="noreferrer"
                                                  className="font-mono font-semibold text-indigo-300 hover:underline inline-flex items-center gap-1"
                                                >
                                                  PR #{sig.pr_number}
                                                  <ExternalLink className="w-3 h-3" />
                                                </a>
                                                <span className="text-slate-400">
                                                  @{sig.author}
                                                  {sig.file_path && (
                                                    <span className="ml-2 font-mono text-slate-500">
                                                      {sig.file_path}
                                                      {sig.line ? `:${sig.line}` : ''}
                                                    </span>
                                                  )}
                                                </span>
                                              </div>
                                              <p className="text-slate-300 leading-relaxed">
                                                {sig.excerpt}
                                              </p>
                                            </div>
                                          ))}
                                        </div>
                                      </div>
                                    )}
                                  </div>

                                  {/* 右: 推奨機械チェック & ハーネスへ直接導入 & 進行記録 */}
                                  <div className="space-y-3">
                                    <div className="space-y-1.5">
                                      <div className="flex items-center justify-between">
                                        <span className="text-[11px] font-semibold text-slate-400">
                                          {tr('Suggested automated check', '推奨する機械的チェック具体案')}
                                        </span>
                                        <button
                                          type="button"
                                          onClick={() =>
                                            void copyText(
                                              item.suggested_check_snippet,
                                              tr('suggested check', 'チェック案'),
                                            )
                                          }
                                          className="inline-flex items-center gap-1 text-[11px] text-indigo-300 hover:text-indigo-200"
                                        >
                                          <ClipboardCopy className="w-3 h-3" />
                                          {tr('Copy', 'コピー')}
                                        </button>
                                      </div>
                                      <pre className="rounded-lg border border-[#1d273b] bg-[#070a12] p-3 text-[11px] font-mono text-emerald-200/90 overflow-x-auto whitespace-pre-wrap leading-relaxed">
                                        {item.suggested_check_snippet || tr('# Not set', '# 未設定')}
                                      </pre>
                                    </div>

                                    {/* ハーネスへ直接導入（TransactionPlan Diff プレビュー） */}
                                    <div className="rounded-lg border border-indigo-500/25 bg-indigo-500/8 p-3 space-y-2">
                                      <div className="text-[11px] font-semibold text-indigo-200 flex items-center gap-1.5">
                                        <Wrench className="w-3.5 h-3.5" />
                                        {tr('Introduce this improvement (review the diff before applying)', 'この改善をリポジトリへ導入する（Diff プレビューで確認後に適用）')}
                                      </div>
                                      <div className="flex flex-wrap gap-2">
                                        <button
                                          type="button"
                                          disabled={
                                            aiPlanningId !== null ||
                                            previewingKey !== null ||
                                            !preflight?.claude_available
                                          }
                                          onClick={() => void handleAiPlan(item.id)}
                                          title={
                                            preflight?.claude_available
                                              ? tr('claude -p (read-only) reads the feedback and the repository, and drafts a fix', 'claude -p（読み取り専用）が指摘本文とリポジトリを読んで修正案を作ります')
                                              : (preflight?.claude_issue ?? '')
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg bg-violet-600/85 hover:bg-violet-500 disabled:opacity-50 disabled:hover:bg-violet-600/85 px-2.5 py-1.5 text-[11px] font-semibold text-white transition"
                                        >
                                          {aiPlanningId === item.id ? (
                                            <Loader2 className="w-3.5 h-3.5 animate-spin" />
                                          ) : (
                                            <Sparkles className="w-3.5 h-3.5" />
                                          )}
                                          {aiPlanningId === item.id
                                            ? tr('AI is drafting a fix…', 'AI が修正案を作成中…')
                                            : tr('Draft a fix with AI', 'AI で修正案を作る')}
                                        </button>
                                        <button
                                          type="button"
                                          onClick={() =>
                                            void handleCopyFixPrompt(
                                              `imp:${item.id}`,
                                              { improvement_id: item.id },
                                              'this finding',
                                              'この指摘',
                                            )
                                          }
                                          title={
                                            en
                                              ? 'Copy an LLM-ready fix prompt for this finding (ready for Claude Code / Codex)'
                                              : 'この指摘の AI 修正プロンプトをコピー（Claude Code / Codex へそのまま貼り付けできます）'
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg border border-[#283552] bg-[#151e30] hover:bg-[#1e2a42] px-2.5 py-1.5 text-[11px] font-medium text-slate-200 transition"
                                        >
                                          {copiedPromptKey === `imp:${item.id}` ? (
                                            <Check className="w-3.5 h-3.5 text-emerald-400" />
                                          ) : (
                                            <Copy className="w-3.5 h-3.5 text-indigo-300" />
                                          )}
                                          <span>
                                            {copiedPromptKey === `imp:${item.id}`
                                              ? en
                                                ? 'Copied!'
                                                : 'コピー完了'
                                              : en
                                                ? 'Copy Fix Prompt'
                                                : 'この指摘の修正プロンプト'}
                                          </span>
                                        </button>
                                        <button
                                          type="button"
                                          disabled={previewingKey !== null}
                                          onClick={() =>
                                            void handlePreviewPlan(item.id, 'harness_rule')
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg bg-indigo-600/85 hover:bg-indigo-500 px-2.5 py-1.5 text-[11px] font-semibold text-white transition"
                                        >
                                          <FileCode2 className="w-3.5 h-3.5" />
                                          {tr('Create .claude/rules rule', '.claude/rules ルール作成')}
                                        </button>
                                        <button
                                          type="button"
                                          disabled={previewingKey !== null}
                                          onClick={() =>
                                            void handlePreviewPlan(item.id, 'stop_hook')
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600/80 hover:bg-emerald-500 px-2.5 py-1.5 text-[11px] font-semibold text-white transition"
                                        >
                                          <Shield className="w-3.5 h-3.5" />
                                          {tr('Check script + hook', 'チェックスクリプト＋Hook配線')}
                                        </button>
                                        <button
                                          type="button"
                                          disabled={previewingKey !== null}
                                          onClick={() =>
                                            void handlePreviewPlan(item.id, 'prose_spec')
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg border border-sky-500/40 bg-sky-500/15 hover:bg-sky-500/25 px-2.5 py-1.5 text-[11px] font-semibold text-sky-200 transition"
                                        >
                                          <FileCheck2 className="w-3.5 h-3.5" />
                                          {tr('Spec / decision table (.spec.md)', '仕様・決定表 (.spec.md)')}
                                        </button>
                                        <button
                                          type="button"
                                          onClick={() =>
                                            void copyText(
                                              buildGithubIssueMarkdown(
                                                item,
                                                pat,
                                                state.repo_slug,
                                                locale,
                                              ),
                                              tr('GitHub issue template', 'GitHub Issue テンプレート'),
                                            )
                                          }
                                          className="inline-flex items-center gap-1.5 rounded-lg border border-slate-700 bg-[#121928] hover:bg-[#1a2438] px-2.5 py-1.5 text-[11px] text-slate-200 transition"
                                        >
                                          <ClipboardCopy className="w-3.5 h-3.5" />
                                          {tr('Copy issue Markdown', 'Issue用MDコピー')}
                                        </button>
                                      </div>
                                      {aiPlans[item.id] && (
                                        <AiPlanPanel
                                          result={aiPlans[item.id]}
                                          locale={locale}
                                          onShowDiff={onStagePlan}
                                          onCopy={(text, label) => void copyText(text, label)}
                                          onClose={() =>
                                            setAiPlans((prev) => {
                                              const next = { ...prev };
                                              delete next[item.id];
                                              return next;
                                            })
                                          }
                                        />
                                      )}
                                      <div className="flex flex-wrap items-center gap-3 pt-1 text-[11px] text-slate-400">
                                        <button
                                          type="button"
                                          onClick={() => onJumpToView('guardrails')}
                                          className="hover:text-indigo-300 inline-flex items-center gap-1"
                                        >
                                          {tr('Open Guardrails', 'Guardrails を開く')} <ArrowRight className="w-3 h-3" />
                                        </button>
                                        <button
                                          type="button"
                                          onClick={() => onJumpToView('doctor')}
                                          className="hover:text-indigo-300 inline-flex items-center gap-1"
                                        >
                                          {tr('Open Doctor CI checks', 'Doctor CI診断を開く')} <ArrowRight className="w-3 h-3" />
                                        </button>
                                        <button
                                          type="button"
                                          onClick={() => onJumpToView('prose')}
                                          className="hover:text-indigo-300 inline-flex items-center gap-1"
                                        >
                                          {tr('Open Prose Studio', 'Prose Studio を開く')} <ArrowRight className="w-3 h-3" />
                                        </button>
                                      </div>
                                    </div>

                                    {/* 担当者・導入PR・メモの記録 */}
                                    <div className="rounded-lg border border-[#1a2438] bg-[#0d1320] p-3 space-y-2.5">
                                      <div className="text-[11px] font-semibold text-slate-400">
                                        {tr('Progress notes (owner, implementation PR, retrospective)', '改善の推進記録（担当・導入PR・ふりかえりメモ）')}
                                      </div>
                                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-2">
                                        <input
                                          type="text"
                                          value={editBuf.owner}
                                          onChange={(e) =>
                                            setEditingFields((prev) => ({
                                              ...prev,
                                              [item.id]: { ...editBuf, owner: e.target.value },
                                            }))
                                          }
                                          placeholder={tr('Owner (e.g. @sato-lead)', '担当者（例: @sato-lead）')}
                                          className="rounded-md border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-100"
                                        />
                                        <input
                                          type="text"
                                          value={editBuf.implementation_pr}
                                          onChange={(e) =>
                                            setEditingFields((prev) => ({
                                              ...prev,
                                              [item.id]: {
                                                ...editBuf,
                                                implementation_pr: e.target.value,
                                              },
                                            }))
                                          }
                                          placeholder={tr('Implementation PR (e.g. #425 or a PR URL)', '導入PR（例: #425 や PR URL）')}
                                          className="rounded-md border border-slate-700 bg-[#090d16] px-2.5 py-1.5 font-mono text-xs text-slate-100"
                                        />
                                      </div>
                                      <textarea
                                        rows={2}
                                        value={editBuf.notes}
                                        onChange={(e) =>
                                          setEditingFields((prev) => ({
                                            ...prev,
                                            [item.id]: { ...editBuf, notes: e.target.value },
                                          }))
                                        }
                                        placeholder={tr('Record verification results, remaining exceptions, next actions, etc.', '検証結果・残した例外判断・次のアクションなどを記録')}
                                        className="w-full rounded-md border border-slate-700 bg-[#090d16] px-2.5 py-1.5 text-xs text-slate-100"
                                      />
                                      <div className="flex items-center justify-between">
                                        <button
                                          type="button"
                                          onClick={() => void handleDeleteImprovement(item.id)}
                                          className="inline-flex items-center gap-1 text-[11px] text-slate-500 hover:text-rose-400"
                                        >
                                          <Trash2 className="w-3.5 h-3.5" />
                                          {tr('Delete this item', 'この項目を削除')}
                                        </button>
                                        <button
                                          type="button"
                                          disabled={savingId === item.id}
                                          onClick={() => void handleSaveDetails(item)}
                                          className="rounded-md bg-slate-700 hover:bg-slate-600 px-3 py-1 text-xs font-medium text-white transition"
                                        >
                                          {savingId === item.id ? tr('Saving…', '保存中…') : tr('Save notes', '記録を保存')}
                                        </button>
                                      </div>
                                    </div>
                                  </div>
                                </div>
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </div>
                  )}
                </section>
              )}

              {tab === 'patterns' && (
                <section className="space-y-4">
                  {/* リポジトリ既存チェック資産 + カテゴリ分布 */}
                  <div className="grid grid-cols-1 lg:grid-cols-2 gap-4">
                    <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-4 space-y-3">
                      <div className="text-xs font-bold text-white">
                        {tr('Existing automated checks in this repository', '対象リポジトリの既存機械チェック資産')}
                      </div>
                      <InventoryPills inventory={state.inventory} locale={locale} />
                    </div>

                    <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-4 space-y-3">
                      <div className="text-xs font-bold text-white">
                        {tr(
                          `Feedback by category (last ${state.days} days)`,
                          `指摘カテゴリ別分布（直近${state.days}日）`,
                        )}
                      </div>
                      {summary.category_counts.length === 0 ? (
                        <div className="text-xs text-slate-400">{tr('No recurring feedback', '反復指摘がありません')}</div>
                      ) : (
                        <div className="space-y-2">
                          {summary.category_counts.map((c) => {
                            const max = Math.max(
                              1,
                              ...summary.category_counts.map((x) => x.signal_count),
                            );
                            const pct = Math.round((c.signal_count / max) * 100);
                            return (
                              <div key={c.category} className="space-y-1">
                                <div className="flex items-center justify-between text-[11px]">
                                  <span className="text-slate-200">
                                    {CATEGORY_LABELS[c.category][locale]}
                                  </span>
                                  <span className="text-slate-400 font-mono">
                                    {tr(`${c.signal_count}`, `${c.signal_count}件`)} ({c.pr_count} PRs)
                                  </span>
                                </div>
                                <div className="h-1.5 rounded-full bg-[#162033] overflow-hidden">
                                  <div
                                    className="h-full rounded-full bg-indigo-500"
                                    style={{ width: `${pct}%` }}
                                  />
                                </div>
                              </div>
                            );
                          })}
                        </div>
                      )}
                    </div>
                  </div>

                  {/* AI 深掘り分析結果（実行済みの場合） */}
                  {state.ai_insights && (
                    <div className="rounded-xl border border-violet-500/35 bg-violet-950/15 p-4 space-y-3">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="flex items-center gap-2 text-xs font-bold text-violet-200">
                          <Sparkles className="w-4 h-4 text-violet-400" />
                          {tr('AI deep analysis result (isolated, read-only)', 'AI 深掘り分析結果（Read-Only 隔離実行）')}
                        </div>
                        <span className="text-[11px] text-slate-400">
                          {formatDateTime(state.ai_insights.generated_at)}
                        </span>
                      </div>
                      <p className="text-xs text-slate-200 leading-relaxed">
                        {state.ai_insights.executive_summary}
                      </p>
                      <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
                        {state.ai_insights.findings.map((f, idx) => (
                          <div
                            key={idx}
                            className="rounded-lg border border-violet-500/25 bg-[#0d1320] p-3 space-y-2"
                          >
                            <div className="flex items-start justify-between gap-2">
                              <div className="text-xs font-semibold text-white">{f.title}</div>
                              <button
                                type="button"
                                onClick={() =>
                                  void prReviewApi
                                    .createImprovement({
                                      title: f.title,
                                      description: f.rationale,
                                      category: f.category,
                                      mechanizability: f.mechanizability,
                                      mechanism: f.mechanism,
                                      priority: 'high',
                                      suggested_check_snippet: f.suggested_check,
                                      evidence_prs: f.related_prs,
                                    })
                                    .then((next) => {
                                      applyState(next);
                                      notify('ok', tr('Added the AI proposal to the backlog', 'AI提案を改善バックログへ追加しました'));
                                    })
                                    .catch((e) => notify('err', String(e)))
                                }
                                className="shrink-0 rounded bg-violet-600/80 hover:bg-violet-500 px-2 py-0.5 text-[10.5px] font-semibold text-white"
                              >
                                {tr('+ Add to backlog', '+ バックログへ追加')}
                              </button>
                            </div>
                            <p className="text-[11px] text-slate-300">{f.rationale}</p>
                            <pre className="rounded bg-[#070a12] p-2 text-[10.5px] font-mono text-emerald-200/90 whitespace-pre-wrap">
                              {f.suggested_check}
                            </pre>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}

                  {/* 反復パターン詳細リスト */}
                  <div className="space-y-3">
                    {state.patterns.map((pat) => {
                      const mechMeta = MECHANIZABILITY_META[pat.mechanizability];
                      return (
                        <div
                          key={pat.id}
                          className="rounded-xl border border-[#1d2638] bg-[#0d1320] p-4 space-y-3"
                        >
                          <div className="flex flex-wrap items-start justify-between gap-3">
                            <div className="space-y-1">
                              <div className="flex flex-wrap items-center gap-2">
                                <PastBugBadge signals={pat.signals} en={en} />
                                <span
                                  className={`px-2 py-0.5 rounded border text-[10.5px] font-semibold ${mechMeta.badgeClass}`}
                                >
                                  {mechMeta[locale]}
                                </span>
                                <span className="px-2 py-0.5 rounded bg-[#162033] text-[10.5px] text-slate-300">
                                  {MECHANISM_LABELS[pat.recommended_mechanism][locale]}
                                </span>
                                <span className="text-[11px] text-slate-400">
                                  {pat.pr_count} PRs /{' '}
                                  {tr(`${pat.occurrence_count} occurrences`, `${pat.occurrence_count}件`)}
                                  {pat.reviewers.length > 0 &&
                                    ` · ${tr('Reviewers', 'レビュアー')}: ${pat.reviewers.join(', ')}`}
                                </span>
                              </div>
                              <h3 className="text-sm font-bold text-white">{pat.title}</h3>
                              <p className="text-xs text-slate-300">{pat.rationale}</p>
                            </div>
                            <div className="flex items-center gap-2 shrink-0">
                              <button
                                type="button"
                                onClick={() =>
                                  void handleCopyFixPrompt(
                                    `pat:${pat.id}`,
                                    { pattern_id: pat.id },
                                    'this pattern',
                                    'この指摘',
                                  )
                                }
                                title={
                                  en
                                    ? 'Copy an LLM-ready fix prompt for this recurring pattern'
                                    : 'この反復指摘の AI 修正プロンプトをコピー（Claude Code / Codex へそのまま貼り付けできます）'
                                }
                                className="inline-flex items-center gap-1.5 rounded-lg border border-[#283552] bg-[#151e30] hover:bg-[#1e2a42] px-2.5 py-1 text-[11px] font-medium text-slate-200 transition"
                              >
                                {copiedPromptKey === `pat:${pat.id}` ? (
                                  <Check className="w-3.5 h-3.5 text-emerald-400" />
                                ) : (
                                  <Copy className="w-3.5 h-3.5 text-indigo-300" />
                                )}
                                <span>
                                  {copiedPromptKey === `pat:${pat.id}`
                                    ? en
                                      ? 'Copied!'
                                      : 'コピー完了'
                                    : en
                                      ? 'Copy Fix Prompt'
                                      : 'この指摘の修正プロンプト'}
                                </span>
                              </button>
                              <span className="font-mono text-xs px-2 py-1 rounded bg-[#131b2c] text-indigo-300">
                                Score {pat.priority_score}
                              </span>
                            </div>
                          </div>

                          <div className="grid grid-cols-1 md:grid-cols-2 gap-2">
                            {pat.signals.map((sig) => (
                              <div
                                key={sig.id}
                                className="rounded-lg border border-[#1a2438] bg-[#090d16] p-2.5 text-[11px] space-y-1"
                              >
                                <div className="flex items-center justify-between gap-2">
                                  <a
                                    href={sig.pr_url}
                                    target="_blank"
                                    rel="noreferrer"
                                    className="font-mono font-semibold text-indigo-300 hover:underline"
                                  >
                                    #{sig.pr_number} {sig.pr_title.slice(0, 32)}
                                  </a>
                                  <span className="text-slate-500">@{sig.author}</span>
                                </div>
                                <div className="text-slate-300">{sig.excerpt}</div>
                              </div>
                            ))}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                </section>
              )}

              {tab === 'prs' && (
                <section className="space-y-4">
                  <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] overflow-x-auto">
                    <table className="w-full text-left border-collapse text-xs">
                      <thead>
                        <tr className="border-b border-[#1c263a] text-[11px] text-slate-400">
                          <th className="py-2.5 px-3">PR</th>
                          <th className="py-2.5 px-3">{tr('State', '状態')}</th>
                          <th className="py-2.5 px-3">{tr('Author', '作成者')}</th>
                          <th className="py-2.5 px-3">{tr('Size', '変更規模')}</th>
                          <th className="py-2.5 px-3">CI</th>
                          <th className="py-2.5 px-3">{tr('Changes requested', '差戻し')}</th>
                          <th className="py-2.5 px-3">{tr('Findings', '抽出指摘')}</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-[#172033]">
                        {state.prs.map((pr) => {
                          const selected = selectedPrNo === pr.number;
                          return (
                            <tr
                              key={pr.number}
                              onClick={() =>
                                setSelectedPrNo(selected ? null : pr.number)
                              }
                              className={`cursor-pointer transition ${
                                selected ? 'bg-indigo-500/15' : 'hover:bg-[#131b2c]'
                              }`}
                            >
                              <td className="py-2.5 px-3">
                                <div className="flex items-center gap-2">
                                  <a
                                    href={pr.url}
                                    target="_blank"
                                    rel="noreferrer"
                                    onClick={(e) => e.stopPropagation()}
                                    className="font-mono font-semibold text-indigo-300 hover:underline"
                                  >
                                    #{pr.number}
                                  </a>
                                  <span className="text-slate-100 font-medium">{pr.title}</span>
                                </div>
                              </td>
                              <td className="py-2.5 px-3">
                                <span
                                  className={`px-1.5 py-0.5 rounded text-[10px] font-semibold ${
                                    pr.state === 'MERGED'
                                      ? 'bg-violet-500/20 text-violet-300'
                                      : pr.state === 'OPEN'
                                        ? 'bg-emerald-500/20 text-emerald-300'
                                        : 'bg-slate-700 text-slate-300'
                                  }`}
                                >
                                  {pr.state}
                                </span>
                              </td>
                              <td className="py-2.5 px-3 text-slate-300">@{pr.author}</td>
                              <td className="py-2.5 px-3 font-mono text-[11px]">
                                <span className="text-emerald-400">+{pr.additions}</span>{' '}
                                <span className="text-rose-400">-{pr.deletions}</span>{' '}
                                <span className="text-slate-500">({pr.changed_files}f)</span>
                              </td>
                              <td className="py-2.5 px-3">
                                <span
                                  className={`text-[11px] font-mono ${
                                    pr.ci_status === 'success'
                                      ? 'text-emerald-300'
                                      : pr.ci_status === 'failure'
                                        ? 'text-rose-300'
                                        : 'text-slate-400'
                                  }`}
                                >
                                  {pr.ci_status}
                                </span>
                              </td>
                              <td className="py-2.5 px-3 font-mono text-amber-300">
                                {pr.changes_requested_count}
                              </td>
                              <td className="py-2.5 px-3 font-mono font-semibold text-indigo-300">
                                {pr.signal_count}
                              </td>
                            </tr>
                          );
                        })}
                      </tbody>
                    </table>
                  </div>

                  {selectedPrNo !== null && (
                    <div className="rounded-xl border border-indigo-500/35 bg-[#0d1320] p-4 space-y-2.5">
                      <div className="flex items-center justify-between">
                        <span className="text-xs font-bold text-indigo-200">
                          {tr(
                            `Feedback and checks found in PR #${selectedPrNo} (${signalsForSelectedPr.length})`,
                            `PR #${selectedPrNo} から抽出された指摘・確認事項（${signalsForSelectedPr.length}件）`,
                          )}
                        </span>
                        <button
                          type="button"
                          onClick={() => setSelectedPrNo(null)}
                          className="text-slate-400 hover:text-slate-200"
                        >
                          <X className="w-4 h-4" />
                        </button>
                      </div>
                      {signalsForSelectedPr.length === 0 ? (
                        <p className="text-xs text-slate-400">
                          {tr('No feedback in this PR was grouped into a recurring pattern.', 'この PR に反復パターンとして抽出された指摘はありません。')}
                        </p>
                      ) : (
                        <div className="space-y-2">
                          {signalsForSelectedPr.map(({ signal, pattern }) => (
                            <div
                              key={signal.id}
                              className="rounded-lg border border-[#1a2438] bg-[#090d16] p-3 text-xs space-y-1"
                            >
                              <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
                                <span className="font-semibold text-indigo-300">
                                  {pattern.title}
                                </span>
                                <span className="text-slate-400">
                                  @{signal.author} {signal.file_path ?? ''}
                                </span>
                              </div>
                              <p className="text-slate-200">{signal.body}</p>
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  )}
                </section>
              )}

              {tab === 'history' && (
                <section className="space-y-4">
                  {state.snapshots.length >= 2 && (
                    <div className="rounded-xl border border-indigo-500/30 bg-indigo-950/15 p-4 flex flex-wrap items-center justify-between gap-4 text-xs">
                      <div>
                        <div className="font-bold text-indigo-200">
                          {tr('Improvement over time (first snapshot → latest)', '改善サイクル比較（初回スナップショット → 最新）')}
                        </div>
                        <div className="text-[11px] text-slate-400">
                          {formatDateTime(
                            state.snapshots[state.snapshots.length - 1].scanned_at,
                          )}{' '}
                          → {formatDateTime(state.snapshots[0].scanned_at)}
                        </div>
                      </div>
                      <div className="flex flex-wrap items-center gap-5 font-mono">
                        <div>
                          <div className="text-[10px] text-slate-400">{tr('Recurring findings', '反復指摘数')}</div>
                          <div className="text-sm font-bold text-white">
                            {state.snapshots[state.snapshots.length - 1].total_signals} →{' '}
                            {state.snapshots[0].total_signals}
                          </div>
                        </div>
                        <div>
                          <div className="text-[10px] text-slate-400">{tr('Implemented / verified', '導入・検証済み')}</div>
                          <div className="text-sm font-bold text-emerald-300">
                            {state.snapshots[state.snapshots.length - 1].implemented_improvements +
                              state.snapshots[state.snapshots.length - 1].verified_improvements}{' '}
                            →{' '}
                            {state.snapshots[0].implemented_improvements +
                              state.snapshots[0].verified_improvements}
                          </div>
                        </div>
                      </div>
                    </div>
                  )}

                  <div className="rounded-xl border border-[#1d2638] bg-[#0d1320] overflow-x-auto">
                    <table className="w-full text-left border-collapse text-xs">
                      <thead>
                        <tr className="border-b border-[#1c263a] text-[11px] text-slate-400">
                          <th className="py-2.5 px-3">{tr('Scanned at', '調査日時')}</th>
                          <th className="py-2.5 px-3">{tr('Target / period', '対象 / 期間')}</th>
                          <th className="py-2.5 px-3">{tr('PRs', 'PR数')}</th>
                          <th className="py-2.5 px-3">{tr('Findings', '指摘数')}</th>
                          <th className="py-2.5 px-3">{tr('Recurring patterns', '反復パターン')}</th>
                          <th className="py-2.5 px-3">{tr('Automatable', '機械化率')}</th>
                          <th className="py-2.5 px-3">{tr('Implemented / verified', '導入 / 検証済')}</th>
                          <th className="py-2.5 px-3">{tr('Recurred', '再発')}</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-[#172033]">
                        {state.snapshots.map((snap) => (
                          <tr key={snap.id} className="hover:bg-[#131b2c]">
                            <td className="py-2.5 px-3 font-mono text-[11px] text-slate-300">
                              {formatDateTime(snap.scanned_at)}
                            </td>
                            <td className="py-2.5 px-3 text-slate-200">
                              <span className="font-mono">{snap.repo_slug}</span>{' '}
                              <span className="text-slate-500">({snap.days}d)</span>
                            </td>
                            <td className="py-2.5 px-3 font-mono">{snap.total_prs}</td>
                            <td className="py-2.5 px-3 font-mono">{snap.total_signals}</td>
                            <td className="py-2.5 px-3 font-mono">
                              {snap.recurring_pattern_count}
                            </td>
                            <td className="py-2.5 px-3 font-mono text-emerald-300">
                              {snap.mechanizable_ratio_pct}%
                            </td>
                            <td className="py-2.5 px-3 font-mono text-sky-300">
                              {snap.implemented_improvements} / {snap.verified_improvements}
                            </td>
                            <td className="py-2.5 px-3 font-mono">
                              <span
                                className={
                                  snap.recurrence_alert_count > 0
                                    ? 'text-rose-400 font-bold'
                                    : 'text-slate-500'
                                }
                              >
                                {snap.recurrence_alert_count}
                              </span>
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </section>
              )}
            </>
          )
        )}
      </div>

      {/* Markdown レポート出力モーダル */}
      {exportModal && (
        <div
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
          onClick={() => setExportModal(null)}
        >
          <div
            className="w-full max-w-3xl max-h-[82vh] flex flex-col rounded-2xl border border-[#243047] bg-[#0d1320] shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="px-4 py-3 border-b border-[#1c263a] flex items-center justify-between">
              <span className="text-xs font-bold text-white">{exportModal.filename}</span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => void copyText(exportModal.markdown, tr('Markdown report', 'Markdown レポート'))}
                  className="inline-flex items-center gap-1 rounded-lg bg-indigo-600 hover:bg-indigo-500 px-3 py-1 text-xs font-semibold text-white"
                >
                  <ClipboardCopy className="w-3.5 h-3.5" />
                  {tr('Copy', 'コピー')}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const blob = new Blob([exportModal.markdown], { type: 'text/markdown' });
                    const url = URL.createObjectURL(blob);
                    const a = document.createElement('a');
                    a.href = url;
                    a.download = exportModal.filename;
                    a.click();
                    URL.revokeObjectURL(url);
                  }}
                  className="inline-flex items-center gap-1 rounded-lg border border-slate-700 bg-[#151e30] hover:bg-[#1c2840] px-3 py-1 text-xs text-slate-200"
                >
                  <Download className="w-3.5 h-3.5" />
                  {tr('Save', '保存')}
                </button>
                <button
                  type="button"
                  onClick={() => setExportModal(null)}
                  className="text-slate-400 hover:text-slate-200"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>
            <pre className="p-4 overflow-auto text-xs font-mono text-slate-200 whitespace-pre-wrap leading-relaxed">
              {exportModal.markdown}
            </pre>
          </div>
        </div>
      )}

      {/* JSON インポートモーダル（ネットワーク分離環境向け） */}
      {showResetModal && (
        <div
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
          onClick={() => !resetting && setShowResetModal(false)}
          onKeyDown={(e) => {
            if (e.key === 'Escape' && !resetting) setShowResetModal(false);
          }}
        >
          <div
            role="dialog"
            aria-modal="true"
            aria-labelledby="pr-reset-title"
            className="w-full max-w-md rounded-2xl border border-[#243047] bg-[#0d1320] p-5 space-y-3 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <h3 id="pr-reset-title" className="text-sm font-bold text-white">
              {en ? 'Reset PR diagnosis?' : 'PR 診断をリセットしますか？'}
            </h3>
            <p className="text-xs text-slate-300 leading-relaxed">
              {en
                ? 'This deletes the scan results, improvement backlog (including manually added items, statuses and notes), scan history and AI results for this repository. This cannot be undone.'
                : 'このリポジトリの調査結果、改善バックログ（手動で追加した項目・ステータス・メモを含む）、調査履歴、AI の分析結果を削除します。元に戻せません。'}
            </p>
            <p className="text-xs text-slate-400 leading-relaxed">
              {en
                ? 'Rules, hooks and other files already applied to the repository are kept.'
                : 'リポジトリに適用済みのルールやフックなどのファイルは残ります。'}
            </p>
            <div className="flex justify-end gap-2 pt-1">
              <button
                type="button"
                autoFocus
                disabled={resetting}
                onClick={() => setShowResetModal(false)}
                className="rounded-lg border border-slate-700 px-3 py-1.5 text-xs text-slate-300 disabled:opacity-50"
              >
                {en ? 'Cancel' : 'キャンセル'}
              </button>
              <button
                type="button"
                disabled={resetBlocked}
                onClick={() => void handleReset()}
                className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 hover:bg-rose-500 disabled:opacity-50 px-4 py-1.5 text-xs font-semibold text-white"
              >
                {resetting && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
                {en ? 'Reset' : 'リセットする'}
              </button>
            </div>
          </div>
        </div>
      )}

      {showImportModal && (
        <div
          className="fixed inset-0 z-50 bg-black/70 backdrop-blur-xs flex items-center justify-center p-4"
          onClick={() => setShowImportModal(false)}
        >
          <div
            className="w-full max-w-2xl rounded-2xl border border-[#243047] bg-[#0d1320] p-5 space-y-3 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-bold text-white">{tr('Import PR JSON data', 'PR JSON データ取り込み')}</h3>
              <button
                type="button"
                onClick={() => setShowImportModal(false)}
                className="text-slate-400 hover:text-slate-200"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <p className="text-xs text-slate-400">
              {tr(
                'Even without `gh`, you can paste a JSON array of PRs (`number`, `title`, `url`, `state`, `author`, `body`, `created_at`, `updated_at`, `review_comments`, `reviews`) and run the diagnosis.',
                '`gh` が使えない環境でも、PR 配列 JSON（`number`, `title`, `url`, `state`, `author`, `body`, `created_at`, `updated_at`, `review_comments`, `reviews`）を貼り付けて診断できます。',
              )}
            </p>
            <textarea
              rows={10}
              value={importJsonText}
              onChange={(e) => setImportJsonText(e.target.value)}
              placeholder='[{"number": 1, "title": "...", "url": "...", "state": "MERGED", "author": "dev", "body": "", "created_at": "2026-12-01T00:00:00Z", "updated_at": "2026-12-02T00:00:00Z", "additions": 10, "deletions": 2, "changed_files": 1, "review_comments": [...]}]'
              className="w-full rounded-lg border border-slate-700 bg-[#070a12] p-3 font-mono text-xs text-slate-200"
            />
            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => setShowImportModal(false)}
                className="rounded-lg border border-slate-700 px-3 py-1.5 text-xs text-slate-300"
              >
                {tr('Cancel', 'キャンセル')}
              </button>
              <button
                type="button"
                disabled={!importJsonText.trim() || scanning}
                onClick={() => void handleImportJson()}
                className="rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-50 px-4 py-1.5 text-xs font-semibold text-white"
              >
                {tr('Import and diagnose', '取り込んで診断する')}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}

function AiPreflightPanel({ report, en }: { report: AiPreflightReport; en: boolean }) {
  const readiness = {
    ready: { ja: '準備完了', en: 'Ready', cls: 'text-emerald-300' },
    needs_attention: { ja: '要確認', en: 'Needs attention', cls: 'text-amber-300' },
    blocked: { ja: '診断不可', en: 'Blocked', cls: 'text-rose-300' },
  }[report.readiness];
  const statusMeta = {
    ok: { ja: 'OK', en: 'OK', cls: 'text-emerald-300' },
    warning: { ja: '注意', en: 'Warning', cls: 'text-amber-300' },
    missing: { ja: 'なし', en: 'Missing', cls: 'text-rose-300' },
  };
  return (
    <details
      open
      className="rounded-xl border border-violet-500/30 bg-violet-950/10 px-3.5 py-2.5 text-xs text-slate-200"
    >
      <summary className="cursor-pointer select-none">
        <strong>{en ? 'AI environment check' : 'AI 環境チェック'}</strong>{' '}
        <strong className={readiness.cls}>{en ? readiness.en : readiness.ja}</strong>
        <span className="ml-2 text-[11px] text-slate-400">
          {formatDateTime(report.generated_at)} / {report.model}
        </span>
      </summary>
      <div className="mt-2 space-y-2 leading-relaxed">
        <p>{report.summary}</p>
        <ul className="space-y-1.5">
          {report.checks.map((c, i) => (
            <li key={i} className="flex items-start gap-2">
              <span className={`w-14 shrink-0 font-semibold ${statusMeta[c.status].cls}`}>
                {en ? statusMeta[c.status].en : statusMeta[c.status].ja}
              </span>
              <span className="min-w-0 break-words">
                <strong>{c.area}</strong>: {c.detail}
                {c.evidence_paths.length > 0 && (
                  <span className="block font-mono text-[10.5px] text-slate-400 break-all">
                    {c.evidence_paths.join(', ')}
                  </span>
                )}
              </span>
            </li>
          ))}
        </ul>
        {report.recommendations.length > 0 && (
          <div>
            <strong>{en ? 'Recommended before scanning' : '診断前に直すとよいこと'}</strong>
            <ol className="list-decimal pl-5 mt-1 space-y-0.5">
              {report.recommendations.map((r, i) => (
                <li key={i}>{r}</li>
              ))}
            </ol>
          </div>
        )}
      </div>
    </details>
  );
}

function InventoryPills({
  inventory,
  locale,
}: {
  inventory: PrReviewWorkspaceState['inventory'];
  locale: Locale;
}) {
  const tr = (en: string, ja: string) => (locale === 'ja' ? ja : en);
  const yesNo = (v: boolean) => (v ? tr('yes', 'あり') : tr('no', 'なし'));
  const rows: Array<{ label: string; items: string[] }> = [
    { label: tr('Languages', '言語'), items: inventory.languages },
    { label: 'CI', items: inventory.ci_workflows },
    { label: 'Linter / Format', items: inventory.linters },
    { label: tr('Test runners', 'テスト基盤'), items: inventory.test_runners },
    { label: tr('Harness hooks', 'ハーネス Hook'), items: inventory.harness_hooks },
  ];
  return (
    <div className="space-y-2 text-[11px]">
      {rows.map((r) => (
        <div key={r.label} className="flex flex-wrap items-center gap-1.5">
          <span className="w-24 shrink-0 text-slate-500">{r.label}</span>
          {r.items.length === 0 ? (
            <span className="text-slate-600">{tr('not detected', '未検出')}</span>
          ) : (
            r.items.map((it) => (
              <span
                key={it}
                className="px-2 py-0.5 rounded bg-[#141d2e] border border-[#22304a] font-mono text-[10.5px] text-slate-200"
              >
                {it}
              </span>
            ))
          )}
        </div>
      ))}
      <div className="flex flex-wrap items-center gap-2 pt-1">
        <span
          className={`px-2 py-0.5 rounded border text-[10.5px] ${
            inventory.has_pr_template
              ? 'bg-emerald-500/12 border-emerald-500/35 text-emerald-300'
              : 'bg-slate-800/60 border-slate-700 text-slate-500'
          }`}
        >
          {tr('PR template', 'PR テンプレート')}: {yesNo(inventory.has_pr_template)}
        </span>
        <span
          className={`px-2 py-0.5 rounded border text-[10.5px] ${
            inventory.has_codeowners
              ? 'bg-emerald-500/12 border-emerald-500/35 text-emerald-300'
              : 'bg-slate-800/60 border-slate-700 text-slate-500'
          }`}
        >
          CODEOWNERS: {yesNo(inventory.has_codeowners)}
        </span>
        <span
          className={`px-2 py-0.5 rounded border text-[10.5px] ${
            inventory.has_specs
              ? 'bg-emerald-500/12 border-emerald-500/35 text-emerald-300'
              : 'bg-slate-800/60 border-slate-700 text-slate-500'
          }`}
        >
          {tr('Spec/Prose specs', 'Spec/Prose 仕様書')}: {yesNo(inventory.has_specs)}
        </span>
      </div>
    </div>
  );
}

interface AiPlanPanelProps {
  result: AiPlanResult;
  locale: Locale;
  onShowDiff: (plan: TransactionPlan) => void;
  onCopy: (text: string, label: string) => void;
  onClose: () => void;
}

/** AI 修正案の結果（Diff 対象・変更不要の理由・手動で適用する提案）を表示する。 */
function AiPlanPanel({ result, locale, onShowDiff, onCopy, onClose }: AiPlanPanelProps) {
  const tr = (en: string, ja: string) => (locale === 'ja' ? ja : en);
  const plan = result.plan;
  return (
    <div className="rounded-lg border border-violet-500/30 bg-violet-500/8 p-3 space-y-2.5">
      <div className="flex items-start justify-between gap-2">
        <div className="text-[11px] font-semibold text-violet-200 flex items-center gap-1.5">
          <Sparkles className="w-3.5 h-3.5" />
          {tr('AI fix proposal', 'AI 修正案')}
          <span className="font-normal text-slate-400">
            {tr(' (', '（')}
            {result.model} / {new Date(result.generated_at).toLocaleString()}
            {tr(')', '）')}
          </span>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="text-slate-500 hover:text-slate-300"
          aria-label={tr('Close', '閉じる')}
        >
          <X className="w-3.5 h-3.5" />
        </button>
      </div>

      {result.summary && (
        <p className="text-xs leading-relaxed text-slate-200 whitespace-pre-wrap">{result.summary}</p>
      )}

      {result.no_change_reason && (
        <div className="rounded-md border border-amber-500/30 bg-amber-500/10 px-2.5 py-2 text-xs text-amber-200 whitespace-pre-wrap">
          {tr('No change needed', '変更不要と判断')}: {result.no_change_reason}
        </div>
      )}

      {plan && (
        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-semibold text-slate-300">
              {tr(
                `Changes that can be applied as a diff (${plan.changes.length})`,
                `Diff で適用できる変更（${plan.changes.length} 件）`,
              )}
            </span>
            <button
              type="button"
              onClick={() => onShowDiff(plan)}
              className="inline-flex items-center gap-1 rounded-md bg-violet-600/80 hover:bg-violet-500 px-2 py-1 text-[11px] font-semibold text-white"
            >
              <FileCode2 className="w-3 h-3" />
              {tr('Show diff', 'Diff を表示')}
            </button>
          </div>
          <ul className="space-y-0.5">
            {plan.changes.map((c) => (
              <li key={c.rel_path} className="font-mono text-[11px] text-slate-300">
                {c.operation === 'create' ? '+ ' : '~ '}
                {c.rel_path}
              </li>
            ))}
          </ul>
          {result.registered_stop_hooks.length > 0 && (
            <div className="text-[11px] text-slate-400">
              {tr('Registered as Stop Hook', 'Stop Hook に登録')}:{' '}
              <span className="font-mono text-slate-300">
                {result.registered_stop_hooks.join(', ')}
              </span>
            </div>
          )}
        </div>
      )}

      {result.manual_suggestions.length > 0 && (
        <div className="space-y-2">
          <div className="text-[11px] font-semibold text-slate-300">
            {tr('Proposals to apply by hand (not in the diff)', '手動で適用する提案（Diff の対象外）')}
          </div>
          {result.manual_suggestions.map((m, idx) => (
            <div
              key={`${m.rel_path}-${idx}`}
              className="rounded-md border border-[#1d273b] bg-[#0b101b] p-2.5 space-y-1.5"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-mono text-[11px] text-slate-200 break-all">
                  {m.rel_path || tr('(no path given)', '(パス指定なし)')}
                </span>
                <button
                  type="button"
                  onClick={() => onCopy(m.content, m.rel_path || tr('proposal', '提案'))}
                  className="inline-flex shrink-0 items-center gap-1 text-[11px] text-indigo-300 hover:text-indigo-200"
                >
                  <ClipboardCopy className="w-3 h-3" />
                  {tr('Copy', 'コピー')}
                </button>
              </div>
              {m.blocked_reason && (
                <div className="text-[11px] text-rose-300">
                  {tr('Why it is not in the diff', 'Diff にしなかった理由')}: {m.blocked_reason}
                </div>
              )}
              {m.rationale && (
                <div className="text-[11px] text-slate-400 whitespace-pre-wrap">{m.rationale}</div>
              )}
              <pre className="rounded border border-[#1d273b] bg-[#070a12] p-2 text-[11px] font-mono text-emerald-200/90 overflow-x-auto whitespace-pre-wrap leading-relaxed max-h-64">
                {m.content}
              </pre>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
