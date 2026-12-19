import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertOctagon,
  ClipboardCheck,
  GitBranch,
  Globe,
  Loader2,
  RefreshCw,
  Search,
  ShieldAlert,
  Square,
  Stethoscope,
} from 'lucide-react';
import { api, ApiHttpError } from './api';
import { SUPPORTED_LOCALES, useI18n } from './i18n';
import type {
  AiPreflightStatus,
  AutoCandidate,
  AutoStatusResponse,
  ExecutionRun,
  Overview,
  HookStage,
  LoopGraph,
  SnapshotMeta,
  StudioView,
  TraceEvent,
  TransactionPlan,
} from './types';
import { McpView } from './views/McpView';
import { DoctorView } from './views/DoctorView';
import { TopologyView } from './views/TopologyView';
import { doctorApi } from './doctor/api';
import { currentView, NAV_ITEMS } from './navigation';
import { ConsoleView } from './views/ConsoleView';
import { LoopsView } from './views/LoopsView';
import { ContextWorkbenchView } from './views/ContextWorkbenchView';
import { GuardrailsView } from './views/GuardrailsView';
import { ExecutionLabView } from './views/ExecutionLabView';
import { SpecStudioView } from './views/SpecStudioView';
import { ProseStudioView } from './views/ProseStudioView';
import { NodeInspector } from './components/NodeInspector';
import { DiffDrawer } from './components/DiffDrawer';
import { CommandPalette } from './components/CommandPalette';
import { RepoSwitcher, isDesktopHost } from './components/RepoSwitcher';
import { ReviewWorkspace, type ReviewFocusRequest } from './review/ReviewApp';
import {
  createBlankDiagnosis,
  enforceAgreementGuard,
  hasAnyInput,
  summarizeReviewForConsole,
  type ReviewDiagnosisDraft,
} from './review/model';

const BLANK_REVIEW_DRAFT = createBlankDiagnosis();

