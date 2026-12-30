import { lazy, type ReactNode, Suspense, useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { FolderOpen, Keyboard, Languages, Loader2, PanelBottom, PanelLeft, PanelRight, Plus, RefreshCw, Search, Settings, Square } from 'lucide-react';
import { api, ApiHttpError } from './api';
import { SUPPORTED_LOCALES, useI18n } from './i18n';
import { useL } from './i18n/useL';
import type {
  AiPreflightStatus,
  AutoCandidate,
  AutoStatusResponse,
  ExecutionRun,
  Improvement,
  Overview,
  LoopGraph,
  SnapshotMeta,
  StudioView,
  TraceEvent,
  TransactionPlan,
} from './types';
import { doctorApi } from './doctor/api';
import { currentView, NAV_ITEMS } from './navigation';
import { ConsoleView } from './views/ConsoleView';
import { CreateDialog, type CreatePayload } from './components/CreateDialog';
import { CreatePrDialog } from './components/CreatePrDialog';
import { SettingsModal } from './settings/SettingsModal';
import { type Command, CommandPalette } from './components/CommandPalette';
import { RepoSwitcher, isDesktopHost } from './components/RepoSwitcher';
import { prReviewApi } from './pr-review/api';
import type { PrReviewWorkspaceState } from './pr-review/types';
import { type PlanView, WorkbenchActionsProvider, type WorkbenchActions } from './workbench/actions';
import { BottomPanel, type PanelTab } from './workbench/BottomPanel';
import { KEYS, label, matches } from './workbench/keys';
import { useLayout } from './workbench/layout';
import { openInEditor } from './workbench/open';
import { buildProblems } from './workbench/problems';
import { ShortcutHelp } from './workbench/ShortcutHelp';
import { composerIntent, refactorIntent, selectionSignal } from './workbench/signal';
import { StatusBar } from './workbench/StatusBar';
import { isDirty, useWorkbench, workbench } from './workbench/store';
import { Toasts, useToasts } from './workbench/Toasts';
import { useHarnessTests } from './workbench/useHarnessTests';
import { openSkillLab } from './workbench/useSkillLab';
import type { Problem } from './workbench/types';
import { ErrorBoundary, IconButton, Kbd, Resizer } from './workbench/ui';

// 最初の表示に要らない画面は、開いたときに読み込む
const WorkbenchView = lazy(() => import('./workbench/WorkbenchView'));
const Composer = lazy(() => import('./workbench/Composer'));
const NodeInspector = lazy(() => import('./components/NodeInspector').then((m) => ({ default: m.NodeInspector })));
const McpView = lazy(() => import('./views/McpView').then((m) => ({ default: m.McpView })));
const DoctorView = lazy(() => import('./views/DoctorView').then((m) => ({ default: m.DoctorView })));
const TopologyView = lazy(() => import('./views/TopologyView').then((m) => ({ default: m.TopologyView })));
const LoopsView = lazy(() => import('./views/LoopsView').then((m) => ({ default: m.LoopsView })));
const ContextWorkbenchView = lazy(() => import('./views/ContextWorkbenchView').then((m) => ({ default: m.ContextWorkbenchView })));
const GuardrailsView = lazy(() => import('./views/GuardrailsView').then((m) => ({ default: m.GuardrailsView })));
const ExecutionLabView = lazy(() => import('./views/ExecutionLabView').then((m) => ({ default: m.ExecutionLabView })));
const SpecStudioView = lazy(() => import('./views/SpecStudioView').then((m) => ({ default: m.SpecStudioView })));
const ProseStudioView = lazy(() => import('./views/ProseStudioView').then((m) => ({ default: m.ProseStudioView })));
const PrReviewView = lazy(() => import('./views/PrReviewView').then((m) => ({ default: m.PrReviewView })));

/** 取得が別の世代に追い越されたときに、やり直す回数の上限。 */
const MAX_RETRY = 8;

/**
 * 一度開いた画面を残し、別の画面へ移っても入力途中の内容を失わないようにする。
 * 隠れている間は描き直さない。
 */
function Pane({ active, children }: { active: boolean; children: ReactNode }) {
  const L = useL();
  const [opened, setOpened] = useState(active);
  const last = useRef(children);
  if (active) last.current = children;
  useEffect(() => {
    if (active) setOpened(true);
  }, [active]);
  if (!active && !opened) return null;
  return (
    <div className={active ? 'h-full' : 'hidden no-print'}>
      <ErrorBoundary title={L('この画面を表示できませんでした', 'This view could not be shown')} retry={L('もう一度表示', 'Try again')}>
        <Suspense
          fallback={
            <div className="grid h-full place-items-center">
              <Loader2 className="h-4 w-4 animate-spin text-slate-500" />
            </div>
          }
        >
          {last.current}
        </Suspense>
      </ErrorBoundary>
    </div>
  );
}

/** `Error: ` の接頭辞は読む人に意味がないので外す。 */
const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));