export default function App() {
  const { locale, setLocale, t } = useI18n();
  const [overview, setOverview] = useState<Overview | null>(null);
  const graph = overview?.graph ?? null;
  const doctorReport = overview?.doctor;
  const [loading, setLoading] = useState(true);
  const [enriching, setEnriching] = useState(false);
  const [scanError, setScanError] = useState('');
  const generation = useRef(0);
  const repoRoot = useRef<string | null>(null);
  const [focusKey, setFocusKey] = useState<string | null>(null);
  const [specFocus, setSpecFocus] = useState<{ path: string; line?: number | null; nonce: number } | null>(null);
  const [proseFocus, setProseFocus] = useState<{ path: string; line?: number | null; nonce: number } | null>(null);
  const fileFocusNonce = useRef(0);
  const [templates, setTemplates] = useState<LoopGraph[]>([]);
  const [snapshots, setSnapshots] = useState<SnapshotMeta[]>([]);
  const [runs, setRuns] = useState<ExecutionRun[]>([]);
  const [autoStatus, setAutoStatus] = useState<AutoStatusResponse | null>(null);
  const [startingAuto, setStartingAuto] = useState(false);
  const [stoppingAuto, setStoppingAuto] = useState(false);
  const [acknowledgingAuto, setAcknowledgingAuto] = useState(false);
  const [aiPreflight, setAiPreflight] = useState<AiPreflightStatus | null>(null);
  const focusedItem = overview?.items.find((item) => item.key === focusKey);
  const [sampleRepo, setSampleRepo] = useState<string | null>(null);
  const [recentRepos, setRecentRepos] = useState<string[]>([]);

  const [view, changeView] = useState<StudioView>(currentView);
  const setView = useCallback((next: StudioView) => {
    if (next === view) return;
    const url = new URL(window.location.href);
    url.searchParams.set('view', next);
    window.history.pushState(null, '', url);
    changeView(next);
    setFocusKey(null);
  }, [view]);
  useEffect(() => {
    const back = () => {
      setFocusKey(null);
      changeView(currentView());
    };
    window.addEventListener('popstate', back);
    return () => window.removeEventListener('popstate', back);
  }, []);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  // Spec Studio は一度開いたら非表示時もマウントを保ち、未保存の編集を保持する
  const [specMounted, setSpecMounted] = useState(view === 'spec');
  useEffect(() => {
    if (view === 'spec') setSpecMounted(true);
  }, [view]);
  // Prose Studio も同様に、一度開いたら未保存の編集を保持する
  const [proseMounted, setProseMounted] = useState(view === 'prose');
  useEffect(() => {
    if (view === 'prose') setProseMounted(true);
  }, [view]);
  const [focusWorkflow, setFocusWorkflow] = useState<string | null>(null);
  const [focusContextId, setFocusContextId] = useState<string | null>(null);

  const [drawerOpen, setDrawerOpen] = useState(false);
  const [drawerTab, setDrawerTab] = useState<'trace' | 'diff' | 'snapshots'>('trace');
  const [traceEvents, setTraceEvents] = useState<TraceEvent[]>([]);
  const [pendingPlan, setPendingPlan] = useState<TransactionPlan | null>(null);
  const pendingPlanPathsRef = useRef<string[]>([]);
  pendingPlanPathsRef.current = pendingPlan ? pendingPlan.changes.map((c) => c.rel_path) : [];
  const [applying, setApplying] = useState(false);
  const [rollingBackId, setRollingBackId] = useState<string | null>(null);

  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteMode, setPaletteMode] = useState<'search' | 'create'>('search');
  const [toast, setToast] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

  // PR診断の下書きは同じリポジトリの画面移動中だけメモリに保持する（API・AI・永続ストレージへ渡さない）
  const [reviewDraft, setReviewDraft] = useState<ReviewDiagnosisDraft>(() => createBlankDiagnosis());
  const [reviewOwnerRepo, setReviewOwnerRepo] = useState<string | null>(null);
  const [reviewSessionKey, setReviewSessionKey] = useState(0);
  const [reviewPreviewMode, setReviewPreviewMode] = useState(false);
  const [reviewFocusRequest, setReviewFocusRequest] = useState<ReviewFocusRequest | null>(null);
  const reviewFocusNonce = useRef(0);
  const [pendingRepoSwitch, setPendingRepoSwitch] = useState<
    { kind: 'dialog' } | { kind: 'path'; path: string } | null
  >(null);

  const resetReviewState = useCallback(() => {
    setReviewDraft(createBlankDiagnosis());
    setReviewOwnerRepo(null);
    setReviewSessionKey((k) => k + 1);
    setReviewPreviewMode(false);
    setReviewFocusRequest(null);
  }, []);

  // 外部からのリポジトリ切替直後でも、旧リポジトリのPR診断内容を新リポジトリに表示しない
  const activeReviewDraft =
    reviewOwnerRepo && graph?.repo_root && reviewOwnerRepo !== graph.repo_root
      ? BLANK_REVIEW_DRAFT
      : reviewDraft;
  const hasUnsavedReviewInput = !activeReviewDraft.isSample && hasAnyInput(activeReviewDraft);
  const reviewSummary = useMemo(
    () => summarizeReviewForConsole(activeReviewDraft),
    [activeReviewDraft],
  );

  const updateReviewDraft = useCallback(
    (updater: (prev: ReviewDiagnosisDraft) => ReviewDiagnosisDraft) => {
      const currentRepo = repoRoot.current;
      setReviewOwnerRepo(currentRepo);
      setReviewDraft((prev) => enforceAgreementGuard(updater(prev)));
    },
    [],
  );

  const replaceReviewDraft = useCallback((next: ReviewDiagnosisDraft) => {
    setReviewOwnerRepo(repoRoot.current);
    setReviewDraft(next);
    setReviewSessionKey((k) => k + 1);
    setReviewPreviewMode(false);
  }, []);

  const openReview = useCallback(
    (targetFieldId?: string | null) => {
      setView('review');
      if (targetFieldId) {
        reviewFocusNonce.current += 1;
        setReviewFocusRequest({ targetId: targetFieldId, nonce: reviewFocusNonce.current });
      }
    },
    [setView],
  );

  const notify = useCallback((kind: 'ok' | 'err', text: string) => {
    setToast({ kind, text });
    window.setTimeout(() => {
      setToast((cur) => (cur?.text === text ? null : cur));
    }, 4500);
  }, []);

  // リポジトリや表示言語の切替後に古い応答で上書きしない（Stage 1 即時表示 → Stage 2 追加診断）。
  const refreshAll = useCallback(async () => {
    const current = ++generation.current;
    const expectedRepo = repoRoot.current;
    setLoading(true);
    setEnriching(false);
    setScanError('');
    try {
      const base = await api.getOverviewBase();
      if (current !== generation.current) return;
      if (expectedRepo && base.graph.repo_root !== expectedRepo) return;
      if (repoRoot.current && repoRoot.current !== base.graph.repo_root) {
        resetReviewState();
      }
      repoRoot.current = base.graph.repo_root;
      setOverview(base);
      setLoading(false);

      void api.getSnapshots().then((snaps) => {
        if (current === generation.current && repoRoot.current === base.graph.repo_root) {
          setSnapshots(snaps);
        }
      }).catch((e) => notify('err', String(e)));
      void api.getRuns().then((r) => {
        if (current === generation.current && repoRoot.current === base.graph.repo_root) {
          setRuns(r);
        }
      }).catch((e) => notify('err', String(e)));
      void api.getAutoStatus().then((status) => {
        if (current === generation.current && repoRoot.current === status.repo_root) {
          setAutoStatus(status);
        }
      }).catch((e) => notify('err', String(e)));
      void api.getProjects().then((projects) => {
        if (current !== generation.current) return;
        setSampleRepo(projects.sample_repo);
        setRecentRepos(projects.recent);
      }).catch((e) => notify('err', String(e)));

      // Stage 2: MCP比較・Spec/Prose静的検査・Auto試算を同一世代で取り込む
      setEnriching(true);
      try {
        const enriched = await api.enrichOverview(
          base.scan_generation,
          pendingPlanPathsRef.current,
        );
        if (
          current !== generation.current ||
          repoRoot.current !== enriched.graph.repo_root ||
          enriched.scan_generation !== base.scan_generation
        ) {
          return;
        }
        setOverview(enriched);
      } catch (e) {
        if (current !== generation.current) return;
        if (e instanceof ApiHttpError && e.status === 409) return;
        notify('err', String(e));
      } finally {
        if (current === generation.current) setEnriching(false);
      }
    } catch (e) {
      if (current !== generation.current) return;
      if (e instanceof ApiHttpError && e.status === 409) return;
      setScanError(String(e));
      notify('err', String(e));
      setLoading(false);
    }
  }, [notify, resetReviewState]);

  useEffect(() => {
    void refreshAll();
    void api.getWorkflowTemplates().then(setTemplates).catch(() => {});
    void api.getAiPreflight().then(setAiPreflight).catch(() => {});
  }, [refreshAll, locale]);

  // ネイティブメニュー等でリポジトリが切り替わったときに全体を再取得する
  const onRepoChanged = useCallback((root: string) => {
    // 同じ切替の API 応答と WebSocket 通知が届いても初期化は一度だけ行う。
    if (root === repoRoot.current) return;
    repoRoot.current = root;
    resetReviewState();
    setPendingRepoSwitch(null);
    setOverview(null);
    setSnapshots([]);
    setRuns([]);
    setAutoStatus(null);
    setDrawerOpen(false);
    setFocusKey(null);
    setSpecFocus(null);
    setProseFocus(null);
    setSelectedNodeId(null);
    setFocusWorkflow(null);
    setFocusContextId(null);
    setPendingPlan(null);
    pendingPlanPathsRef.current = [];
    void refreshAll();
  }, [refreshAll, resetReviewState]);

  // WebSocket ライブ接続（ファイル監視同期＆リアルタイム実行トレース）
  useEffect(() => {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${proto}//${window.location.host}/ws`;
    let ws: WebSocket | null = null;
    let refreshTimer: number | undefined;
    let alive = true;
    const connect = () => {
      if (!alive) return;
      ws = new WebSocket(wsUrl);
      ws.onmessage = (msg) => {
        try {
          const parsed = JSON.parse(msg.data);
          if (parsed.type === 'repo_changed') {
            onRepoChanged(parsed.payload.repo_root);
          } else if (parsed.type === 'spec_changed') {
            // Spec Studio へ .meta ファイルの変更を通知する
            window.dispatchEvent(new CustomEvent('hc:spec-changed', { detail: parsed.payload }));
          } else if (parsed.type === 'prose_changed') {
            // Prose Studio へ Markdown 仕様書の変更を通知する
            window.dispatchEvent(new CustomEvent('hc:prose-changed', { detail: parsed.payload }));
          } else if (parsed.type === 'graph_changed') {
            window.clearTimeout(refreshTimer);
            refreshTimer = window.setTimeout(() => void refreshAll(), 180);
          } else if (parsed.type === 'trace') {
            setTraceEvents((prev) => [parsed.payload as TraceEvent, ...prev].slice(0, 200));
          } else if (parsed.type === 'auto_updated') {
            const payload = parsed.payload as AutoStatusResponse | undefined;
            if (payload && payload.repo_root === repoRoot.current) {
              setAutoStatus(payload);
            }
          } else if (parsed.type === 'run_finished') {
            const genAtEvent = generation.current;
            void api.getRuns().then((r) => {
              if (genAtEvent === generation.current) setRuns(r);
            }).catch(() => {});
            window.clearTimeout(refreshTimer);
            refreshTimer = window.setTimeout(() => void refreshAll(), 180);
          }
        } catch {
          // ignore
        }
      };
      ws.onclose = () => {
        if (alive) window.setTimeout(connect, 2500);
      };
    };
    connect();
    return () => {
      alive = false;
      window.clearTimeout(refreshTimer);
      ws?.close();
    };
  }, [onRepoChanged, refreshAll]);

  // グローバルキーボードショートカット (Cmd+K)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setPaletteMode('search');
        setPaletteOpen((v) => !v);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const stagePlan = useCallback((plan: TransactionPlan) => {
    setPendingPlan(plan);
    setDrawerTab('diff');
    setDrawerOpen(true);
  }, []);

  const handleApplyPlan = async (plan: TransactionPlan, selectedPaths: string[]) => {
    const expectedRepo = repoRoot.current;
    setApplying(true);
    try {
      const res = await api.applyTransaction(plan, selectedPaths);
      if (repoRoot.current !== expectedRepo) return;
      pendingPlanPathsRef.current = [];
      setPendingPlan(null);
      await refreshAll();
      notify('ok', t('toast.applySuccess', { id: res.snapshot.id }));
    } catch (e) {
      notify('err', String(e));
    } finally {
      setApplying(false);
    }
  };

  const handleRollback = async (snapshotId: string) => {
    const expectedRepo = repoRoot.current;
    setRollingBackId(snapshotId);
    try {
      const res = await api.rollbackSnapshot(snapshotId);
      if (repoRoot.current !== expectedRepo) return;
      await refreshAll();
      notify('ok', t('toast.rollbackSuccess', { id: snapshotId, count: res.restored_files.length }));
    } catch (e) {
      notify('err', String(e));
    } finally {
      setRollingBackId((cur) => (cur === snapshotId ? null : cur));
    }
  };

  const handleStartAuto = async (candidates: AutoCandidate[]) => {
    const currentRepo = repoRoot.current;
    if (!currentRepo || candidates.length === 0) return;
    setStartingAuto(true);
    try {
      await api.startAuto({
        repo_root: currentRepo,
        approved_candidates: candidates.map((c) => ({
          item_key: c.item_key,
          rule_id: c.rule_id,
          path: c.path,
          before_sha256: c.before_sha256,
          after_sha256: c.after_sha256,
          title: c.title,
          verification: c.verification,
        })),
        busy_paths: pendingPlanPathsRef.current,
      });
      const status = await api.getAutoStatus();
      if (repoRoot.current === status.repo_root) {
        setAutoStatus(status);
      }
    } catch (e) {
      notify('err', String(e));
    } finally {
      setStartingAuto(false);
    }
  };

  const handleStopAuto = async () => {
    setStoppingAuto(true);
    try {
      const status = await api.stopAuto();
      if (repoRoot.current === status.repo_root) {
        setAutoStatus(status);
      }
    } catch (e) {
      notify('err', String(e));
    } finally {
      setStoppingAuto(false);
    }
  };

  const handleAcknowledgeAuto = async (runId: string) => {
    setAcknowledgingAuto(true);
    try {
      const status = await api.acknowledgeAuto(runId);
      if (repoRoot.current === status.repo_root) {
        setAutoStatus(status);
      }
    } catch (e) {
      notify('err', String(e));
    } finally {
      setAcknowledgingAuto(false);
    }
  };

  const performOpenRepoDialog = async () => {
    try {
      const g = await api.openProject({ pick_dialog: true });
      onRepoChanged(g.repo_root);
      notify('ok', t('toast.repoOpened', { name: g.repo_name }));
    } catch (e) {
      const msg = String(e);
      if (!msg.includes('キャンセル') && !msg.toLowerCase().includes('cancel')) {
        notify('err', msg);
      }
    }
  };

  const performOpenPath = async (path: string) => {
    try {
      const g = await api.openProject({ path });
      onRepoChanged(g.repo_root);
      notify(
        'ok',
        path === sampleRepo
          ? t('toast.sampleOpened', { name: g.repo_name })
          : t('toast.repoOpened', { name: g.repo_name }),
      );
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handleOpenRepoDialog = async () => {
    if (hasUnsavedReviewInput) {
      setPendingRepoSwitch({ kind: 'dialog' });
      return;
    }
    await performOpenRepoDialog();
  };

  const handleOpenPath = async (path: string) => {
    if (path === repoRoot.current) return;
    if (hasUnsavedReviewInput) {
      setPendingRepoSwitch({ kind: 'path', path });
      return;
    }
    await performOpenPath(path);
  };

  const confirmRepoSwitch = async () => {
    const req = pendingRepoSwitch;
    setPendingRepoSwitch(null);
    if (!req) return;
    if (req.kind === 'dialog') {
      await performOpenRepoDialog();
    } else {
      await performOpenPath(req.path);
    }
  };

  // ブラウザ版のみ ⌘O / Ctrl+O でフォルダ選択（デスクトップ版はネイティブメニューが処理する）
  const openDialogRef = useRef(handleOpenRepoDialog);
  openDialogRef.current = handleOpenRepoDialog;
  useEffect(() => {
    if (isDesktopHost) return;
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && !e.shiftKey && e.key.toLowerCase() === 'o') {
        e.preventDefault();
        void openDialogRef.current();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const budgetPct = graph
    ? Math.min(100, Math.round((graph.always_on_tokens / Math.max(1, graph.token_budget)) * 100))
    : 0;
  const currentItems = overview?.items.filter((item) => !item.sample) ?? [];
  const blockerCount = currentItems.filter((item) => item.priority === 'critical').length;
  const repoAutoStatus =
    autoStatus && graph && autoStatus.repo_root === graph.repo_root ? autoStatus : null;
  const activeAutoRun = repoAutoStatus?.active_run ?? null;
  const activeAutoResolvedCount =
    activeAutoRun?.items.filter((it) => it.status === 'resolved').length ?? 0;

  return (
    <div className="studio-print-reset h-screen w-screen flex flex-col bg-[#090b10] text-[#e6eaf2] overflow-hidden">
      {/* 1. 統合トップヘッダーバー */}
      <header className="no-print h-12 px-3 border-b border-[#192030] bg-[#0c1018] flex items-center justify-between gap-3 shrink-0 select-none">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="flex items-center gap-2 pr-2 border-r border-[#1f283d]">
            <img
              src="/app-icon.png"
              alt="CC Harness Studio"
              className="w-6 h-6 rounded-md shadow-sm"
            />
            <span className="hidden lg:block text-xs font-bold tracking-tight text-slate-100">
              CC Harness Studio
            </span>
          </div>

          <RepoSwitcher
            repoName={graph?.repo_name ?? null}
            repoRoot={graph?.repo_root ?? null}
            recent={recentRepos}
            sampleRepo={sampleRepo}
            onPickFolder={() => void handleOpenRepoDialog()}
            onOpenPath={(p) => void handleOpenPath(p)}
          />

          {graph?.git_branch && (
            <span className="px-2 py-0.5 rounded bg-[#141b2a] border border-[#212b40] text-[11px] font-mono text-slate-300 hidden lg:flex items-center gap-1 shrink-0">
              <GitBranch className="w-3 h-3 text-indigo-400" />
              {graph.git_branch}
            </span>
          )}

        </div>

        {/* 中央: 常時コンテキスト予算ゲージ */}
        {graph && (
          <button
            onClick={() => setView('context')}
            className="hidden xl:flex items-center gap-2.5 px-3 py-1 rounded-lg bg-[#111624] hover:bg-[#161e30] border border-[#1f293e] transition"
            title={t('header.alwaysOnContextTitle')}
          >
            <span className="text-[10.5px] text-slate-400">{t('header.alwaysOnContext')}</span>
            <div className="w-28 h-2 rounded-full bg-[#090c14] overflow-hidden border border-[#222d44]">
              <div
                className={`h-full rounded-full ${
                  budgetPct > 90
                    ? 'bg-rose-500'
                    : budgetPct > 70
                    ? 'bg-amber-400'
                    : 'bg-emerald-400'
                }`}
                style={{ width: `${budgetPct}%` }}
              />
            </div>
            <span className="font-mono text-[11px] text-slate-200">
              {graph.always_on_tokens.toLocaleString()}{' '}
              <span className="text-slate-500">/ {(graph.token_budget / 1000).toFixed(0)}k</span>
            </span>
          </button>
        )}

        {/* 右: Cmd+K パレット・診断バッジ・言語切替・更新 */}
        <div className="flex items-center gap-2 shrink-0">
          <button
            onClick={() => {
              setPaletteMode('search');
              setPaletteOpen(true);
            }}
            className="px-2.5 py-1 rounded-md bg-[#121826] hover:bg-[#1a2235] border border-[#232e46] text-xs text-slate-300 flex items-center gap-2"
          >
            <Search className="w-3.5 h-3.5 text-slate-400" />
            <span className="hidden sm:inline">{t('header.searchAndCreate')}</span>
            <kbd className="px-1 rounded bg-[#1d273c] text-[10px] font-mono text-slate-400">
              ⌘K
            </kbd>
          </button>

          <button
            onClick={() => openReview()}
            title={t('header.reviewTitle')}
            className={`px-2.5 py-1 rounded-md text-xs font-medium border flex items-center gap-1.5 transition ${
              view === 'review'
                ? 'bg-indigo-600/20 border-indigo-500/55 text-indigo-200'
                : 'bg-[#121826] border-[#232e46] text-slate-200 hover:bg-[#1a2235]'
            }`}
          >
            <ClipboardCheck className="w-3.5 h-3.5 text-indigo-400" />
            <span>{t('nav.review.short')}</span>
            {hasUnsavedReviewInput && (
              <span
                className={`w-1.5 h-1.5 rounded-full ${
                  reviewSummary?.isUnverifiedCheck ? 'bg-amber-400' : 'bg-indigo-400'
                }`}
              />
            )}
          </button>

          <button
            onClick={() => setView('doctor')}
            title={t('header.doctorScoreTitle')}
            className={`px-2.5 py-1 rounded-md text-xs font-medium border flex items-center gap-1.5 transition ${
              doctorReport && doctorReport.summary.critical_failures > 0
                ? 'bg-rose-500/15 border-rose-500/45 text-rose-200 hover:bg-rose-500/20'
                : doctorReport && (doctorReport.summary.score ?? 0) >= 85
                ? 'bg-emerald-500/12 border-emerald-500/35 text-emerald-200 hover:bg-emerald-500/20'
                : 'bg-[#121826] border-[#232e46] text-slate-200 hover:bg-[#1a2235]'
            }`}
          >
            <Stethoscope
              className={`w-3.5 h-3.5 ${
                doctorReport && doctorReport.summary.critical_failures > 0
                  ? 'text-rose-400'
                  : doctorReport && (doctorReport.summary.score ?? 0) >= 85
                  ? 'text-emerald-400'
                  : 'text-sky-400'
              }`}
            />
            <span className="font-mono text-[11px]">
              Doctor{' '}
              {doctorReport
                ? doctorReport.summary.score === null
                  ? 'N/A'
                  : `${doctorReport.summary.score}%`
                : '…'}
            </span>
            {view !== 'console' && doctorReport && doctorReport.summary.critical_failures > 0 && (
              <span className="px-1 rounded bg-rose-500/30 text-[10px] font-mono text-rose-100">
                {doctorReport.summary.critical_failures}
              </span>
            )}
          </button>

          <button
            title={t('nav.console.label')}
            onClick={() => setView('console')}
            className={`px-2.5 py-1 rounded-md text-xs font-medium border flex items-center gap-1.5 ${
              blockerCount > 0
                ? 'bg-rose-500/15 border-rose-500/50 text-rose-200'
                : 'bg-[#121826] border-[#232e46] text-slate-300 hover:text-white'
            }`}
          >
            <AlertOctagon
              className={`w-3.5 h-3.5 ${blockerCount > 0 ? 'text-rose-400' : 'text-emerald-400'}`}
            />
            <span>
              {blockerCount > 0
                ? t('header.blockerCount', { count: blockerCount })
                : t('header.diagnosticsCount', { count: overview ? currentItems.length : '…' })}
            </span>
          </button>

          {/* 言語切替スイッチャー */}
          <div
            className="flex items-center rounded-md bg-[#121826] border border-[#232e46] p-0.5"
            title={t('header.languageSwitch')}
          >
            <Globe className="w-3 h-3 text-slate-500 mx-1 hidden sm:block" />
            {SUPPORTED_LOCALES.map((opt) => (
              <button
                key={opt.code}
                onClick={() => setLocale(opt.code)}
                className={`px-1.5 py-0.5 rounded text-[10.5px] font-mono font-medium transition ${
                  locale === opt.code
                    ? 'bg-indigo-600 text-white'
                    : 'text-slate-400 hover:text-slate-200'
                }`}
                title={opt.nativeLabel}
              >
                {opt.label}
              </button>
            ))}
          </div>

          {view !== 'console' && <button
            onClick={() => void refreshAll()}
            className="p-1.5 rounded-md hover:bg-[#1a2235] text-slate-400 hover:text-slate-100"
            title={t('header.rescanRepo')}
          >
            <RefreshCw className="w-3.5 h-3.5" />
          </button>}
        </div>
      </header>

      {/* Auto 実行中常設バー（画面移動後も現在の変更・検証項目・残件・停止操作を表示） */}
      {activeAutoRun && (
        <div
          role="status"
          className="no-print border-b border-emerald-500/35 bg-emerald-950/50 px-4 py-2 flex flex-wrap items-center justify-between gap-3 text-xs shrink-0"
        >
          <div className="flex flex-wrap items-center gap-2.5 min-w-0 flex-1">
            <span className="inline-flex items-center gap-1.5 rounded-md bg-emerald-500/20 border border-emerald-400/40 px-2 py-0.5 font-semibold text-emerald-200 shrink-0">
              <Loader2 className="w-3.5 h-3.5 animate-spin text-emerald-300" />
              {t('home.auto.runningBadge')}
            </span>
            <span className="rounded bg-[#111927] border border-emerald-500/25 px-2 py-0.5 font-medium text-emerald-100 shrink-0">
              {t(`home.auto.phase.${activeAutoRun.current_item?.phase ?? activeAutoRun.phase}`)}
            </span>
            {activeAutoRun.current_item && (
              <span className="font-mono text-slate-100 truncate">
                {activeAutoRun.current_item.rule_id} · {activeAutoRun.current_item.path}
              </span>
            )}
            {activeAutoRun.current_item?.verification && (
              <span className="hidden md:inline text-slate-300 truncate">
                ({activeAutoRun.current_item.verification})
              </span>
            )}
            <span className="text-emerald-200/90 tabular-nums shrink-0">
              {t('home.auto.runningProgress', {
                resolved: activeAutoResolvedCount,
                remaining: activeAutoRun.remaining_count,
              })}
            </span>
          </div>
          <div className="flex items-center gap-2 shrink-0">
            {view !== 'console' && (
              <button
                type="button"
                onClick={() => setView('console')}
                className="rounded-md border border-slate-600/70 bg-[#121a29] px-2.5 py-1 text-xs text-slate-200 hover:bg-[#1a2438]"
              >
                {t('home.auto.backToConsole')}
              </button>
            )}
            <button
              type="button"
              disabled={stoppingAuto || activeAutoRun.stop_requested}
              onClick={() => void handleStopAuto()}
              className="inline-flex items-center gap-1.5 rounded-md border border-rose-400/60 bg-rose-600 hover:bg-rose-500 px-3 py-1 text-xs font-semibold text-white disabled:opacity-60 transition"
            >
              <Square className="w-3 h-3 fill-current" />
              {t(activeAutoRun.stop_requested || stoppingAuto ? 'home.auto.stopping' : 'home.auto.stop')}
            </button>
          </div>
        </div>
      )}

      {/* 2. メイン空間: 左スリムアクティビティレール ＋ 中央キャンバス/ワークベンチ ＋ 右インスペクタ */}
      <div className="studio-print-reset flex-1 min-h-0 flex overflow-hidden">
        {/* 左端アクティビティレール */}
        {view !== 'console' && <aside className="no-print w-16 overflow-y-auto border-r border-[#192030] bg-[#0b0f17] flex flex-col items-center py-2.5 gap-1.5 shrink-0 select-none">
          {NAV_ITEMS.map((item) => {
            const Icon = item.icon;
            const active = view === item.id;
            return (
              <button
                key={item.id}
                onClick={() => setView(item.id)}
                title={t(item.labelKey)}
                className={`w-12 py-2 rounded-xl flex flex-col items-center gap-1 transition relative ${
                  active
                    ? 'bg-indigo-600/20 text-indigo-300 border border-indigo-500/45'
                    : 'text-slate-500 hover:text-slate-200 hover:bg-[#131926] border border-transparent'
                }`}
              >
                <Icon className="w-4 h-4" />
                <span className="text-[9.5px] font-medium leading-none">{t(item.shortKey)}</span>
                {item.id === 'doctor' && doctorReport && doctorReport.summary.critical_failures > 0 && (
                  <span className="absolute top-1 right-1.5 w-2 h-2 rounded-full bg-rose-500" />
                )}
                {item.id === 'console' && blockerCount > 0 && (
                  <span className="absolute top-1 right-1.5 w-2 h-2 rounded-full bg-rose-500" />
                )}
                {item.id === 'review' && hasUnsavedReviewInput && (
                  <span
                    className={`absolute top-1 right-1.5 w-2 h-2 rounded-full ${
                      reviewSummary?.isUnverifiedCheck ? 'bg-amber-400' : 'bg-indigo-400'
                    }`}
                  />
                )}
              </button>
            );
          })}
        </aside>}

        {/* 中央＋右インスペクタ＋下部ドロワー */}
        <div className="studio-print-reset flex-1 min-w-0 flex flex-col overflow-hidden">
          <div className="studio-print-reset flex-1 min-h-0 flex overflow-hidden">
            {/* 中央メインワークスペース */}
            <main className="studio-print-reset flex-1 min-w-0 overflow-hidden">
              {!overview || !graph ? (
                view === 'review' ? (
                  <ReviewWorkspace
                    mode="studio"
                    draft={activeReviewDraft}
                    sessionKey={reviewSessionKey}
                    previewMode={reviewPreviewMode}
                    onDraftChange={updateReviewDraft}
                    onResetDraft={replaceReviewDraft}
                    onPreviewModeChange={setReviewPreviewMode}
                    focusRequest={reviewFocusRequest}
                    onBackToConsole={() => setView('console')}
                  />
                ) : (
                  <div className="h-full flex flex-col items-center justify-center gap-3 text-slate-400 text-xs">
                    {scanError ? <>
                      <div role="alert">{t('home.failed')} {scanError}</div>
                      <button onClick={() => void refreshAll()} className="text-indigo-300">{t('home.recheck')}</button>
                    </> : t('app.analyzingGraph')}
                  </div>
                )
              ) : (
                <>
                  <div className={view === 'console' ? 'h-full' : 'hidden no-print'}>
                    <ConsoleView
                      key={graph.repo_root}
                      active={view === 'console'}
                      overview={overview}
                      error={scanError}
                      loading={loading}
                      enriching={enriching}
                      snapshots={snapshots}
                      rollingBackId={rollingBackId}
                      autoStatus={repoAutoStatus}
                      startingAuto={startingAuto}
                      stoppingAuto={stoppingAuto}
                      acknowledgingAuto={acknowledgingAuto}
                      onStartAuto={handleStartAuto}
                      onStopAuto={handleStopAuto}
                      onAcknowledgeAuto={handleAcknowledgeAuto}
                      reviewSummary={reviewSummary}
                      onOpenReview={openReview}
                      onRefresh={refreshAll}
                      onNavigate={(next, focus) => {
                        const d = graph.diagnostics.find((d) => d.id === focus?.diagnostic_id);
                        setView(next);
                        setFocusKey(focus?.key ?? null);
                        if (next === 'topology') setSelectedNodeId(d?.target_node_id ?? null);
                        if (next === 'context') setFocusContextId(d?.target_node_id ?? null);
                        if (next === 'loops') setFocusWorkflow(d?.target_node_id?.replace(/^wf:/, '') ?? null);
                        if (next === 'spec' && focus?.path) {
                          fileFocusNonce.current += 1;
                          setSpecFocus({ path: focus.path, line: focus.line, nonce: fileFocusNonce.current });
                        }
                        if (next === 'prose' && focus?.path) {
                          fileFocusNonce.current += 1;
                          setProseFocus({ path: focus.path, line: focus.line, nonce: fileFocusNonce.current });
                        }
                      }}
                      onPreview={async (item, fixId, prebuiltPlan) => {
                        const current = generation.current;
                        try {
                          if (prebuiltPlan) {
                            stagePlan(prebuiltPlan);
                            return;
                          }
                          let plan: TransactionPlan;
                          if (item.mcp_selection) {
                            const rawPlan = await api.previewMcp(item.mcp_selection);
                            plan = { ...rawPlan, mcp: item.mcp_selection };
                          } else if (fixId) {
                            plan = await api.quickFix(fixId);
                          } else if (item.rule_id) {
                            plan = await doctorApi.quickFix(item.rule_id);
                          } else {
                            return;
                          }
                          if (current === generation.current) stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onStagePlan={stagePlan}
                      onRollback={handleRollback}
                      onOpenSnapshots={() => {
                        setDrawerTab('snapshots');
                        setDrawerOpen(true);
                      }}
                    />
                  </div>
                  {view === 'review' && (
                    <ReviewWorkspace
                      mode="studio"
                      draft={activeReviewDraft}
                      sessionKey={reviewSessionKey}
                      previewMode={reviewPreviewMode}
                      onDraftChange={updateReviewDraft}
                      onResetDraft={replaceReviewDraft}
                      onPreviewModeChange={setReviewPreviewMode}
                      focusRequest={reviewFocusRequest}
                      onBackToConsole={() => setView('console')}
                    />
                  )}
                  {view === 'doctor' && (
                    <DoctorView
                      graph={graph}
                      initialFocus={focusedItem}
                      onStagePlan={stagePlan}
                      onJumpToView={setView}
                      notify={notify}
                    />
                  )}
                  {view === 'mcp' && (
                    <McpView key={graph.repo_root} graph={graph} onPreview={stagePlan} />
                  )}
                  {view === 'topology' && (
                    <TopologyView
                      graph={graph}
                      selectedNodeId={selectedNodeId}
                      onSelectNode={setSelectedNodeId}
                      onWireNodes={async (src, dst) => {
                        try {
                          const plan = await api.wireNodes(src, dst);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onOpenQuickCreate={() => {
                        setPaletteMode('create');
                        setPaletteOpen(true);
                      }}
                    />
                  )}

                  {view === 'loops' && (
                    <LoopsView
                      graph={graph}
                      templates={templates}
                      initialWorkflowName={focusWorkflow}
                      onSaveWorkflow={async (wf) => {
                        try {
                          const plan = await api.saveWorkflow(wf);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onCompileWorkflow={async (wf, opts) => {
                        try {
                          const plan = await api.compileWorkflow(wf, opts);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onRunWorkflow={async (wf, executeGates) => {
                        setDrawerTab('trace');
                        setDrawerOpen(true);
                        try {
                          const run = await api.runWorkflow(wf, {
                            execute_script_gates: executeGates,
                            task_input: '',
                          });
                          setRuns((prev) => [run, ...prev]);
                          notify('ok', t('toast.workflowDone', { status: run.status }));
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onCreateFromTemplate={async (tpl) => {
                        try {
                          const plan = await api.saveWorkflow(tpl);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                    />
                  )}

                  {view === 'context' && (
                    <ContextWorkbenchView
                      graph={graph}
                      initialSelectedId={focusContextId}
                      onSimulateContext={(path, prompt) => api.simulateContext(path, prompt)}
                      onConsolidateContext={async () => {
                        try {
                          const plan = await api.consolidateContext();
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onPreviewFileEdit={async (relPath, content, title) => {
                        try {
                          const plan = await api.previewFileEdit(relPath, content, title);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onUpdateAgent={async (payload) => {
                        try {
                          const plan = await api.updateAgent(payload);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onOpenCreateSkill={() => {
                        setPaletteMode('create');
                        setPaletteOpen(true);
                      }}
                    />
                  )}

                  {view === 'guardrails' && (
                    <GuardrailsView
                      graph={graph}
                      onSaveGuardrails={async (payload) => {
                        try {
                          const plan = await api.saveGuardrails(payload);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onTestHook={async (payload) => {
                        setDrawerTab('trace');
                        setDrawerOpen(true);
                        const res = await api.testHook(payload);
                        setRuns((prev) => [res.run, ...prev]);
                        return res;
                      }}
                      onCompileSoftRule={async (ruleId) => {
                        try {
                          const plan = await api.compileSoftRule(ruleId);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onOpenCreateHook={() => {
                        setPaletteMode('create');
                        setPaletteOpen(true);
                      }}
                    />
                  )}

                  {view === 'lab' && (
                    <ExecutionLabView
                      graph={graph}
                      aiPreflight={aiPreflight}
                      runs={runs}
                      onQuickFix={async (qfId) => {
                        try {
                          const plan = await api.quickFix(qfId);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onJumpToNode={(nodeId, targetView) => {
                        setView(targetView);
                        if (nodeId) {
                          setSelectedNodeId(nodeId);
                          if (targetView === 'loops' && nodeId.startsWith('wf:')) {
                            setFocusWorkflow(nodeId.slice(3));
                          }
                          if (targetView === 'context') {
                            setFocusContextId(nodeId);
                          }
                        }
                      }}
                      onRunAiTask={async (payload) => {
                        setDrawerTab('trace');
                        setDrawerOpen(true);
                        try {
                          const run = await api.runAiTask(payload);
                          setRuns((prev) => [run, ...prev]);
                          if (run.proposed_plan) {
                            stagePlan(run.proposed_plan);
                          }
                          notify('ok', t('toast.aiDone', { title: run.title }));
                        } catch (e) {
                          notify('err', String(e));
                        }
                      }}
                      onOpenPlanInDiff={stagePlan}
                    />
                  )}

                  {specMounted && (
                    <div className={view === 'spec' ? 'h-full' : 'hidden no-print'}>
                      <SpecStudioView
                        active={view === 'spec'}
                        repoRoot={graph.repo_root}
                        focusTarget={specFocus}
                        onStagePlan={stagePlan}
                        notify={notify}
                      />
                    </div>
                  )}
                  {proseMounted && (
                    <div className={view === 'prose' ? 'h-full' : 'hidden no-print'}>
                      <ProseStudioView
                        active={view === 'prose'}
                        repoRoot={graph.repo_root}
                        focusTarget={proseFocus}
                        onStagePlan={stagePlan}
                        notify={notify}
                      />
                    </div>
                  )}
                </>
              )}
            </main>

            {/* 右インスペクタ（Topology モード時に文脈連動表示） */}
            {graph && view === 'topology' && (
              <NodeInspector
                graph={graph}
                nodeId={selectedNodeId}
                focusLine={focusedItem?.path && graph.contexts.some((c) => c.id === selectedNodeId && c.rel_path === focusedItem.path)
                  ? focusedItem.line : null}
                onClose={() => setSelectedNodeId(null)}
                onPreviewFileEdit={async (relPath, content, title) => {
                  try {
                    const plan = await api.previewFileEdit(relPath, content, title);
                    stagePlan(plan);
                  } catch (e) {
                    notify('err', String(e));
                  }
                }}
                onJumpToView={(targetView, focusId) => {
                  setView(targetView);
                  if (targetView === 'loops' && focusId) setFocusWorkflow(focusId);
                  if (targetView === 'context' && focusId) setFocusContextId(focusId);
                }}
              />
            )}
          </div>

          {/* 3. 下部折りたたみ式 ライブトレース＆Diffドロワー */}
          <DiffDrawer
            open={drawerOpen}
            onToggle={() => setDrawerOpen((v) => !v)}
            activeTab={drawerTab}
            onTabChange={setDrawerTab}
            traceEvents={traceEvents}
            onClearTrace={() => setTraceEvents([])}
            pendingPlan={pendingPlan}
            onDismissPlan={() => setPendingPlan(null)}
            onApplyPlan={handleApplyPlan}
            snapshots={snapshots}
            onRollback={handleRollback}
            applying={applying}
          />
        </div>
      </div>

      {/* Cmd+K コマンド＆クイック作成パレット */}
      <CommandPalette
        open={paletteOpen}
        initialMode={paletteMode}
        onClose={() => setPaletteOpen(false)}
        graph={graph}
        onSelectNode={(nodeId, targetView) => {
          setSelectedNodeId(nodeId);
          if (targetView) {
            setView(targetView);
            if (targetView === 'loops' && nodeId.startsWith('wf:')) {
              setFocusWorkflow(nodeId.slice(3));
            }
            if (targetView === 'context') {
              setFocusContextId(nodeId);
            }
          }
        }}
        onSwitchView={setView}
        onCreateAsset={async (payload: {
          kind: string;
          name: string;
          description: string;
          template_id?: string;
          stage?: HookStage;
          matcher?: string;
        }) => {
          try {
            const plan = await api.createAsset(payload);
            stagePlan(plan);
          } catch (e) {
            notify('err', String(e));
          }
        }}
      />

      {/* リポジトリ切替時のPR診断破棄確認モーダル */}
      {pendingRepoSwitch && (
        <div
          role="dialog"
          aria-modal="true"
          className="no-print fixed inset-0 z-50 bg-black/65 backdrop-blur-[2px] flex items-center justify-center px-4"
          onClick={() => setPendingRepoSwitch(null)}
        >
          <div
            className="w-full max-w-md rounded-xl border border-amber-500/40 bg-[#101521] p-5 shadow-2xl space-y-4"
            onClick={(e) => e.stopPropagation()}
          >
            <div className="flex items-start gap-3">
              <ShieldAlert className="w-5 h-5 text-amber-400 shrink-0 mt-0.5" />
              <div className="space-y-1.5">
                <h2 className="text-sm font-semibold text-slate-100">
                  {t('review.switchConfirm.title')}
                </h2>
                <p className="text-xs leading-relaxed text-slate-300">
                  {t('review.switchConfirm.body')}
                </p>
              </div>
            </div>
            <div className="flex items-center justify-end gap-2 pt-1">
              <button
                type="button"
                onClick={() => setPendingRepoSwitch(null)}
                className="px-3 py-1.5 rounded-lg border border-slate-700 text-xs text-slate-300 hover:bg-[#1a2235]"
              >
                {t('review.switchConfirm.cancel')}
              </button>
              <button
                type="button"
                onClick={() => void confirmRepoSwitch()}
                className="px-3.5 py-1.5 rounded-lg bg-amber-600 hover:bg-amber-500 text-xs font-semibold text-white"
              >
                {t('review.switchConfirm.confirm')}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* トースト通知 */}
      {toast && (
        <div
          className={`no-print fixed bottom-12 right-4 z-50 px-3.5 py-2 rounded-lg border shadow-xl text-xs font-medium ${
            toast.kind === 'ok'
              ? 'bg-emerald-950/95 border-emerald-500/60 text-emerald-200'
              : 'bg-rose-950/95 border-rose-500/60 text-rose-200'
          }`}
        >
          {toast.text}
        </div>
      )}
    </div>
  );
}