export default function App() {
  const { locale, setLocale, t } = useI18n();
  const L = useL();
  const { toasts, push, dismiss } = useToasts();
  const [overview, setOverview] = useState<Overview | null>(null);
  const graph = overview?.graph ?? null;
  const doctorReport = overview?.doctor;
  const tests = useHarnessTests(graph, locale);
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
  const [activeRepoPath, setActiveRepoPath] = useState<string | null>(null);

  const [view, changeView] = useState<StudioView>(currentView);
  const [layout, patchLayout] = useLayout((saved) => {
    // 画面を指定せずに開いたときは、前回の続きから始める
    const asked = new URLSearchParams(window.location.search).has('view');
    if (!asked && NAV_ITEMS.some((n) => n.id === saved.view)) changeView(saved.view!);
  });
  const chatOpen = view === 'editor' ? layout.chatOpen : layout.chatElsewhere;
  const setChatOpen = useCallback(
    (open: boolean) => patchLayout(view === 'editor' ? { chatOpen: open } : { chatElsewhere: open }),
    [view, patchLayout],
  );
  const setView = useCallback((next: StudioView) => {
    if (next === view) return;
    const url = new URL(window.location.href);
    url.searchParams.set('view', next);
    window.history.pushState(null, '', url);
    changeView(next);
    patchLayout({ view: next });
    setFocusKey(null);
  }, [view, patchLayout]);
  useEffect(() => {
    const back = () => {
      setFocusKey(null);
      changeView(currentView());
    };
    window.addEventListener('popstate', back);
    return () => window.removeEventListener('popstate', back);
  }, []);
  const [selectedNodeId, setSelectedNodeId] = useState<string | null>(null);
  const [focusWorkflow, setFocusWorkflow] = useState<string | null>(null);
  const [focusContextId, setFocusContextId] = useState<string | null>(null);

  const [panelTab, setPanelTab] = useState<PanelTab>('problems');
  const showPanel = useCallback(
    (tab: PanelTab) => {
      setPanelTab(tab);
      patchLayout({ panelOpen: true });
    },
    [patchLayout],
  );
  const [traceEvents, setTraceEvents] = useState<TraceEvent[]>([]);
  const [pendingPlan, setPendingPlan] = useState<TransactionPlan | null>(null);
  const [planView, setPlanView] = useState<PlanView>('files');
  /** 保留中の案のうち、エディタの下書きから作ったファイル */
  const [planDrafts, setPlanDrafts] = useState<string[]>([]);
  const pendingPlanPathsRef = useRef<string[]>([]);
  pendingPlanPathsRef.current = pendingPlan ? pendingPlan.changes.map((c) => c.rel_path) : [];
  const [applying, setApplying] = useState(false);
  // ローカルに適用せず PR として出す対象（Diff ドロワーの「PR を作成」）
  const [prDialog, setPrDialog] = useState<{ plan: TransactionPlan; selectedPaths: string[] } | null>(null);
  const [rollingBackId, setRollingBackId] = useState<string | null>(null);

  // 開いたときの入力。null は閉じている
  const [palette, setPalette] = useState<string | null>(null);
  const [createKind, setCreateKind] = useState<string | null>(null);
  const [helpOpen, setHelpOpen] = useState(false);
  const [searchNonce, setSearchNonce] = useState(0);
  const [connected, setConnected] = useState(true);
  // 新規作成の変更案。適用したらできたファイルを開く
  const openAfterApply = useRef<string | null>(null);
  const [settingsOpen, setSettingsOpen] = useState(false);

  // 現在のリポジトリの PR レビュー診断サマリ（コンソール・ヘッダーバッジ連動用）
  const [prReviewState, setPrReviewState] = useState<PrReviewWorkspaceState | null>(null);

  const openReview = useCallback(() => {
    setView('review');
  }, [setView]);

  const notify = useCallback((kind: 'ok' | 'err', text: string) => push(kind, text), [push]);

  // リポジトリや表示言語の切替後に古い応答で上書きしない（Stage 1 即時表示 → Stage 2 追加診断）。
  const retryTimer = useRef<number | undefined>(undefined);
  const refreshAll = useCallback(async function refresh(attempt: unknown = 0) {
    window.clearTimeout(retryTimer.current);
    const current = ++generation.current;
    const tries = typeof attempt === 'number' ? attempt : 0;
    // 別のウィンドウの走査に追い越されると 409 が返る。待てば取れるので、間を空けてやり直す
    const retry = (e: unknown) => {
      if (!(e instanceof ApiHttpError && e.status === 409) || tries >= MAX_RETRY) return false;
      const wait = 250 * (tries + 1) + Math.random() * 400;
      retryTimer.current = window.setTimeout(() => void refresh(tries + 1), wait);
      return true;
    };
    const expectedRepo = repoRoot.current;
    setLoading(true);
    setEnriching(false);
    setScanError('');
    // フォルダ切替メニュー（現在パス・履歴・サンプル）はスキャン完了を待たず即時取得する
    void api.getProjects().then((projects) => {
      if (current !== generation.current) return;
      setActiveRepoPath(projects.current);
      setSampleRepo(projects.sample_repo);
      setRecentRepos(projects.recent);
    }).catch((e) => notify('err', errorText(e)));
    try {
      const base = await api.getOverviewBase();
      if (current !== generation.current) return;
      if (expectedRepo && base.graph.repo_root !== expectedRepo) return;
      repoRoot.current = base.graph.repo_root;
      setActiveRepoPath(base.graph.repo_root);
      setOverview(base);
      setLoading(false);
      void workbench.open(base.graph.repo_root);

      void prReviewApi.getState().then((st) => {
        if (current === generation.current && repoRoot.current === base.graph.repo_root) {
          setPrReviewState(st);
        }
      }).catch(() => {});

      void api.getSnapshots().then((snaps) => {
        if (current === generation.current && repoRoot.current === base.graph.repo_root) {
          setSnapshots(snaps);
        }
      }).catch((e) => notify('err', errorText(e)));
      void api.getRuns().then((r) => {
        if (current === generation.current && repoRoot.current === base.graph.repo_root) {
          setRuns(r);
        }
      }).catch((e) => notify('err', errorText(e)));
      void api.getAutoStatus().then((status) => {
        if (current === generation.current && repoRoot.current === status.repo_root) {
          setAutoStatus(status);
        }
      }).catch((e) => notify('err', errorText(e)));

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
        if (retry(e)) return;
        notify('err', errorText(e));
      } finally {
        if (current === generation.current) setEnriching(false);
      }
    } catch (e) {
      if (current !== generation.current) return;
      if (retry(e)) return;
      setScanError(errorText(e));
      notify('err', errorText(e));
      setLoading(false);
    }
  }, [notify]);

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
    setActiveRepoPath(root);
    setPrReviewState(null);
    setOverview(null);
    setSnapshots([]);
    setRuns([]);
    setAutoStatus(null);
    setFocusKey(null);
    setSpecFocus(null);
    setProseFocus(null);
    setSelectedNodeId(null);
    setFocusWorkflow(null);
    setFocusContextId(null);
    setPendingPlan(null);
    setPrDialog(null);
    pendingPlanPathsRef.current = [];
    void refreshAll();
  }, [refreshAll]);

  // WebSocket ライブ接続（ファイル監視同期＆リアルタイム実行トレース）
  useEffect(() => {
    const proto = window.location.protocol === 'https:' ? 'wss:' : 'ws:';
    const wsUrl = `${proto}//${window.location.host}/ws`;
    let ws: WebSocket | null = null;
    let refreshTimer: number | undefined;
    let alive = true;
    let dropped = false;
    const connect = () => {
      if (!alive) return;
      ws = new WebSocket(wsUrl);
      ws.onopen = () => {
        setConnected(true);
        // 切れている間の変更は通知されていないので、つながり直したら取り直す
        if (dropped) void refreshAll();
        dropped = false;
      };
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
          } else if (parsed.type === 'settings_changed') {
            // 設定の保存を SettingsProvider へ伝える（別ウィンドウでの変更にも追従する）
            window.dispatchEvent(new CustomEvent('hc:settings-changed', { detail: parsed.payload }));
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
        if (!alive) return;
        dropped = true;
        setConnected(false);
        window.setTimeout(connect, 1500);
      };
    };
    connect();
    return () => {
      alive = false;
      window.clearTimeout(refreshTimer);
      ws?.close();
    };
  }, [onRepoChanged, refreshAll]);

  const toggleChat = useCallback(() => {
    const sel = selectionSignal.get();
    const inChat = !!document.activeElement?.closest('[data-composer]');
    // 開いていて別の場所にいるなら、閉じずに入力欄へ移る
    if (chatOpen && inChat) {
      setChatOpen(false);
      return;
    }
    setChatOpen(true);
    composerIntent.set({ nonce: Date.now(), selection: sel ?? undefined });
  }, [chatOpen, setChatOpen]);

  const showSide = useCallback(
    (side: 'files' | 'search' | 'changes') => {
      setView('editor');
      patchLayout({ side, sideOpen: true });
      if (side === 'search') setSearchNonce((n) => n + 1);
    },
    [setView, patchLayout],
  );

  // AI への依頼が来たら、閉じているパネルを開く
  const intent = composerIntent.use();
  const openChat = useRef(setChatOpen);
  openChat.current = setChatOpen;
  useEffect(() => {
    if (intent) openChat.current(true);
  }, [intent]);

  const viewRef = useRef(view);
  viewRef.current = view;
  const shortcuts = useRef<(e: KeyboardEvent, capture: boolean) => (() => void) | null>(() => null);
  shortcuts.current = (e, capture) => {
    if (!capture) {
      // 書き換え（⌘K）とコメント切り替え（⌘/）は、エディタが使わなかったときだけ受け取る
      if (matches(e, KEYS.palette)) return () => setPalette((v) => (v === null ? '' : null));
      if (matches(e, KEYS.help)) return () => setHelpOpen((v) => !v);
      return null;
    }
    if (matches(e, KEYS.quickOpen)) return () => setPalette((v) => (v === null ? '' : null));
    if (matches(e, KEYS.commands)) return () => setPalette((v) => (v?.startsWith('>') ? null : '>'));
    if (palette !== null || createKind !== null || settingsOpen || helpOpen || prDialog) return null;
    if (matches(e, KEYS.chat)) return toggleChat;
    if (matches(e, KEYS.sidebar) && view === 'editor') return () => patchLayout((l) => ({ sideOpen: !l.sideOpen }));
    if (matches(e, KEYS.panel)) return () => patchLayout((l) => ({ panelOpen: !l.panelOpen }));
    if (matches(e, KEYS.problems)) return () => (layout.panelOpen && panelTab === 'problems' ? patchLayout({ panelOpen: false }) : showPanel('problems'));
    if (matches(e, KEYS.search)) return () => showSide('search');
    if (matches(e, KEYS.explorer)) return () => showSide('files');
    if (matches(e, KEYS.settings)) return () => setSettingsOpen(true);
    if (view === 'editor') {
      const active = workbench.get().active;
      if (matches(e, KEYS.closeTab) && active) return () => workbench.close(active);
      if (matches(e, KEYS.reopenTab)) return () => workbench.reopenClosed();
      if (matches(e, KEYS.prevTab)) return () => workbench.cycle(-1);
      if (matches(e, KEYS.nextTab)) return () => workbench.cycle(1);
    }
    return null;
  };
  useEffect(() => {
    const handle = (capture: boolean) => (e: KeyboardEvent) => {
      if (e.defaultPrevented) return;
      const run = shortcuts.current(e, capture);
      if (!run) return;
      e.preventDefault();
      e.stopPropagation();
      run();
    };
    const first = handle(true);
    const rest = handle(false);
    const onOpenSettings = () => setSettingsOpen(true);
    // デスクトップ版の ⌘W はネイティブメニューが受けて送ってくる
    const onCloseTab = (e: Event) => {
      const active = workbench.get().active;
      if (!active || viewRef.current !== 'editor') return;
      e.preventDefault();
      workbench.close(active);
    };
    const onExit = () => workbench.flushOnExit();
    window.addEventListener('keydown', first, true);
    window.addEventListener('keydown', rest);
    window.addEventListener('hc:open-settings', onOpenSettings);
    window.addEventListener('hc:close-tab', onCloseTab);
    window.addEventListener('pagehide', onExit);
    return () => {
      window.removeEventListener('keydown', first, true);
      window.removeEventListener('keydown', rest);
      window.removeEventListener('hc:open-settings', onOpenSettings);
      window.removeEventListener('hc:close-tab', onCloseTab);
      window.removeEventListener('pagehide', onExit);
    };
  }, []);

  useEffect(() => {
    const show = () => setView('editor');
    const lab = () => showPanel('skills');
    window.addEventListener('hc:show-skill-lab', lab);
    window.addEventListener('hc:show-editor', show);
    return () => {
      window.removeEventListener('hc:show-skill-lab', lab);
      window.removeEventListener('hc:show-editor', show);
    };
  }, [setView]);

  const stagePlan = useCallback((plan: TransactionPlan, view: PlanView = 'files') => {
    setPendingPlan(plan);
    setPlanView(view);
    const { docs } = workbench.get();
    setPlanDrafts(plan.changes.filter((c) => isDirty(docs[c.rel_path]) && docs[c.rel_path].content === c.new_content).map((c) => c.rel_path));
    showPanel('changes');
  }, [showPanel]);

  const handleRollback = async (snapshotId: string) => {
    const expectedRepo = repoRoot.current;
    setRollingBackId(snapshotId);
    try {
      const res = await api.rollbackSnapshot(snapshotId);
      if (repoRoot.current !== expectedRepo) return;
      await refreshAll();
      notify('ok', L(`${res.restored_files.length} 件のファイルを元に戻しました`, `Restored ${res.restored_files.length} file${res.restored_files.length === 1 ? '' : 's'}`));
    } catch (e) {
      notify('err', errorText(e));
    } finally {
      setRollingBackId((cur) => (cur === snapshotId ? null : cur));
    }
  };
  const rollbackRef = useRef(handleRollback);
  rollbackRef.current = handleRollback;

  const applyPlan = useCallback(
    async (plan: TransactionPlan, selectedPaths: string[]): Promise<boolean> => {
      const expectedRepo = repoRoot.current;
      setApplying(true);
      try {
        const res = await api.applyTransaction(plan, selectedPaths);
        if (repoRoot.current !== expectedRepo) return true;
        workbench.applied(plan, selectedPaths);
        // 適用したのが保留中の案そのものなら片付ける。別の案なら残しておく
        setPendingPlan((cur) => (cur?.id === plan.id ? null : cur));
        if (pendingPlanPathsRef.current.length && plan.changes.some((c) => pendingPlanPathsRef.current.includes(c.rel_path))) {
          pendingPlanPathsRef.current = [];
        }
        if (openAfterApply.current === plan.id) {
          const made = plan.changes.find((c) => c.operation === 'create' && /\.(md|mdc)$/.test(c.rel_path)) ?? plan.changes[0];
          openAfterApply.current = null;
          patchLayout({ panelOpen: false });
          if (made) openInEditor(made.rel_path);
        }
        push(
          'ok',
          selectedPaths.length === 1
            ? L(`${selectedPaths[0]} に書き込みました`, `Applied to ${selectedPaths[0]}`)
            : L(`${selectedPaths.length} 件のファイルに書き込みました`, `Applied to ${selectedPaths.length} files`),
          { label: L('元に戻す', 'Undo'), run: () => void rollbackRef.current(res.snapshot.id) },
        );
        void refreshAll();
        return true;
      } catch (e) {
        notify('err', errorText(e));
        return false;
      } finally {
        setApplying(false);
      }
    },
    [L, notify, patchLayout, push, refreshAll],
  );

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
      notify('err', errorText(e));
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
      notify('err', errorText(e));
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
      notify('err', errorText(e));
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
      notify('err', errorText(e));
    }
  };

  const handleOpenRepoDialog = async () => {
    await performOpenRepoDialog();
  };

  const handleOpenPath = async (path: string) => {
    if (path === repoRoot.current) return;
    await performOpenPath(path);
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

  const currentItems = overview?.items.filter((item) => !item.sample) ?? [];
  const blockerCount = currentItems.filter((item) => item.priority === 'critical').length;
  const repoAutoStatus =
    autoStatus && graph && autoStatus.repo_root === graph.repo_root ? autoStatus : null;
  const activeAutoRun = repoAutoStatus?.active_run ?? null;
  const problems = useMemo(() => buildProblems(overview, t, locale), [overview, t, locale]);
  const dirtyCount = useWorkbench((s) => Object.values(s.docs).filter(isDirty).length);
  const hasActiveFile = useWorkbench((s) => !!s.active);
  const aiAvailable = aiPreflight?.available ?? true;

  const previewItem = async (item: Improvement, fixId?: string, prebuiltPlan?: TransactionPlan) => {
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
      notify('err', errorText(e));
    }
  };

  const openProblem = (p: Problem) => {
    const listing = workbench.get().listing;
    const exists = listing?.files.some((f) => f.path === p.path) || listing?.others.includes(p.path);
    if (p.path && exists) openInEditor(p.path, p.line);
    else if (p.fixable) quickFix(p);
    else setView('doctor');
  };
  const quickFix = (p: Problem) => {
    const item = overview?.items.find((i) => i.key === p.key);
    if (!item) return;
    const d = graph?.diagnostics.find((x) => x.id === item.diagnostic_id);
    const auto = overview?.auto_preview.candidates.find((c) => c.item_key === item.key);
    void previewItem(item, d?.quick_fix_id ?? undefined, auto?.plan);
  };

  // エディタ側の部品へ渡す操作。中身は毎回最新のものを呼び、参照は変えない
  const latest = useRef({ quickFix, stagePlan, applyPlan });
  latest.current = { quickFix, stagePlan, applyPlan };
  const actions = useMemo<WorkbenchActions>(
    () => ({
      apply: (plan, paths) => latest.current.applyPlan(plan, paths),
      stage: (plan, view, open) => {
        if (open) openAfterApply.current = plan.id;
        latest.current.stagePlan(plan, view);
      },
      createPr: (plan, selectedPaths) => setPrDialog({ plan, selectedPaths }),
      openCreate: (kind) => setCreateKind(kind ?? 'skill'),
      quickFix: (p) => latest.current.quickFix(p),
      notify,
      applying,
      aiAvailable,
    }),
    [applying, aiAvailable, notify],
  );

  const createAsset = async (payload: CreatePayload): Promise<boolean> => {
    try {
      const plan = await api.createAsset(payload);
      openAfterApply.current = plan.id;
      stagePlan(plan);
      return true;
    } catch (e) {
      notify('err', errorText(e));
      return false;
    }
  };

  const commands: Command[] = [
    ...NAV_ITEMS.map(({ id, icon: Icon, labelKey, shortKey }) => ({
      id: `view-${id}`,
      title: L(`${t(shortKey)} を開く`, `Open ${t(shortKey)}`),
      keywords: `${t(labelKey)} ${id} view 画面`,
      icon: <Icon className="h-3.5 w-3.5 text-slate-400" />,
      run: () => setView(id),
    })),
    ...(
      [
        ['skill', 'スキル', 'skill'],
        ['context', 'ルール', 'rule'],
        ['agent', 'サブエージェント', 'subagent'],
        ['command', 'コマンド', 'command'],
        ['hook', 'フック', 'hook'],
        ['mcp', 'MCP サーバー', 'MCP server'],
        ['workflow', 'ループ', 'loop'],
      ] as const
    ).map(([kind, ja, en]) => ({
      id: `create-${kind}`,
      title: L(`新しい${ja}を作る`, `Create a ${en}`),
      keywords: 'new create add 追加 作成',
      icon: <Plus className="h-3.5 w-3.5 text-slate-400" />,
      run: () => setCreateKind(kind),
    })),
    ...(graph?.workflows ?? []).map((w) => ({
      id: `loop-${w.id}`,
      title: L(`ループ「${w.name}」を開く`, `Open loop “${w.name}”`),
      run: () => {
        setFocusWorkflow(w.name);
        setView('loops');
      },
    })),
    { id: 'chat', title: L('AI パネルを開く・閉じる', 'Toggle AI panel'), key: KEYS.chat, run: toggleChat },
    {
      id: 'new-chat',
      title: L('AI と新しい会話を始める', 'Start a new AI chat'),
      run: () => {
        workbench.newThread();
        composerIntent.set({ nonce: Date.now() });
      },
    },
    ...(view === 'editor' && hasActiveFile
      ? [
          {
            id: 'refactor',
            title: L('リファクタリング', 'Refactor'),
            keywords: 'extract move rename skill rule hook 切り出し 移動 名前 スキル ルール',
            key: KEYS.refactor,
            run: () => refactorIntent.set(Date.now()),
          },
        ]
      : []),
    { id: 'search', title: L('ハーネス全体を検索', 'Search the harness'), key: KEYS.search, run: () => showSide('search') },
    { id: 'problems', title: L('問題の一覧を開く', 'Show problems'), key: KEYS.problems, run: () => showPanel('problems') },
    { id: 'tests', title: L('ハーネステストを開く', 'Show harness tests'), keywords: 'unit test hook テスト フック', run: () => showPanel('tests') },
    {
      id: 'run-tests',
      title: L('ハーネステストをすべて実行', 'Run all harness tests'),
      keywords: 'unit test hook テスト フック',
      run: () => {
        showPanel('tests');
        tests.run();
      },
    },
    { id: 'skill-lab', title: L('Skill の選択を試す', 'Try skill triggers'), keywords: 'skill trigger lab description スキル 依頼文 評価 precision recall', run: () => openSkillLab() },
    { id: 'history', title: L('適用の履歴を開く', 'Show history'), keywords: 'snapshot undo restore 元に戻す スナップショット', run: () => showPanel('snapshots') },
    { id: 'trace', title: L('実行ログを開く', 'Show trace'), run: () => showPanel('trace') },
    ...(dirtyCount ? [{ id: 'changes', title: L('未適用の変更を開く', 'Show unapplied changes'), run: () => showSide('changes') }] : []),
    { id: 'sidebar', title: L('サイドバーを開く・閉じる', 'Toggle sidebar'), key: KEYS.sidebar, run: () => patchLayout((l) => ({ sideOpen: !l.sideOpen })) },
    { id: 'panel', title: L('下のパネルを開く・閉じる', 'Toggle bottom panel'), key: KEYS.panel, run: () => patchLayout((l) => ({ panelOpen: !l.panelOpen })) },
    { id: 'rescan', title: L('リポジトリを調べ直す', 'Rescan repository'), keywords: 'refresh reload 更新', icon: <RefreshCw className="h-3.5 w-3.5 text-slate-400" />, run: () => void refreshAll() },
    { id: 'folder', title: L('別のフォルダを開く', 'Open another folder'), keywords: 'repository repo リポジトリ', icon: <FolderOpen className="h-3.5 w-3.5 text-slate-400" />, run: () => void handleOpenRepoDialog() },
    ...SUPPORTED_LOCALES.filter((o) => o.code !== locale).map((o) => ({
      id: `lang-${o.code}`,
      title: L(`表示言語を ${o.nativeLabel} に変える`, `Switch language to ${o.nativeLabel}`),
      keywords: 'language 言語',
      icon: <Languages className="h-3.5 w-3.5 text-slate-400" />,
      run: () => setLocale(o.code),
    })),
    { id: 'settings', title: L('設定を開く', 'Open settings'), key: KEYS.settings, icon: <Settings className="h-3.5 w-3.5 text-slate-400" />, run: () => setSettingsOpen(true) },
    { id: 'help', title: L('キーボードショートカットを見る', 'Keyboard shortcuts'), key: KEYS.help, icon: <Keyboard className="h-3.5 w-3.5 text-slate-400" />, run: () => setHelpOpen(true) },
  ];

  const activeAutoResolvedCount =
    activeAutoRun?.items.filter((it) => it.status === 'resolved').length ?? 0;

  return (
    <WorkbenchActionsProvider value={actions}>
    <div className="studio-print-reset flex h-screen w-screen flex-col overflow-hidden bg-base text-[#e6eaf2]">
      <header className="no-print grid h-10 shrink-0 select-none grid-cols-[1fr_minmax(0,440px)_1fr] items-center gap-3 border-b border-line bg-panel px-2">
        <div className="flex min-w-0 items-center gap-2">
          <img src="/app-icon.png" alt="CC Harness Studio" title="CC Harness Studio" className="ml-3 h-5 w-5 rounded" />
          <RepoSwitcher
            repoName={
              graph?.repo_name ??
              (activeRepoPath
                ? activeRepoPath.split(/[\\/]/).filter(Boolean).pop() ?? activeRepoPath
                : null)
            }
            repoRoot={graph?.repo_root ?? activeRepoPath}
            recent={recentRepos}
            sampleRepo={sampleRepo}
            onPickFolder={() => void handleOpenRepoDialog()}
            onOpenPath={(p) => void handleOpenPath(p)}
          />
        </div>
        <button
          type="button"
          onClick={() => setPalette('')}
          className="flex h-7 w-full items-center gap-2 rounded-md border border-line-strong bg-raise px-2.5 text-xs text-slate-400 hover:bg-hover hover:text-slate-200"
        >
          <Search className="h-3.5 w-3.5 shrink-0" />
          <span className="min-w-0 flex-1 truncate text-left">{L('ファイルやコマンドを探す', 'Search files and commands')}</span>
          <Kbd>{label(KEYS.quickOpen)}</Kbd>
        </button>
        <div className="flex items-center justify-end gap-0.5">
          <IconButton title={L('新しく作る', 'Create')} onClick={() => setCreateKind('skill')}>
            <Plus className="h-4 w-4" />
          </IconButton>
          <IconButton title={t('header.rescanRepo')} onClick={() => void refreshAll()}>
            <RefreshCw className={`h-3.5 w-3.5 ${loading ? 'animate-spin' : ''}`} />
          </IconButton>
          <span className="mx-1 h-4 w-px bg-line-strong" />
          {view === 'editor' && (
            <IconButton title={`${L('サイドバー', 'Sidebar')} (${label(KEYS.sidebar)})`} active={layout.sideOpen} onClick={() => patchLayout({ sideOpen: !layout.sideOpen })}>
              <PanelLeft className="h-4 w-4" />
            </IconButton>
          )}
          <IconButton title={`${L('下のパネル', 'Bottom panel')} (${label(KEYS.panel)})`} active={layout.panelOpen} onClick={() => patchLayout({ panelOpen: !layout.panelOpen })}>
            <PanelBottom className="h-4 w-4" />
          </IconButton>
          <IconButton title={`${L('AI パネル', 'AI panel')} (${label(KEYS.chat)})`} active={chatOpen} onClick={() => setChatOpen(!chatOpen)}>
            <PanelRight className="h-4 w-4" />
          </IconButton>
          <IconButton title={`${L('設定', 'Settings')} (${label(KEYS.settings)})`} onClick={() => setSettingsOpen(true)}>
            <Settings className="h-3.5 w-3.5" />
          </IconButton>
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

      {/* 左の画面切り替え、中央の作業領域、右の AI パネル */}
      <div className="studio-print-reset flex min-h-0 flex-1 overflow-hidden">
        <nav aria-label={L('画面', 'Views')} className="no-print flex w-14 shrink-0 select-none flex-col items-center gap-0.5 overflow-y-auto border-r border-line bg-panel py-1.5 [scrollbar-width:none]">
          {NAV_ITEMS.map((item, i) => {
            const Icon = item.icon;
            const on = view === item.id;
            const dot =
              item.id === 'doctor' && doctorReport && doctorReport.summary.critical_failures > 0
                ? 'bg-rose-500'
                : item.id === 'console' && blockerCount > 0
                  ? 'bg-rose-500'
                  : item.id === 'editor' && dirtyCount > 0
                    ? 'bg-indigo-400'
                    : item.id === 'review' && prReviewState && prReviewState.summary.recurrence_alert_count > 0
                      ? 'bg-rose-500'
                      : item.id === 'review' && prReviewState && prReviewState.summary.open_count > 0
                        ? 'bg-indigo-400'
                        : null;
            return (
              <div key={item.id} className="w-full px-1">
                {i > 1 && NAV_ITEMS[i - 1].group !== item.group && <div className="mx-2.5 my-1 h-px bg-line-strong" />}
                <button
                  type="button"
                  aria-current={on ? 'page' : undefined}
                  onClick={() => setView(item.id)}
                  title={t(item.labelKey)}
                  className={`relative flex w-full flex-col items-center gap-1 rounded-md py-1.5 transition-colors ${
                    on ? 'bg-hover text-slate-50' : 'text-slate-400 hover:bg-hover/60 hover:text-slate-100'
                  }`}
                >
                  <Icon className={`h-4 w-4 ${on ? 'text-indigo-300' : ''}`} />
                  <span className="text-[10px] leading-none">{t(item.shortKey)}</span>
                  {dot && <span className={`absolute right-2 top-1 h-1.5 w-1.5 rounded-full ${dot}`} />}
                </button>
              </div>
            );
          })}
        </nav>

        <div className="studio-print-reset flex min-w-0 flex-1 flex-col overflow-hidden">
          <div className="studio-print-reset flex min-h-0 flex-1 overflow-hidden">
            {/* 中央メインワークスペース */}
            <main className="studio-print-reset flex-1 min-w-0 overflow-hidden">
              {!overview || !graph ? (
                <div className="h-full flex flex-col items-center justify-center gap-3 text-slate-400 text-xs">
                  {scanError ? <>
                    <div role="alert">{t('home.failed')} {scanError}</div>
                    <button onClick={() => void refreshAll()} className="text-indigo-300">{t('home.recheck')}</button>
                  </> : t('app.analyzingGraph')}
                </div>
              ) : (
                <>
                  <Pane key={`console:${graph.repo_root}`} active={view === 'console'}>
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
                      prReviewState={prReviewState}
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
                      onPreview={previewItem}
                      onStagePlan={stagePlan}
                      onRollback={handleRollback}
                      onOpenSnapshots={() => {
                        showPanel('snapshots');
                      }}
                    />
                  </Pane>
                  <Pane key={`editor:${graph.repo_root}`} active={view === 'editor'}>
                    <WorkbenchView
                      visible={view === 'editor'}
                      side={layout.side}
                      onSide={(side) => patchLayout({ side })}
                      sideOpen={layout.sideOpen}
                      sideWidth={layout.sideWidth}
                      onSideWidth={(sideWidth) => patchLayout({ sideWidth })}
                      searchNonce={searchNonce}
                      problems={problems}
                    />
                  </Pane>
                  <Pane key={`review:${graph.repo_root}`} active={view === 'review'}>
                    <PrReviewView
                      graph={graph}
                      onStagePlan={stagePlan}
                      onJumpToView={setView}
                      onStateUpdated={setPrReviewState}
                      notify={notify}
                    />
                  </Pane>
                  <Pane key={`doctor:${graph.repo_root}`} active={view === 'doctor'}>
                    <DoctorView
                      graph={graph}
                      initialFocus={focusedItem}
                      onStagePlan={stagePlan}
                      onJumpToView={setView}
                      notify={notify}
                    />
                  </Pane>
                  <Pane key={`mcp:${graph.repo_root}`} active={view === 'mcp'}>
                    <McpView graph={graph} onPreview={stagePlan} />
                  </Pane>
                  <Pane key={`topology:${graph.repo_root}`} active={view === 'topology'}>
                    <TopologyView
                      graph={graph}
                      selectedNodeId={selectedNodeId}
                      onSelectNode={setSelectedNodeId}
                      onWireNodes={async (src, dst) => {
                        try {
                          const plan = await api.wireNodes(src, dst);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onOpenQuickCreate={() => {
                        setCreateKind('skill');
                      }}
                    />
                  </Pane>

                  <Pane key={`loops:${graph.repo_root}`} active={view === 'loops'}>
                    <LoopsView
                      graph={graph}
                      templates={templates}
                      initialWorkflowName={focusWorkflow}
                      onSaveWorkflow={async (wf) => {
                        try {
                          const plan = await api.saveWorkflow(wf);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onCompileWorkflow={async (wf, opts) => {
                        try {
                          const plan = await api.compileWorkflow(wf, opts);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onRunWorkflow={async (wf, executeGates) => {
                        showPanel('trace');
                        try {
                          const run = await api.runWorkflow(wf, {
                            execute_script_gates: executeGates,
                            task_input: '',
                          });
                          setRuns((prev) => [run, ...prev]);
                          notify('ok', t('toast.workflowDone', { status: run.status }));
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onCreateFromTemplate={async (tpl) => {
                        try {
                          const plan = await api.saveWorkflow(tpl);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                    />
                  </Pane>

                  <Pane key={`context:${graph.repo_root}`} active={view === 'context'}>
                    <ContextWorkbenchView
                      graph={graph}
                      initialSelectedId={focusContextId}
                      onSimulateContext={(path, prompt) => api.simulateContext(path, prompt)}
                      onConsolidateContext={async () => {
                        try {
                          const plan = await api.consolidateContext();
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onPreviewFileEdit={async (relPath, content, title) => {
                        try {
                          const plan = await api.previewFileEdit(relPath, content, title);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onUpdateAgent={async (payload) => {
                        try {
                          const plan = await api.updateAgent(payload);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onOpenCreateSkill={() => {
                        setCreateKind('skill');
                      }}
                    />
                  </Pane>

                  <Pane key={`guardrails:${graph.repo_root}`} active={view === 'guardrails'}>
                    <GuardrailsView
                      graph={graph}
                      onSaveGuardrails={async (payload) => {
                        try {
                          const plan = await api.saveGuardrails(payload);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onTestHook={async (payload) => {
                        showPanel('trace');
                        const res = await api.testHook(payload);
                        setRuns((prev) => [res.run, ...prev]);
                        return res;
                      }}
                      onSaveTest={async (payload) => {
                        try {
                          stagePlan(await api.planHarnessTest({ repo_root: graph.repo_root, ...payload }));
                          return true;
                        } catch (e) {
                          notify('err', errorText(e));
                          return false;
                        }
                      }}
                      onCompileSoftRule={async (ruleId) => {
                        try {
                          const plan = await api.compileSoftRule(ruleId);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onOpenCreateHook={() => {
                        setCreateKind('hook');
                      }}
                    />
                  </Pane>

                  <Pane key={`lab:${graph.repo_root}`} active={view === 'lab'}>
                    <ExecutionLabView
                      graph={graph}
                      aiPreflight={aiPreflight}
                      runs={runs}
                      onQuickFix={async (qfId) => {
                        try {
                          const plan = await api.quickFix(qfId);
                          stagePlan(plan);
                        } catch (e) {
                          notify('err', errorText(e));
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
                        showPanel('trace');
                        try {
                          const run = await api.runAiTask(payload);
                          setRuns((prev) => [run, ...prev]);
                          if (run.proposed_plan) {
                            stagePlan(run.proposed_plan);
                          }
                          notify('ok', t('toast.aiDone', { title: run.title }));
                        } catch (e) {
                          notify('err', errorText(e));
                        }
                      }}
                      onOpenPlanInDiff={stagePlan}
                    />
                  </Pane>

                  <Pane key={`spec:${graph.repo_root}`} active={view === 'spec'}>
                      <SpecStudioView
                        active={view === 'spec'}
                        repoRoot={graph.repo_root}
                        focusTarget={specFocus}
                        onStagePlan={stagePlan}
                        notify={notify}
                      />
                  </Pane>
                  <Pane key={`prose:${graph.repo_root}`} active={view === 'prose'}>
                      <ProseStudioView
                        active={view === 'prose'}
                        repoRoot={graph.repo_root}
                        focusTarget={proseFocus}
                        onStagePlan={stagePlan}
                        notify={notify}
                      />
                  </Pane>
                </>
              )}
            </main>

            {/* 右インスペクタ（Topology モード時に文脈連動表示） */}
            {graph && view === 'topology' && (
              <Suspense fallback={null}>
              <NodeInspector
                graph={graph}
                nodeId={selectedNodeId}
                focusLine={focusedItem?.path && graph.contexts.some((c) => c.id === selectedNodeId && c.rel_path === focusedItem.path)
                  ? focusedItem.line : null}
                onClose={() => setSelectedNodeId(null)}
                onJumpToView={(targetView, focusId) => {
                  setView(targetView);
                  if (targetView === 'loops' && focusId) setFocusWorkflow(focusId);
                  if (targetView === 'context' && focusId) setFocusContextId(focusId);
                }}
              />
              </Suspense>
            )}
          </div>

          {layout.panelOpen && (
            <BottomPanel
              tab={panelTab}
              onTab={setPanelTab}
              onClose={() => patchLayout({ panelOpen: false })}
              height={layout.panelHeight}
              onHeight={(panelHeight) => patchLayout({ panelHeight })}
              problems={problems}
              scanning={loading || enriching}
              onOpenProblem={openProblem}
              tests={tests}
              plan={pendingPlan}
              planView={planView}
              planDrafts={planDrafts}
              onDismissPlan={() => {
                setPendingPlan(null);
                patchLayout({ panelOpen: false });
              }}
              onApplyPlan={(plan, paths) => {
                void applyPlan(plan, paths).then((ok) => ok && patchLayout({ panelOpen: false }));
              }}
              onCreatePr={(plan, selectedPaths) => setPrDialog({ plan, selectedPaths })}
              applying={applying}
              trace={traceEvents}
              onClearTrace={() => setTraceEvents([])}
              snapshots={snapshots}
              rollingBackId={rollingBackId}
              onRollback={(id) => void handleRollback(id)}
            />
          )}
        </div>

        {chatOpen && (
          <>
            <Resizer side="right" value={layout.chatWidth} min={300} max={640} initial={372} onChange={(chatWidth) => patchLayout({ chatWidth })} label={L('AI パネルの幅', 'AI panel width')} />
            <aside className="no-print shrink-0" style={{ width: layout.chatWidth }}>
              <ErrorBoundary title={L('AI パネルを表示できませんでした', 'The AI panel could not be shown')} retry={L('もう一度表示', 'Try again')}>
                <Suspense fallback={null}>
                  <Composer
                    onClose={() => setChatOpen(false)}
                    onOpenSettings={() => setSettingsOpen(true)}
                    onShowEditor={() => setView('editor')}
                    problems={problems}
                  />
                </Suspense>
              </ErrorBoundary>
            </aside>
          </>
        )}
      </div>

      <StatusBar
        graph={graph}
        problems={problems}
        busy={loading || enriching}
        connected={connected}
        inEditor={view === 'editor'}
        aiAvailable={aiAvailable}
        score={doctorReport?.summary.score}
        onProblems={() => (layout.panelOpen && panelTab === 'problems' ? patchLayout({ panelOpen: false }) : showPanel('problems'))}
        onChanges={() => showSide('changes')}
        onContext={() => setView('context')}
        onDoctor={() => setView('doctor')}
        onChat={() => setChatOpen(!chatOpen)}
        onPanel={() => patchLayout({ panelOpen: !layout.panelOpen })}
      />

      {prDialog && (
        <CreatePrDialog
          plan={prDialog.plan}
          selectedPaths={prDialog.selectedPaths}
          onClose={() => setPrDialog(null)}
          onCreated={() => {
            // PR に出した変更案はローカルに適用しないので、保留中の Diff から外す
            setPendingPlan((cur) => (cur?.id === prDialog.plan.id ? null : cur));
          }}
          notify={notify}
        />
      )}

      {settingsOpen && <SettingsModal onClose={() => setSettingsOpen(false)} />}

      {palette !== null && (
        <CommandPalette
          // ⌘⇧P と ⌘P の切り替えでは、入力を最初からにする
          key={palette}
          initial={palette}
          commands={commands}
          problems={problems}
          onOpenFile={openInEditor}
          onOpenProblem={openProblem}
          onClose={() => setPalette(null)}
        />
      )}
      {createKind !== null && <CreateDialog initialKind={createKind} onClose={() => setCreateKind(null)} onCreate={createAsset} />}
      {helpOpen && <ShortcutHelp onClose={() => setHelpOpen(false)} />}
      <Toasts toasts={toasts} onDismiss={dismiss} />
    </div>
    </WorkbenchActionsProvider>
  );
}
