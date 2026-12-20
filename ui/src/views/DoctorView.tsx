import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertOctagon,
  ArrowUpRight,
  BookOpen,
  BookmarkCheck,
  Check,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  ClipboardCopy,
  Copy,
  ExternalLink,
  EyeOff,
  FileCode2,
  FileDiff,
  HelpCircle,
  Info,
  Lightbulb,
  Loader2,
  Lock,
  Maximize2,
  Minimize2,
  MinusCircle,
  RefreshCw,
  RotateCcw,
  Save,
  Search,
  Share2,
  SlidersHorizontal,
  Sparkles,
  Stethoscope,
  Wand2,
  Wrench,
  X,
  XCircle,
} from 'lucide-react';
import { api } from '../api';
import { useI18n } from '../i18n';
import { copyText } from '../clipboard';
import type { HarnessGraph, Improvement, StudioView, TransactionPlan } from '../types';
import { doctorApi } from '../doctor/api';
import { DoctorCodeEditor, type DoctorLineMarker } from '../doctor/DoctorCodeEditor';
import { DoctorExportModal } from '../doctor/DoctorExportModal';
import type {
  DoctorAiFixResult,
  DoctorCategoryId,
  DoctorDiagnoseRequest,
  DoctorEvidence,
  DoctorEvidenceFile,
  DoctorReport,
  DoctorRuleExplanation,
  DoctorRuleItem,
  DoctorSeverity,
} from '../doctor/types';

interface DoctorViewProps {
  initialFocus?: Improvement | null;
  graph: HarnessGraph;
  onStagePlan: (plan: TransactionPlan) => void;
  onJumpToView: (view: StudioView) => void;
  onReportUpdated?: (report: DoctorReport) => void;
  notify: (kind: 'ok' | 'err', text: string) => void;
}

type StatusFilter = 'issues' | 'fail' | 'unknown' | 'pass' | 'na' | 'all' | 'new' | 'resolved';

function ScoreRing({
  score,
  size = 56,
  stroke = 5,
}: {
  score: number | null;
  size?: number;
  stroke?: number;
}) {
  const r = (size - stroke) / 2;
  const circ = 2 * Math.PI * r;
  const pct = score ?? 0;
  const offset = circ - (pct / 100) * circ;
  const strokeColor =
    score === null
      ? '#475569'
      : score >= 85
      ? '#34d399'
      : score >= 60
      ? '#38bdf8'
      : score >= 40
      ? '#fbbf24'
      : '#fb7185';
  const textColor =
    score === null
      ? 'text-slate-400'
      : score >= 85
      ? 'text-emerald-300'
      : score >= 60
      ? 'text-sky-300'
      : score >= 40
      ? 'text-amber-300'
      : 'text-rose-300';

  return (
    <div className="relative flex items-center justify-center shrink-0" style={{ width: size, height: size }}>
      <svg width={size} height={size} className="-rotate-90">
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke="#1a2234"
          strokeWidth={stroke}
        />
        <circle
          cx={size / 2}
          cy={size / 2}
          r={r}
          fill="none"
          stroke={strokeColor}
          strokeWidth={stroke}
          strokeLinecap="round"
          strokeDasharray={circ}
          strokeDashoffset={score === null ? circ : offset}
          className="transition-all duration-500 ease-out"
        />
      </svg>
      <span className={`absolute font-mono text-sm font-bold tabular-nums ${textColor}`}>
        {score === null ? '—' : `${score}`}
      </span>
    </div>
  );
}

const STUDIO_VIEW_LABELS: Record<string, { en: string; ja: string }> = {
  context: { en: 'Context Workbench', ja: 'Context Workbench' },
  guardrails: { en: 'Guardrails Pipeline', ja: 'Guardrails Pipeline' },
  mcp: { en: 'MCP Sync', ja: 'MCP Sync' },
  loops: { en: 'Loops Studio', ja: 'Loops Studio' },
  prose: { en: 'Prose Studio', ja: 'Prose Studio' },
  spec: { en: 'Spec Studio', ja: 'Spec Studio' },
  lab: { en: 'Execution Lab', ja: 'Execution Lab' },
};

export function DoctorView({
  initialFocus,
  graph,
  onStagePlan,
  onJumpToView,
  onReportUpdated,
  notify,
}: DoctorViewProps) {
  const { locale } = useI18n();
  const tr = useCallback((en: string, ja: string) => (locale === 'ja' ? ja : en), [locale]);

  const [report, setReport] = useState<DoctorReport | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');

  // 診断パラメータ
  const [selectedCategory, setSelectedCategory] = useState<DoctorCategoryId | null>(null);
  const [activeScopes, setActiveScopes] = useState<DoctorCategoryId[]>([]);
  const [scopeMenuOpen, setScopeMenuOpen] = useState(false);
  const [skippedIds, setSkippedIds] = useState<string[]>([]);
  const [useBaseline, setUseBaseline] = useState(true);

  // リストフィルタ
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('issues');
  const [severityFilter, setSeverityFilter] = useState<DoctorSeverity | 'all'>('all');
  const [query, setQuery] = useState('');

  // 選択中のルールと詳細解説
  const [selectedRuleId, setSelectedRuleId] = useState<string | null>(initialFocus?.rule_id ?? null);
  const [explainOpen, setExplainOpen] = useState(false);
  const [explanation, setExplanation] = useState<DoctorRuleExplanation | null>(null);
  const [explainLoading, setExplainLoading] = useState(false);

  // 埋め込み証拠ファイルエディタ
  const [activeEvidence, setActiveEvidence] = useState<DoctorEvidence | null>(null);
  const [fileView, setFileView] = useState<DoctorEvidenceFile | null>(null);
  const [fileDraft, setFileDraft] = useState('');
  const [fileLoading, setFileLoading] = useState(false);
  const [fileError, setFileError] = useState('');
  const [editorExpanded, setEditorExpanded] = useState(false);

  // モーダル & コピー状態
  const [exportOpen, setExportOpen] = useState(false);
  const [exportInitialTab, setExportInitialTab] = useState<'prompt' | 'sarif' | 'ci'>('prompt');
  const [copiedPrompt, setCopiedPrompt] = useState(false);
  const [copiedRulePrompt, setCopiedRulePrompt] = useState(false);
  const [fixingRule, setFixingRule] = useState<string | null>(null);
  const [fixingAll, setFixingAll] = useState(false);

  // AI 修正案（claude -p 読み取り専用）の利用可否・実行中ルール・ルールごとの結果
  const [claudeAvailable, setClaudeAvailable] = useState<boolean | null>(null);
  const [aiFixingRule, setAiFixingRule] = useState<string | null>(null);
  const [aiFixes, setAiFixes] = useState<Record<string, DoctorAiFixResult>>({});

  useEffect(() => {
    let alive = true;
    api
      .getAiPreflight()
      .then((pf) => {
        if (alive) setClaudeAvailable(pf.available);
      })
      .catch(() => {
        if (alive) setClaudeAvailable(false);
      });
    return () => {
      alive = false;
    };
  }, []);

  const diagnoseReq = useMemo<DoctorDiagnoseRequest>(
    () => ({
      scope: activeScopes,
      skip: skippedIds,
      use_baseline: useBaseline,
    }),
    [activeScopes, skippedIds, useBaseline],
  );

  // リポジトリ変更時にスキップ・選択状態をリセット
  const prevRepoRef = useRef(graph.repo_root);
  useEffect(() => {
    if (prevRepoRef.current !== graph.repo_root) {
      prevRepoRef.current = graph.repo_root;
      setSelectedCategory(null);
      setSkippedIds([]);
      setSelectedRuleId(null);
      setActiveEvidence(null);
      setFileView(null);
      setFileDraft('');
      setExplanation(null);
      setExplainOpen(false);
      setAiFixes({});
      setAiFixingRule(null);
    }
  }, [graph.repo_root]);

  const diagnosisGeneration = useRef(0);
  const runDiagnosis = useCallback(async () => {
    const generation = ++diagnosisGeneration.current;
    setLoading(true);
    try {
      const next = await doctorApi.diagnose(diagnoseReq);
      if (generation !== diagnosisGeneration.current) return;
      setReport(next);
      setError('');
      onReportUpdated?.(next);
    } catch (e) {
      if (generation === diagnosisGeneration.current) setError(String(e));
    } finally {
      if (generation === diagnosisGeneration.current) setLoading(false);
    }
  }, [diagnoseReq, onReportUpdated]);

  // graph の更新（ファイル監視・Diff適用・ロールバック・リポジトリ切替）に連動して自動再診断
  useEffect(() => {
    void runDiagnosis();
  }, [graph, runDiagnosis]);

  // フィルタ済みルール一覧
  const visibleRules = useMemo(() => {
    if (!report) return [];
    const q = query.trim().toLowerCase();
    return report.results.filter((r) => {
      if (selectedCategory && r.category !== selectedCategory) return false;
      if (severityFilter !== 'all' && r.severity !== severityFilter) return false;
      if (statusFilter === 'issues' && r.status !== 'fail' && r.status !== 'unknown') return false;
      if (statusFilter === 'fail' && r.status !== 'fail') return false;
      if (statusFilter === 'unknown' && r.status !== 'unknown') return false;
      if (statusFilter === 'pass' && r.status !== 'pass') return false;
      if (statusFilter === 'na' && r.status !== 'na') return false;
      if (statusFilter === 'new' && r.baseline_status !== 'new') return false;
      if (q) {
        const hay = [
          r.id,
          r.title_ja,
          r.title_en,
          r.message,
          r.category,
          ...r.evidence.map((e) => `${e.path} ${e.field ?? ''}`),
        ]
          .join(' ')
          .toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
  }, [report, selectedCategory, severityFilter, statusFilter, query]);

  // 選択中ルールを同期（現在の選択が一覧にない場合は先頭を選ぶ）
  useEffect(() => {
    if (statusFilter === 'resolved') return;
    if (visibleRules.length === 0) {
      return;
    }
    if (!selectedRuleId || !visibleRules.some((r) => r.id === selectedRuleId)) {
      setSelectedRuleId(visibleRules[0].id);
    }
  }, [visibleRules, selectedRuleId, statusFilter]);

  const selectedRule: DoctorRuleItem | null = useMemo(() => {
    if (!report || !selectedRuleId) return null;
    return report.results.find((r) => r.id === selectedRuleId) ?? null;
  }, [report, selectedRuleId]);

  // ルール切替時に詳細解説と先頭証拠ファイルを連動ロード
  useEffect(() => {
    setExplainOpen(false);
    setExplanation(null);
    if (!selectedRule) {
      setActiveEvidence(null);
      setFileView(null);
      setFileDraft('');
      setFileError('');
      return;
    }
    const firstEv = selectedRule.evidence.find((e) => e.path.length > 0) ?? null;
    const focused = initialFocus?.rule_id === selectedRule.id
      ? selectedRule.evidence.find((ev) => ev.path === initialFocus.path && ev.line === initialFocus.line && ev.field === initialFocus.field)
      : null;
    setActiveEvidence(focused ?? firstEv);
  }, [selectedRule?.id, selectedRule?.evidence.length, initialFocus?.line]);

  // 証拠ファイル読み込み（ディスク更新後も未編集なら最新を再読込・field から該当行も自動解決）
  const dirty = fileView !== null && fileDraft !== fileView.content;
  const openEvidencePath = activeEvidence?.path ?? null;
  const openEvidenceField = activeEvidence?.field ?? null;

  const fileViewRef = useRef<DoctorEvidenceFile | null>(null);
  fileViewRef.current = fileView;

  useEffect(() => {
    if (!openEvidencePath) {
      setFileView(null);
      setFileDraft('');
      setFileError('');
      setFileLoading(false);
      return;
    }
    let alive = true;
    const isDifferentFile = fileViewRef.current?.path !== openEvidencePath;
    if (isDifferentFile) {
      setFileLoading(true);
    }
    setFileError('');
    doctorApi
      .readFile(openEvidencePath, openEvidenceField)
      .then((res) => {
        if (!alive) return;
        setFileView((prev) => {
          const sameFile = prev?.path === res.path;
          const hadEdits = sameFile && prev !== null && fileDraft !== prev.content;
          if (!hadEdits) {
            setFileDraft(res.content);
          }
          return res;
        });
      })
      .catch((e) => {
        if (!alive) return;
        setFileView(null);
        setFileDraft('');
        setFileError(String(e));
      })
      .finally(() => {
        if (alive) setFileLoading(false);
      });
    return () => {
      alive = false;
    };
  }, [openEvidencePath, openEvidenceField, graph.scanned_at]);

  // 現在の証拠ファイルに紐づく全 Doctor 診断行マーカーを算出
  const fileMarkers = useMemo<DoctorLineMarker[]>(() => {
    if (!report || !fileView) return [];
    const list: DoctorLineMarker[] = [];
    for (const r of report.results) {
      if (r.status !== 'fail' && r.status !== 'unknown') continue;
      for (const ev of r.evidence) {
        if (ev.path === fileView.path && ev.line) {
          list.push({
            line: ev.line,
            severity: r.status === 'unknown' ? 'unknown' : r.severity,
            ruleId: r.id,
          });
        }
      }
    }
    return list;
  }, [report, fileView]);

  const fileRelatedRuleCount = useMemo(() => {
    if (!report || !fileView) return 0;
    return report.results.filter(
      (r) =>
        (r.status === 'fail' || r.status === 'unknown') &&
        r.evidence.some((e) => e.path === fileView.path),
    ).length;
  }, [report, fileView]);

  // キーボード上下移動 (ArrowUp / ArrowDown)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.isContentEditable ||
          target.closest('.cm-editor'))
      ) {
        return;
      }
      if (visibleRules.length === 0) return;
      if (e.key === 'ArrowDown' || e.key === 'j') {
        e.preventDefault();
        const idx = visibleRules.findIndex((r) => r.id === selectedRuleId);
        const next = visibleRules[(idx + 1) % visibleRules.length];
        setSelectedRuleId(next.id);
      } else if (e.key === 'ArrowUp' || e.key === 'k') {
        e.preventDefault();
        const idx = visibleRules.findIndex((r) => r.id === selectedRuleId);
        const next = visibleRules[(idx - 1 + visibleRules.length) % visibleRules.length];
        setSelectedRuleId(next.id);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [visibleRules, selectedRuleId]);

  const handleToggleExplain = async () => {
    if (!selectedRule) return;
    if (explainOpen) {
      setExplainOpen(false);
      return;
    }
    setExplainOpen(true);
    if (explanation?.id === selectedRule.id) return;
    setExplainLoading(true);
    try {
      const exp = await doctorApi.explain(selectedRule.id);
      setExplanation(exp);
    } catch (e) {
      notify('err', String(e));
    } finally {
      setExplainLoading(false);
    }
  };

  const handleCopyFullPrompt = async () => {
    try {
      // クリック直後に書き込みを始めないと WebKit が NotAllowedError を返す
      await copyText(doctorApi.exportReport('prompt', diagnoseReq).then((out) => out.content));
      setCopiedPrompt(true);
      notify(
        'ok',
        tr(
          'Copied AI Fix Prompt to clipboard (ready for Claude Code / Codex)',
          'AI 修正プロンプトをコピーしました（Claude Code / Codex へそのまま貼り付けできます）',
        ),
      );
      window.setTimeout(() => setCopiedPrompt(false), 2000);
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handleCopyRulePrompt = async (ruleId: string) => {
    try {
      // クリック直後に書き込みを始めないと WebKit が NotAllowedError を返す
      await copyText(doctorApi.rulePrompt(ruleId).then((res) => res.prompt));
      setCopiedRulePrompt(true);
      notify(
        'ok',
        tr(`Copied fix prompt for ${ruleId}`, `${ruleId} の修正プロンプトをコピーしました`),
      );
      window.setTimeout(() => setCopiedRulePrompt(false), 1800);
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handleQuickFix = async (ruleId: string) => {
    setFixingRule(ruleId);
    try {
      const plan = await doctorApi.quickFix(ruleId, diagnoseReq);
      onStagePlan(plan);
    } catch (e) {
      notify('err', String(e));
    } finally {
      setFixingRule(null);
    }
  };

  const handleQuickFixAll = async () => {
    setFixingAll(true);
    try {
      const plan = await doctorApi.quickFixAll(diagnoseReq);
      onStagePlan(plan);
    } catch (e) {
      notify('err', String(e));
    } finally {
      setFixingAll(false);
    }
  };

  const handleAiFix = async (ruleId: string) => {
    setAiFixingRule(ruleId);
    try {
      const res = await doctorApi.aiFix(ruleId, diagnoseReq);
      setAiFixes((prev) => ({ ...prev, [ruleId]: res }));
      if (res.plan) {
        onStagePlan(res.plan);
        notify(
          'ok',
          tr(
            `AI fix for ${ruleId} is ready. Review the diff before applying.`,
            `${ruleId} の AI 修正案を作成しました。Diff を確認してから適用してください`,
          ),
        );
      } else {
        notify(
          'ok',
          tr(
            `AI proposed no applicable diff for ${ruleId}. See the details below.`,
            `${ruleId} について Diff にできる変更はありませんでした。結果を確認してください`,
          ),
        );
      }
    } catch (e) {
      notify('err', String(e));
    } finally {
      setAiFixingRule(null);
    }
  };

  const handleCopyManualSuggestion = async (content: string, label: string) => {
    try {
      await copyText(content);
      notify(
        'ok',
        tr(`Copied ${label} to clipboard`, `${label} をコピーしました`),
      );
    } catch (e) {
      notify('err', String(e));
    }
  };

  const toggleScope = (catId: DoctorCategoryId) => {
    if (!report) return;
    const allIds = report.categories.map((c) => c.id);
    const current = activeScopes.length === 0 ? allIds : activeScopes;
    const next = current.includes(catId)
      ? current.filter((x) => x !== catId)
      : allIds.filter((x) => current.includes(x) || x === catId);
    if (next.length === 0) return;
    setActiveScopes(next.length === allIds.length ? [] : next);
  };

  const handleSaveBaseline = async () => {
    try {
      const plan = await doctorApi.saveBaseline(diagnoseReq);
      onStagePlan(plan);
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handlePreviewFileDiff = async () => {
    if (!fileView || !fileView.writable) return;
    try {
      const plan = await api.previewFileEdit(
        fileView.path,
        fileDraft,
        tr(`Doctor IDE edit: ${fileView.path}`, `Doctor IDE 編集: ${fileView.path}`),
      );
      onStagePlan(plan);
    } catch (e) {
      notify('err', String(e));
    }
  };

  const handleSkipRule = (id: string) => {
    setSkippedIds((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  };

  const statusIcon = (status: DoctorRuleItem['status'], cls = 'w-4 h-4') => {
    switch (status) {
      case 'fail':
        return <XCircle className={`${cls} text-rose-400 shrink-0`} />;
      case 'unknown':
        return <HelpCircle className={`${cls} text-amber-400 shrink-0`} />;
      case 'pass':
        return <CheckCircle2 className={`${cls} text-emerald-400 shrink-0`} />;
      case 'na':
        return <MinusCircle className={`${cls} text-slate-500 shrink-0`} />;
    }
  };

  const severityBadge = (sev: DoctorSeverity) => {
    const map = {
      critical: 'bg-rose-500/15 text-rose-300 border-rose-500/40',
      warning: 'bg-amber-500/15 text-amber-300 border-amber-500/35',
      info: 'bg-sky-500/15 text-sky-300 border-sky-500/35',
    };
    return (
      <span
        className={`px-1.5 py-0.5 rounded border text-[10px] font-mono uppercase tracking-wide ${map[sev]}`}
      >
        {sev}
      </span>
    );
  };

  const issueCount = report ? report.summary.fail + report.summary.unknown : 0;

  return (
    <div className="h-full flex flex-col bg-[#090b10] overflow-hidden">
      {/* 1. 上部コマンドストリップ：総合スコア・カバレッジ・ベースライン・アクション */}
      <div className="px-4 py-3 border-b border-[#192030] bg-[#0c1018] shrink-0 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-3">
          {/* 左：タイトル＋スコアゲージ＋サマリ指標 */}
          <div className="flex items-center gap-3.5 min-w-0">
            <ScoreRing score={report?.summary.score ?? null} size={54} stroke={5} />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <h1 className="text-sm font-semibold text-white flex items-center gap-1.5">
                  <Stethoscope className="w-4 h-4 text-emerald-400" />
                  Harness Doctor
                </h1>
                {report && (
                  <span className="px-1.5 py-0.5 rounded bg-[#141c2d] border border-[#232f47] text-[10px] font-mono text-slate-400">
                    v{report.doctor_version} · {report.results.length} rules
                  </span>
                )}
                {report && report.summary.critical_failures > 0 && (
                  <span className="px-2 py-0.5 rounded-full bg-rose-500/15 border border-rose-500/45 text-[10.5px] font-medium text-rose-200 flex items-center gap-1">
                    <AlertOctagon className="w-3 h-3 text-rose-400" />
                    {tr(
                      `${report.summary.critical_failures} Critical`,
                      `重大 ${report.summary.critical_failures} 件`,
                    )}
                  </span>
                )}
                {report?.baseline.active && report.baseline.score_delta !== null && (
                  <span
                    className={`px-2 py-0.5 rounded-full border text-[10.5px] font-mono font-medium ${
                      report.baseline.score_delta > 0
                        ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-300'
                        : report.baseline.score_delta < 0
                        ? 'bg-rose-500/15 border-rose-500/40 text-rose-300'
                        : 'bg-slate-800/70 border-slate-700 text-slate-300'
                    }`}
                  >
                    {report.baseline.score_delta > 0
                      ? `+${report.baseline.score_delta}%`
                      : `${report.baseline.score_delta}%`}{' '}
                    {tr('vs baseline', 'ベースライン比')}
                  </span>
                )}
              </div>

              {report ? (
                <div className="mt-1 flex flex-wrap items-center gap-3 text-[11px] text-slate-400">
                  <span>
                    {tr('Coverage', '判定率')}:{' '}
                    <strong className="font-mono text-slate-200">
                      {report.summary.coverage === null ? '—' : `${report.summary.coverage}%`}
                    </strong>
                  </span>
                  <span className="text-rose-300 font-mono">
                    {report.summary.fail} {tr('fail', '指摘')}
                  </span>
                  <span className="text-amber-300 font-mono">
                    {report.summary.unknown} {tr('unknown', '確認不能')}
                  </span>
                  <span className="text-emerald-300 font-mono">
                    {report.summary.pass} {tr('pass', '充足')}
                  </span>
                  <span className="text-slate-500 font-mono">
                    {report.summary.na} {tr('n/a', '対象外')}
                  </span>
                  <span className="hidden xl:inline text-slate-500">
                    · {tr('Static, read-only, zero network', '静的・読み取り専用・通信なし')}
                  </span>
                </div>
              ) : (
                <p className="mt-1 text-xs text-slate-400">
                  {tr('Running 43 static harness checks…', '43 ルールの静的ハーネス診断を実行中…')}
                </p>
              )}
            </div>
          </div>

          {/* 右：主要アクション */}
          <div className="flex flex-wrap items-center gap-1.5 shrink-0">
            {report && report.fixable_count > 0 && (
              <button
                onClick={() => void handleQuickFixAll()}
                disabled={fixingAll || loading}
                className="px-3 py-1.5 rounded-lg bg-indigo-600 hover:bg-indigo-500 disabled:opacity-40 text-xs font-medium text-white flex items-center gap-1.5 shadow-sm transition"
                title={tr(
                  'Stage all sandbox-safe Quick Fixes in one unified multi-file Diff preview',
                  '安全境界内で自動修正可能なルールをすべて 1 つの横断 Diff プレビューにまとめます',
                )}
              >
                <Wand2 className="w-3.5 h-3.5" />
                <span>
                  {fixingAll
                    ? tr('Preparing…', '生成中…')
                    : tr(`Fix All (${report.fixable_count})`, `一括修正 (${report.fixable_count}件)`)}
                </span>
              </button>
            )}

            <button
              onClick={() => void handleCopyFullPrompt()}
              disabled={!report || loading}
              className="px-3 py-1.5 rounded-lg bg-emerald-600/90 hover:bg-emerald-500 disabled:opacity-40 text-xs font-medium text-white flex items-center gap-1.5 shadow-sm transition"
              title={tr(
                'Copy an LLM-ready fix prompt for all current findings',
                '全指摘の AI 修正プロンプトをクリップボードにコピー',
              )}
            >
              {copiedPrompt ? (
                <Check className="w-3.5 h-3.5" />
              ) : (
                <Sparkles className="w-3.5 h-3.5" />
              )}
              <span>{copiedPrompt ? tr('Copied!', 'コピー完了') : tr('Copy Fix Prompt', 'AI 修正プロンプト')}</span>
            </button>

            {/* 診断領域スコープ切替 */}
            <div className="relative">
              <button
                onClick={() => setScopeMenuOpen((v) => !v)}
                disabled={!report}
                className={`px-2.5 py-1.5 rounded-lg border text-xs flex items-center gap-1.5 transition ${
                  activeScopes.length > 0
                    ? 'bg-indigo-500/15 border-indigo-400/45 text-indigo-200'
                    : 'bg-[#141c2c] hover:bg-[#1c273d] border-[#253149] text-slate-200'
                }`}
                title={tr('Choose which areas count toward the score', 'スコア集計に含める領域を選択')}
              >
                <SlidersHorizontal className="w-3.5 h-3.5 text-slate-400" />
                <span>
                  {activeScopes.length > 0
                    ? tr(`Scope (${activeScopes.length}/7)`, `領域 (${activeScopes.length}/7)`)
                    : tr('Scope', '領域')}
                </span>
              </button>
              {scopeMenuOpen && report && (
                <div
                  className="absolute right-0 mt-1.5 w-64 rounded-xl bg-[#101624] border border-[#27344f] shadow-2xl p-2.5 z-40 space-y-1.5"
                  onMouseLeave={() => setScopeMenuOpen(false)}
                >
                  <div className="flex items-center justify-between px-1 pb-1 border-b border-[#1d273b]">
                    <span className="text-[11px] font-medium text-slate-300">
                      {tr('Diagnostic Scope', '診断スコープ（--scope）')}
                    </span>
                    {activeScopes.length > 0 && (
                      <button
                        onClick={() => setActiveScopes([])}
                        className="text-[10.5px] text-indigo-300 hover:text-indigo-200"
                      >
                        {tr('All 7', '全7領域')}
                      </button>
                    )}
                  </div>
                  {report.categories.map((cat) => {
                    const checked = activeScopes.length === 0 || activeScopes.includes(cat.id);
                    return (
                      <label
                        key={cat.id}
                        className="flex items-center justify-between gap-2 px-1.5 py-1 rounded hover:bg-[#172034] cursor-pointer text-xs text-slate-200"
                      >
                        <span className="flex items-center gap-2 min-w-0">
                          <input
                            type="checkbox"
                            className="accent-indigo-500"
                            checked={checked}
                            onChange={() => toggleScope(cat.id)}
                          />
                          <span className="truncate">
                            {locale === 'ja' ? cat.label_ja : cat.label_en}
                          </span>
                        </span>
                        <span className="font-mono text-[10px] text-slate-500">{cat.id}</span>
                      </label>
                    );
                  })}
                </div>
              )}
            </div>

            <button
              onClick={() => void handleSaveBaseline()}
              disabled={!report || loading}
              className="px-2.5 py-1.5 rounded-lg bg-[#141c2c] hover:bg-[#1c273d] border border-[#253149] text-xs text-slate-200 flex items-center gap-1.5 transition"
              title={tr(
                'Save current findings to .harness/doctor-baseline.json via Diff Preview',
                '現在の結果を .harness/doctor-baseline.json としてベースライン保存（Diff確認付き）',
              )}
            >
              <BookmarkCheck className="w-3.5 h-3.5 text-indigo-400" />
              <span>{tr('Save Baseline', 'ベースライン保存')}</span>
            </button>

            {report?.baseline.file_exists && (
              <button
                onClick={() => setUseBaseline((v) => !v)}
                className={`px-2.5 py-1.5 rounded-lg border text-xs flex items-center gap-1.5 transition ${
                  useBaseline
                    ? 'bg-indigo-500/15 border-indigo-400/45 text-indigo-200'
                    : 'bg-[#121826] border-[#222d42] text-slate-400 hover:text-slate-200'
                }`}
                title={tr('Toggle baseline comparison', 'ベースライン差分比較のオン／オフ')}
              >
                <span>{tr('Diff', '差分')}</span>
                {report.baseline.active && (
                  <span className="font-mono text-[10px]">
                    +{report.baseline.new_issues}/-{report.baseline.resolved_count}
                  </span>
                )}
              </button>
            )}

            <button
              onClick={() => {
                setExportInitialTab('prompt');
                setExportOpen(true);
              }}
              disabled={!report}
              className="px-2.5 py-1.5 rounded-lg bg-[#141c2c] hover:bg-[#1c273d] border border-[#253149] text-xs text-slate-200 flex items-center gap-1.5 transition"
            >
              <Share2 className="w-3.5 h-3.5 text-sky-400" />
              <span>{tr('Export & CI', '出力 / CI')}</span>
            </button>

            <button
              onClick={() => void runDiagnosis()}
              disabled={loading}
              className="p-1.5 rounded-lg bg-[#121826] hover:bg-[#1b2438] border border-[#222d42] text-slate-300 hover:text-white transition"
              title={tr('Re-run static diagnosis', '静的診断を再実行')}
            >
              <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
            </button>
          </div>
        </div>

        {/* 7 領域インタラクティブ・スコアカード */}
        {report && (
          <div className="grid grid-cols-2 sm:grid-cols-4 lg:grid-cols-7 gap-2">
            {report.categories.map((cat) => {
              const selected = selectedCategory === cat.id;
              const applicable = cat.summary.pass + cat.summary.fail + cat.summary.unknown;
              const passPct = applicable > 0 ? (cat.summary.pass / applicable) * 100 : 0;
              const failPct = applicable > 0 ? (cat.summary.fail / applicable) * 100 : 0;
              const unkPct = applicable > 0 ? (cat.summary.unknown / applicable) * 100 : 0;
              const issues = cat.summary.fail + cat.summary.unknown;
              return (
                <button
                  key={cat.id}
                  onClick={() => setSelectedCategory(selected ? null : cat.id)}
                  title={locale === 'ja' ? cat.summary_ja : cat.summary_en}
                  className={`text-left px-2.5 py-2 rounded-lg border transition flex flex-col gap-1.5 ${
                    !cat.active
                      ? 'bg-[#0b0f17] border-[#161e2e] opacity-45 hover:opacity-75'
                      : selected
                      ? 'bg-indigo-600/18 border-indigo-400/60 ring-1 ring-indigo-400/30'
                      : 'bg-[#101624] border-[#1c2538] hover:border-[#2c3a56] hover:bg-[#141c2e]'
                  }`}
                >
                  <div className="flex items-center justify-between gap-1">
                    <span className="text-[11px] font-medium text-slate-200 truncate">
                      {locale === 'ja' ? cat.label_ja : cat.label_en}
                    </span>
                    <span
                      className={`font-mono text-[11px] font-semibold tabular-nums shrink-0 ${
                        cat.summary.score === null
                          ? 'text-slate-500'
                          : cat.summary.score === 100
                          ? 'text-emerald-300'
                          : cat.summary.critical_failures > 0
                          ? 'text-rose-300'
                          : cat.summary.score >= 70
                          ? 'text-sky-300'
                          : 'text-amber-300'
                      }`}
                    >
                      {cat.summary.score === null ? 'N/A' : `${cat.summary.score}%`}
                    </span>
                  </div>

                  {/* ミニ積み上げバー */}
                  <div className="h-1.5 w-full rounded-full bg-[#090d16] overflow-hidden flex">
                    {passPct > 0 && (
                      <div className="h-full bg-emerald-400/90" style={{ width: `${passPct}%` }} />
                    )}
                    {failPct > 0 && (
                      <div className="h-full bg-rose-500/90" style={{ width: `${failPct}%` }} />
                    )}
                    {unkPct > 0 && (
                      <div className="h-full bg-amber-400/90" style={{ width: `${unkPct}%` }} />
                    )}
                  </div>

                  <div className="flex items-center justify-between text-[10px] font-mono text-slate-500">
                    <span>{cat.id}</span>
                    {issues > 0 ? (
                      <span
                        className={
                          cat.summary.critical_failures > 0 ? 'text-rose-300' : 'text-amber-300'
                        }
                      >
                        {issues === 1 ? tr('1 issue', '1 件') : tr(`${issues} issues`, `${issues} 件`)}
                      </span>
                    ) : (
                      <span className="text-emerald-400/80">
                        {cat.summary.pass > 0 ? tr('clean', '良好') : '—'}
                      </span>
                    )}
                  </div>
                </button>
              );
            })}
          </div>
        )}

        {/* スキップ中ルールのチップ表示 */}
        {skippedIds.length > 0 && (
          <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
            <span className="text-slate-400 flex items-center gap-1">
              <EyeOff className="w-3 h-3" />
              {tr('Skipped rules:', '除外中ルール:')}
            </span>
            {skippedIds.map((id) => (
              <button
                key={id}
                onClick={() => handleSkipRule(id)}
                className="px-2 py-0.5 rounded bg-[#151d2e] hover:bg-[#1e2940] border border-[#26334d] font-mono text-[10.5px] text-slate-300 flex items-center gap-1"
              >
                {id}
                <X className="w-3 h-3 text-slate-400" />
              </button>
            ))}
            <button
              onClick={() => setSkippedIds([])}
              className="text-indigo-300 hover:text-indigo-200 underline ml-1"
            >
              {tr('Restore all', 'すべて戻す')}
            </button>
          </div>
        )}
      </div>

      {error && (
        <div className="mx-4 mt-3 rounded-lg border border-rose-500/40 bg-rose-950/30 px-3 py-2 text-xs text-rose-200">
          {error}
        </div>
      )}

      {/* 2. メイン 2 ペイン IDE ワークスペース */}
      <div className="flex-1 min-h-0 flex overflow-hidden">
        {/* 左ペイン：診断リスト・検索・フィルタ */}
        <aside className="w-[370px] xl:w-[420px] shrink-0 border-r border-[#192030] bg-[#0a0e16] flex flex-col overflow-hidden">
          {/* 検索＋フィルタ */}
          <div className="p-3 border-b border-[#182030] space-y-2 shrink-0">
            <div className="flex items-center gap-2 px-2.5 py-1.5 rounded-lg bg-[#0f1522] border border-[#202b40] focus-within:border-indigo-400">
              <Search className="w-3.5 h-3.5 text-slate-500 shrink-0" />
              <input
                type="search"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={tr('Filter by rule ID, file, or text…', 'ルールID・ファイル名・内容で絞り込み…')}
                className="w-full bg-transparent text-xs text-slate-100 placeholder:text-slate-500 focus:outline-none"
              />
              {selectedCategory && (
                <button
                  onClick={() => setSelectedCategory(null)}
                  className="px-1.5 py-0.5 rounded bg-indigo-500/20 text-indigo-200 text-[10px] font-mono flex items-center gap-1 shrink-0"
                >
                  {selectedCategory}
                  <X className="w-2.5 h-2.5" />
                </button>
              )}
            </div>

            {/* ステータスフィルタタブ */}
            <div className="flex flex-wrap gap-1">
              {(
                [
                  { id: 'issues', label: tr('Issues', '要対応'), count: issueCount },
                  { id: 'fail', label: tr('Fail', '指摘'), count: report?.summary.fail ?? 0 },
                  { id: 'unknown', label: tr('Unknown', '不明'), count: report?.summary.unknown ?? 0 },
                  { id: 'pass', label: tr('Pass', '充足'), count: report?.summary.pass ?? 0 },
                  { id: 'all', label: tr('All', '全件'), count: report?.results.length ?? 0 },
                ] as const
              ).map((t) => (
                <button
                  key={t.id}
                  onClick={() => setStatusFilter(t.id)}
                  className={`px-2 py-1 rounded-md text-[11px] font-medium transition flex items-center gap-1 ${
                    statusFilter === t.id
                      ? 'bg-indigo-600/25 text-indigo-200 ring-1 ring-inset ring-indigo-400/40'
                      : 'text-slate-400 hover:bg-[#141c2c] hover:text-slate-200'
                  }`}
                >
                  <span>{t.label}</span>
                  <span className="font-mono text-[10px] opacity-80">{t.count}</span>
                </button>
              ))}
              {report?.baseline.active && (
                <>
                  <button
                    onClick={() => setStatusFilter('new')}
                    className={`px-2 py-1 rounded-md text-[11px] font-medium transition flex items-center gap-1 ${
                      statusFilter === 'new'
                        ? 'bg-rose-500/20 text-rose-200 ring-1 ring-inset ring-rose-400/40'
                        : 'text-rose-300/80 hover:bg-rose-950/30'
                    }`}
                  >
                    <span>{tr('New', '新規')}</span>
                    <span className="font-mono text-[10px]">{report.baseline.new_issues}</span>
                  </button>
                  <button
                    onClick={() => setStatusFilter('resolved')}
                    className={`px-2 py-1 rounded-md text-[11px] font-medium transition flex items-center gap-1 ${
                      statusFilter === 'resolved'
                        ? 'bg-emerald-500/20 text-emerald-200 ring-1 ring-inset ring-emerald-400/40'
                        : 'text-emerald-300/80 hover:bg-emerald-950/30'
                    }`}
                  >
                    <span>{tr('Resolved', '解消')}</span>
                    <span className="font-mono text-[10px]">{report.baseline.resolved_count}</span>
                  </button>
                </>
              )}
            </div>

            {/* 重要度フィルタ */}
            {statusFilter !== 'resolved' && (
              <div className="flex items-center gap-1 text-[10.5px]">
                <span className="text-slate-500 mr-1">{tr('Severity:', '重要度:')}</span>
                {(['all', 'critical', 'warning', 'info'] as const).map((s) => (
                  <button
                    key={s}
                    onClick={() => setSeverityFilter(s)}
                    className={`px-2 py-0.5 rounded font-mono transition ${
                      severityFilter === s
                        ? 'bg-[#1c263b] text-slate-100 border border-[#304063]'
                        : 'text-slate-500 hover:text-slate-300 border border-transparent'
                    }`}
                  >
                    {s}
                  </button>
                ))}
              </div>
            )}
          </div>

          {/* リスト本体 */}
          <div className="flex-1 min-h-0 overflow-y-auto divide-y divide-[#141c2b]">
            {statusFilter === 'resolved' && report ? (
              report.baseline.resolved_rules.length === 0 ? (
                <div className="p-8 text-center text-xs text-slate-400">
                  {tr(
                    'No rules resolved since baseline yet. Apply a Quick Fix or edit a file to watch rules turn green!',
                    'ベースライン以降に解消されたルールはまだありません。Quick Fix や編集を適用するとここに表示されます。',
                  )}
                </div>
              ) : (
                report.baseline.resolved_rules.map((r) => (
                  <div
                    key={r.id}
                    onClick={() => {
                      setStatusFilter('all');
                      setSelectedRuleId(r.id);
                    }}
                    className="p-3 hover:bg-[#111929] cursor-pointer flex items-start gap-2.5"
                  >
                    <CheckCircle2 className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-1.5">
                        <span className="font-mono text-xs font-semibold text-emerald-200">
                          {r.id}
                        </span>
                        <span className="text-[10px] font-mono text-slate-500">
                          {r.previous_status} → {r.current_status}
                        </span>
                      </div>
                      <div className="text-xs text-slate-200 mt-0.5 truncate">
                        {locale === 'ja' ? r.title_ja : r.title_en}
                      </div>
                    </div>
                  </div>
                ))
              )
            ) : visibleRules.length === 0 ? (
              <div className="p-8 text-center space-y-2">
                <CheckCircle2 className="w-7 h-7 text-emerald-400/70 mx-auto" />
                <div className="text-xs font-medium text-slate-200">
                  {statusFilter === 'issues' && issueCount === 0
                    ? tr('All applicable harness checks pass!', '該当するすべてのハーネス診断に合格しています！')
                    : tr('No matching rules', '条件に一致するルールがありません')}
                </div>
                <p className="text-[11px] text-slate-500">
                  {tr(
                    'Try switching the filter tab or clearing the search query.',
                    'フィルタタブを切り替えるか検索語をクリアしてください。',
                  )}
                </p>
              </div>
            ) : (
              visibleRules.map((rule) => {
                const active = rule.id === selectedRuleId;
                const firstEv = rule.evidence[0];
                return (
                  <button
                    key={rule.id}
                    onClick={() => setSelectedRuleId(rule.id)}
                    className={`w-full text-left px-3 py-2.5 transition flex items-start gap-2.5 ${
                      active
                        ? 'bg-indigo-600/15 border-l-2 border-l-indigo-400'
                        : 'hover:bg-[#101624] border-l-2 border-l-transparent'
                    }`}
                  >
                    <div className="mt-0.5">{statusIcon(rule.status, 'w-4 h-4')}</div>
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-mono text-xs font-semibold text-slate-100">
                          {rule.id}
                        </span>
                        {severityBadge(rule.severity)}
                        {rule.baseline_status === 'new' && (
                          <span className="px-1.5 py-0.5 rounded bg-rose-500/20 border border-rose-400/45 text-[9.5px] font-mono font-semibold text-rose-200">
                            NEW
                          </span>
                        )}
                        {rule.baseline_status === 'known' && (
                          <span className="px-1.5 py-0.5 rounded bg-slate-800 text-[9.5px] font-mono text-slate-400">
                            KNOWN
                          </span>
                        )}
                        {rule.quick_fix && (
                          <span className="px-1.5 py-0.5 rounded bg-emerald-500/15 border border-emerald-500/35 text-[9.5px] font-medium text-emerald-300 flex items-center gap-0.5">
                            <Wrench className="w-2.5 h-2.5" />
                            Quick Fix
                          </span>
                        )}
                      </div>
                      <div className="text-xs text-slate-200 mt-1 leading-snug">
                        {locale === 'ja' ? rule.title_ja : rule.title_en}
                      </div>
                      {firstEv && (
                        <div className="mt-1 flex items-center gap-1.5 text-[10.5px] font-mono text-slate-400 truncate">
                          <FileCode2 className="w-3 h-3 text-slate-500 shrink-0" />
                          <span className="truncate">
                            {firstEv.path}
                            {firstEv.line ? `:${firstEv.line}` : ''}
                            {firstEv.field ? ` (${firstEv.field})` : ''}
                          </span>
                          {rule.evidence.length > 1 && (
                            <span className="text-slate-500 shrink-0">
                              +{rule.evidence.length - 1}
                            </span>
                          )}
                        </div>
                      )}
                    </div>
                  </button>
                );
              })
            )}
          </div>
        </aside>

        {/* 右ペイン：ルール詳細インスペクタ ＋ 分割 CodeMirror 6 証拠エディタ */}
        <section className="flex-1 min-w-0 flex flex-col overflow-hidden bg-[#090c13]">
          {!selectedRule ? (
            <div className="flex-1 flex flex-col items-center justify-center p-8 text-center text-slate-400 gap-2">
              <Stethoscope className="w-8 h-8 text-slate-600" />
              <p className="text-xs">
                {tr(
                  'Select a rule from the left panel to inspect evidence, preview Quick Fixes, or edit harness files inline.',
                  '左のリストからルールを選ぶと、根拠ファイルの該当行ジャンプ・Quick Fix・ルール解説が表示されます。',
                )}
              </p>
            </div>
          ) : (
            <>
              {/* 上部：ルール診断カード & アクションデッキ（エディタ最大化時は折りたたみ） */}
              {!editorExpanded && (
                <div className="p-4 border-b border-[#192030] bg-[#0c1019] overflow-y-auto max-h-[52%] shrink-0 space-y-3">
                  {/* ルールヘッダー */}
                  <div className="flex flex-wrap items-start justify-between gap-2">
                    <div className="space-y-1 min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        {statusIcon(selectedRule.status, 'w-4 h-4')}
                        <span className="font-mono text-sm font-bold text-white">
                          {selectedRule.id}
                        </span>
                        {severityBadge(selectedRule.severity)}
                        <span className="px-2 py-0.5 rounded bg-[#141c2c] border border-[#222e46] text-[10.5px] font-mono text-slate-300">
                          {selectedRule.category}
                        </span>
                        <span className="px-2 py-0.5 rounded bg-[#121826] text-[10.5px] font-mono uppercase text-slate-400">
                          {selectedRule.status}
                        </span>
                      </div>
                      <h2 className="text-sm font-semibold text-slate-100">
                        {locale === 'ja' ? selectedRule.title_ja : selectedRule.title_en}
                      </h2>
                    </div>

                    <button
                      onClick={() => handleSkipRule(selectedRule.id)}
                      className="px-2 py-1 rounded-md bg-[#131a29] hover:bg-[#1b2438] border border-[#222d44] text-[11px] text-slate-400 hover:text-slate-200 flex items-center gap-1"
                      title={tr('Skip this rule in the current session', 'このルールを診断から除外')}
                    >
                      <EyeOff className="w-3 h-3" />
                      {tr('Skip', '除外')}
                    </button>
                  </div>

                  {/* 診断メッセージ（日英切替対応） */}
                  <p className="text-xs text-slate-300 leading-relaxed bg-[#101624] border border-[#1d273b] rounded-lg px-3 py-2">
                    {locale === 'ja' ? selectedRule.message : selectedRule.message_en}
                  </p>

                  {/* VER-003〜006: 静的設定の確認と対象PRの個別テスト実行記録を混同しないための注記 */}
                  {(selectedRule.id === 'VER-003' ||
                    selectedRule.id === 'VER-004' ||
                    selectedRule.id === 'VER-005' ||
                    selectedRule.id === 'VER-006') && (
                    <div className="rounded-lg border border-sky-500/30 bg-sky-950/20 px-3 py-2 flex items-start gap-2 text-[11.5px] text-sky-100/90 leading-relaxed">
                      <Info className="w-3.5 h-3.5 text-sky-400 shrink-0 mt-0.5" />
                      <span>
                        {tr(
                          'Static configuration only: this rule inspects current CI workflow files and does not prove that a specific test ran on a target PR commit. Check individual test execution records in CI.',
                          '静的設定の確認まで：この診断は現在の CI 設定ファイルの記述を確認します。過去の PR や対象コミットで特定のテストが実際に実行された証拠にはならないため、個別の実行記録は CI 側で確認してください。',
                        )}
                      </span>
                    </div>
                  )}

                  {/* 改善案ボックス */}
                  {(locale === 'ja' ? selectedRule.remediation : selectedRule.remediation_en) && (
                    <div className="rounded-lg border border-emerald-500/30 bg-emerald-950/20 px-3 py-2.5 flex items-start gap-2.5">
                      <Lightbulb className="w-4 h-4 text-emerald-400 shrink-0 mt-0.5" />
                      <div className="text-xs text-emerald-100/90 leading-relaxed">
                        <div className="text-[10.5px] font-semibold uppercase tracking-wider text-emerald-300 mb-0.5">
                          {tr('Recommended Fix', '改善案')}
                        </div>
                        {locale === 'ja' ? selectedRule.remediation : selectedRule.remediation_en}
                      </div>
                    </div>
                  )}

                  {/* アクションバー */}
                  <div className="flex flex-wrap items-center gap-2">
                    {selectedRule.quick_fix && (
                      <button
                        onClick={() => void handleQuickFix(selectedRule.id)}
                        disabled={fixingRule === selectedRule.id}
                        className="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 disabled:opacity-50 text-xs font-medium text-white flex items-center gap-1.5 shadow-sm transition"
                      >
                        <Wrench className="w-3.5 h-3.5" />
                        <span>
                          {fixingRule === selectedRule.id
                            ? tr('Building diff…', '差分を生成中…')
                            : locale === 'ja'
                            ? selectedRule.quick_fix.label_ja
                            : selectedRule.quick_fix.label_en}
                        </span>
                      </button>
                    )}

                    {(selectedRule.status === 'fail' || selectedRule.status === 'unknown') && (
                      <button
                        onClick={() => void handleAiFix(selectedRule.id)}
                        disabled={
                          aiFixingRule !== null ||
                          fixingRule !== null ||
                          claudeAvailable === false
                        }
                        title={
                          claudeAvailable === false
                            ? tr(
                                'claude CLI is not available in this environment',
                                'claude CLI が見つからないため利用できません',
                              )
                            : tr(
                                'Run read-only claude -p to inspect this repo and draft a fix (reviewed via Diff Preview)',
                                'claude -p（読み取り専用）がリポジトリを確認して修正案を作成します（Diff 確認後に適用）',
                              )
                        }
                        className="px-3 py-1.5 rounded-lg bg-violet-600/90 hover:bg-violet-500 disabled:opacity-45 disabled:hover:bg-violet-600/90 text-xs font-medium text-white flex items-center gap-1.5 shadow-sm transition"
                      >
                        {aiFixingRule === selectedRule.id ? (
                          <Loader2 className="w-3.5 h-3.5 animate-spin" />
                        ) : (
                          <Sparkles className="w-3.5 h-3.5" />
                        )}
                        <span>
                          {aiFixingRule === selectedRule.id
                            ? tr('Drafting AI fix…', 'AI が修正案を作成中…')
                            : tr('Fix with AI (claude -p)', 'AI で修正案を作る')}
                        </span>
                      </button>
                    )}

                    {(selectedRule.status === 'fail' || selectedRule.status === 'unknown') && (
                      <button
                        onClick={() => void handleCopyRulePrompt(selectedRule.id)}
                        className="px-2.5 py-1.5 rounded-lg bg-[#151e30] hover:bg-[#1e2a42] border border-[#283552] text-xs text-slate-200 flex items-center gap-1.5 transition"
                      >
                        {copiedRulePrompt ? (
                          <Check className="w-3.5 h-3.5 text-emerald-400" />
                        ) : (
                          <Copy className="w-3.5 h-3.5 text-indigo-300" />
                        )}
                        <span>
                          {copiedRulePrompt
                            ? tr('Copied!', 'コピー完了')
                            : tr('Copy Rule Prompt', 'このルールの修正プロンプト')}
                        </span>
                      </button>
                    )}

                    {selectedRule.studio_view && (
                      <button
                        onClick={() => onJumpToView(selectedRule.studio_view as StudioView)}
                        className="px-2.5 py-1.5 rounded-lg bg-[#151e30] hover:bg-[#1e2a42] border border-[#283552] text-xs text-indigo-200 flex items-center gap-1.5 transition"
                      >
                        <ArrowUpRight className="w-3.5 h-3.5 text-indigo-400" />
                        <span>
                          {tr('Open in', '開く:')}{' '}
                          {locale === 'ja'
                            ? STUDIO_VIEW_LABELS[selectedRule.studio_view]?.ja
                            : STUDIO_VIEW_LABELS[selectedRule.studio_view]?.en}
                        </span>
                      </button>
                    )}

                    <button
                      onClick={() => void handleToggleExplain()}
                      className={`px-2.5 py-1.5 rounded-lg border text-xs flex items-center gap-1.5 transition ${
                        explainOpen
                          ? 'bg-indigo-500/15 border-indigo-400/45 text-indigo-200'
                          : 'bg-[#121826] border-[#222d44] text-slate-300 hover:text-white'
                      }`}
                    >
                      <BookOpen className="w-3.5 h-3.5" />
                      <span>{tr('Rule Reference', '判定条件リファレンス')}</span>
                      {explainOpen ? (
                        <ChevronUp className="w-3 h-3" />
                      ) : (
                        <ChevronDown className="w-3 h-3" />
                      )}
                    </button>
                  </div>

                  {/* AI 修正案（claude -p）の結果パネル */}
                  {aiFixes[selectedRule.id] && (
                    <DoctorAiFixPanel
                      result={aiFixes[selectedRule.id]}
                      locale={locale}
                      onShowDiff={onStagePlan}
                      onCopy={(text, label) => void handleCopyManualSuggestion(text, label)}
                      onClose={() =>
                        setAiFixes((prev) => {
                          const next = { ...prev };
                          delete next[selectedRule.id];
                          return next;
                        })
                      }
                    />
                  )}

                  {/* オフライン判定条件リファレンス（harness explain） */}
                  {explainOpen && (
                    <div className="rounded-lg border border-[#232f48] bg-[#0a0e17] p-3 space-y-2">
                      {explainLoading ? (
                        <div className="text-xs text-slate-400">
                          {tr('Loading rule reference…', '判定条件を読み込み中…')}
                        </div>
                      ) : explanation ? (
                        <>
                          <div className="flex items-center justify-between gap-2">
                            <span className="text-[11px] font-medium text-indigo-300 flex items-center gap-1">
                              <Info className="w-3.5 h-3.5" />
                              {tr('Bundled offline reference (harness explain)', '同梱オフライン解説（harness explain）')}
                            </span>
                            <a
                              href={locale === 'ja' ? explanation.docs_url_ja : explanation.docs_url_en}
                              target="_blank"
                              rel="noreferrer"
                              className="text-[11px] text-sky-300 hover:text-sky-200 flex items-center gap-1"
                            >
                              <span>{tr('Full Docs (GitHub)', '公式ドキュメント')}</span>
                              <ExternalLink className="w-3 h-3" />
                            </a>
                          </div>
                          <pre className="text-[11.5px] font-mono text-slate-300 whitespace-pre-wrap break-words leading-relaxed max-h-48 overflow-y-auto">
                            {explanation.detail_markdown}
                          </pre>
                        </>
                      ) : null}
                    </div>
                  )}

                  {/* 根拠（Evidence）ファイル・行チップ */}
                  {selectedRule.evidence.length > 0 && (
                    <div className="space-y-1.5">
                      <div className="text-[10.5px] font-medium text-slate-400 uppercase tracking-wider">
                        {tr('Evidence Locations', '診断根拠')} ({selectedRule.evidence.length})
                      </div>
                      <div className="flex flex-wrap gap-1.5">
                        {selectedRule.evidence.map((ev, idx) => {
                          const isCurrent =
                            activeEvidence?.path === ev.path &&
                            activeEvidence?.line === ev.line &&
                            activeEvidence?.field === ev.field;
                          return (
                            <button
                              key={`${ev.path}-${ev.line ?? ''}-${ev.field ?? ''}-${idx}`}
                              onClick={() => setActiveEvidence(ev)}
                              className={`px-2.5 py-1 rounded-md border font-mono text-[11px] flex items-center gap-1.5 transition ${
                                isCurrent
                                  ? 'bg-indigo-600/25 border-indigo-400/60 text-indigo-100'
                                  : 'bg-[#121826] border-[#222d44] text-slate-300 hover:border-[#344669] hover:text-white'
                              }`}
                            >
                              <FileCode2 className="w-3 h-3 text-indigo-400 shrink-0" />
                              <span>
                                {ev.path}
                                {ev.line ? `:${ev.line}` : ''}
                              </span>
                              {ev.field && (
                                <span className="text-[10px] text-slate-400 bg-[#0b0f18] px-1.5 py-0.2 rounded">
                                  {ev.field}
                                </span>
                              )}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {/* 下部：埋め込み CodeMirror 6 証拠ファイルインスペクタ＆エディタ */}
              <div className="flex-1 min-h-0 flex flex-col overflow-hidden">
                {/* エディタツールバー */}
                <div className="px-3.5 py-2 border-b border-[#192030] bg-[#0b0f18] flex flex-wrap items-center justify-between gap-2 shrink-0">
                  <div className="flex items-center gap-2 min-w-0">
                    <FileCode2 className="w-3.5 h-3.5 text-indigo-400 shrink-0" />
                    <span className="font-mono text-xs text-slate-200 truncate">
                      {activeEvidence?.path ?? tr('No evidence file selected', '根拠ファイル未選択')}
                    </span>
                    {(activeEvidence?.line ?? fileView?.resolved_line) && (
                      <span className="px-1.5 py-0.5 rounded bg-indigo-500/20 text-indigo-200 font-mono text-[10px]">
                        L{activeEvidence?.line ?? fileView?.resolved_line}
                      </span>
                    )}
                    {fileView && (
                      <>
                        <span className="px-1.5 py-0.5 rounded bg-[#141c2c] text-[10px] font-mono text-slate-400">
                          {fileView.language}
                        </span>
                        {fileView.writable ? (
                          <span className="px-2 py-0.5 rounded-full bg-emerald-500/15 border border-emerald-500/35 text-[10px] text-emerald-300">
                            {tr('Editable · Harness Sandbox', '編集可 · Harness Sandbox')}
                          </span>
                        ) : (
                          <span
                            className="px-2 py-0.5 rounded-full bg-slate-800/80 border border-slate-700 text-[10px] text-slate-300 flex items-center gap-1"
                            title={tr(
                              'Outside the Harness Sandbox allowlist — opened read-only for safety',
                              'ハーネス安全境界外のファイルのため読み取り専用で表示しています',
                            )}
                          >
                            <Lock className="w-2.5 h-2.5" />
                            {tr('Read-Only Inspector', '読み取り専用')}
                          </span>
                        )}
                        {fileRelatedRuleCount > 1 && (
                          <span className="text-[10.5px] font-mono text-amber-300">
                            {tr(
                              `${fileRelatedRuleCount} findings in file`,
                              `このファイルに ${fileRelatedRuleCount} 件の指摘`,
                            )}
                          </span>
                        )}
                      </>
                    )}
                  </div>

                  <div className="flex items-center gap-1.5 shrink-0">
                    {fileView?.writable && dirty && (
                      <>
                        <span className="text-[10.5px] text-amber-300 font-medium mr-1">
                          ● {tr('Unsaved', '未保存')}
                        </span>
                        <button
                          onClick={() => setFileDraft(fileView.content)}
                          className="px-2 py-1 rounded bg-[#141c2c] hover:bg-[#1e2a40] text-[11px] text-slate-300 flex items-center gap-1"
                        >
                          <RotateCcw className="w-3 h-3" />
                          {tr('Revert', '戻す')}
                        </button>
                      </>
                    )}
                    {fileView?.writable && fileView.exists && (
                      <button
                        onClick={() => void handlePreviewFileDiff()}
                        disabled={!dirty}
                        className="px-2.5 py-1 rounded-md bg-indigo-600 hover:bg-indigo-500 disabled:opacity-35 text-[11px] font-medium text-white flex items-center gap-1.5 transition"
                      >
                        <FileDiff className="w-3 h-3" />
                        <span>{tr('Preview Diff (⌘S)', '差分を確認 (⌘S)')}</span>
                      </button>
                    )}
                    <button
                      onClick={() => setEditorExpanded((v) => !v)}
                      className="p-1 rounded hover:bg-[#182134] text-slate-400 hover:text-slate-100"
                      title={
                        editorExpanded
                          ? tr('Restore split view', '分割表示に戻す')
                          : tr('Maximize editor', 'エディタを最大化')
                      }
                    >
                      {editorExpanded ? (
                        <Minimize2 className="w-3.5 h-3.5" />
                      ) : (
                        <Maximize2 className="w-3.5 h-3.5" />
                      )}
                    </button>
                  </div>
                </div>

                {/* コード本体 */}
                <div className="flex-1 min-h-0 overflow-hidden relative">
                  {fileLoading ? (
                    <div className="h-full flex items-center justify-center text-xs text-slate-400">
                      {tr('Loading file…', 'ファイルを読み込み中…')}
                    </div>
                  ) : fileError ? (
                    <div className="h-full flex flex-col items-center justify-center p-6 text-center gap-2">
                      <Lock className="w-6 h-6 text-amber-400/80" />
                      <div className="text-xs font-medium text-amber-200">{fileError}</div>
                    </div>
                  ) : !fileView ? (
                    <div className="h-full flex flex-col items-center justify-center p-6 text-center gap-2.5 text-slate-400">
                      <FileCode2 className="w-7 h-7 text-slate-600" />
                      <p className="text-xs max-w-md">
                        {selectedRule.quick_fix
                          ? tr(
                              'This rule has no existing file to inspect yet. Use the Quick Fix button above to scaffold it with a safe Diff preview.',
                              'このルールはまだ対象ファイルが存在しません。上の Quick Fix ボタンから安全に Diff プレビュー付きで雛形を生成できます。',
                            )
                          : tr(
                              'No source file is attached to this rule. Check the recommendation above or copy the AI Fix Prompt.',
                              'このルールには参照ファイルが紐付いていません。上の改善案または AI 修正プロンプトを利用してください。',
                            )}
                      </p>
                      <div className="flex flex-wrap items-center justify-center gap-2">
                        {selectedRule.quick_fix && (
                          <button
                            onClick={() => void handleQuickFix(selectedRule.id)}
                            className="px-3 py-1.5 rounded-lg bg-emerald-600 hover:bg-emerald-500 text-xs font-medium text-white flex items-center gap-1.5"
                          >
                            <Save className="w-3.5 h-3.5" />
                            {locale === 'ja'
                              ? selectedRule.quick_fix.label_ja
                              : selectedRule.quick_fix.label_en}
                          </button>
                        )}
                        {(selectedRule.status === 'fail' || selectedRule.status === 'unknown') && (
                          <button
                            onClick={() => void handleAiFix(selectedRule.id)}
                            disabled={
                              aiFixingRule !== null ||
                              fixingRule !== null ||
                              claudeAvailable === false
                            }
                            className="px-3 py-1.5 rounded-lg bg-violet-600/90 hover:bg-violet-500 disabled:opacity-45 text-xs font-medium text-white flex items-center gap-1.5"
                          >
                            {aiFixingRule === selectedRule.id ? (
                              <Loader2 className="w-3.5 h-3.5 animate-spin" />
                            ) : (
                              <Sparkles className="w-3.5 h-3.5" />
                            )}
                            {aiFixingRule === selectedRule.id
                              ? tr('Drafting AI fix…', 'AI が修正案を作成中…')
                              : tr('Fix with AI (claude -p)', 'AI で修正案を作る')}
                          </button>
                        )}
                      </div>
                    </div>
                  ) : !fileView.exists ? (
                    <div className="h-full flex flex-col items-center justify-center p-6 text-center gap-2 text-slate-400">
                      <FileCode2 className="w-7 h-7 text-slate-600" />
                      <div className="text-xs text-slate-200 font-mono">{fileView.path}</div>
                      <p className="text-xs max-w-md">
                        {tr(
                          'File does not exist yet in this repository.',
                          'このファイルはリポジトリ内にまだ存在しません。',
                        )}
                      </p>
                    </div>
                  ) : (
                    <DoctorCodeEditor
                      value={fileDraft}
                      language={fileView.language}
                      readOnly={!fileView.writable}
                      focusLine={activeEvidence?.line ?? fileView.resolved_line ?? null}
                      markers={fileMarkers}
                      onChange={fileView.writable ? setFileDraft : undefined}
                      onSave={fileView.writable ? () => void handlePreviewFileDiff() : undefined}
                    />
                  )}
                </div>
              </div>
            </>
          )}
        </section>
      </div>

      {/* エクスポート & CI 連携モーダル */}
      <DoctorExportModal
        open={exportOpen}
        onClose={() => setExportOpen(false)}
        diagnoseReq={diagnoseReq}
        initialTab={exportInitialTab}
      />
    </div>
  );
}

interface DoctorAiFixPanelProps {
  result: DoctorAiFixResult;
  locale: 'ja' | 'en';
  onShowDiff: (plan: TransactionPlan) => void;
  onCopy: (text: string, label: string) => void;
  onClose: () => void;
}

/** Harness Doctor の AI 修正案結果（Diff 対象・変更不要の理由・手動で適用する提案）を表示する。 */
function DoctorAiFixPanel({ result, locale, onShowDiff, onCopy, onClose }: DoctorAiFixPanelProps) {
  const tr = (en: string, ja: string) => (locale === 'ja' ? ja : en);
  const plan = result.plan;

  return (
    <div className="rounded-lg border border-violet-500/35 bg-violet-500/8 p-3 space-y-2.5">
      <div className="flex items-start justify-between gap-2">
        <div className="text-[11px] font-semibold text-violet-200 flex items-center gap-1.5">
          <Sparkles className="w-3.5 h-3.5 shrink-0" />
          <span>{tr('AI Fix Proposal', 'AI 修正案')}</span>
          <span className="font-normal text-slate-400">
            （{result.model} / {new Date(result.generated_at).toLocaleString()}）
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
        <p className="text-xs leading-relaxed text-slate-200 whitespace-pre-wrap">
          {result.summary}
        </p>
      )}

      {result.no_change_reason && (
        <div className="rounded-md border border-amber-500/30 bg-amber-500/10 px-2.5 py-2 text-xs text-amber-200 whitespace-pre-wrap">
          {tr('No change needed: ', '変更不要と判断: ')}
          {result.no_change_reason}
        </div>
      )}

      {plan && (
        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <span className="text-[11px] font-semibold text-slate-300">
              {tr(
                `Applicable Diff changes (${plan.changes.length})`,
                `Diff で適用できる変更（${plan.changes.length} 件）`,
              )}
            </span>
            <button
              type="button"
              onClick={() => onShowDiff(plan)}
              className="inline-flex items-center gap-1 rounded-md bg-violet-600/85 hover:bg-violet-500 px-2.5 py-1 text-[11px] font-semibold text-white transition"
            >
              <FileDiff className="w-3 h-3" />
              {tr('View Diff', 'Diff を表示')}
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
        </div>
      )}

      {result.manual_suggestions.length > 0 && (
        <div className="space-y-2">
          <div className="text-[11px] font-semibold text-slate-300">
            {tr(
              'Manual suggestions (outside Harness Sandbox)',
              '手動で適用する提案（Diff の対象外）',
            )}
          </div>
          {result.manual_suggestions.map((m, idx) => (
            <div
              key={`${m.rel_path}-${idx}`}
              className="rounded-md border border-[#1d273b] bg-[#0b101b] p-2.5 space-y-1.5"
            >
              <div className="flex items-center justify-between gap-2">
                <span className="font-mono text-[11px] text-slate-200 break-all">
                  {m.rel_path || tr('(no path specified)', '(パス指定なし)')}
                </span>
                <button
                  type="button"
                  onClick={() => onCopy(m.content, m.rel_path || tr('suggestion', '提案'))}
                  className="inline-flex shrink-0 items-center gap-1 text-[11px] text-indigo-300 hover:text-indigo-200"
                >
                  <ClipboardCopy className="w-3 h-3" />
                  {tr('Copy', 'コピー')}
                </button>
              </div>
              {m.blocked_reason && (
                <div className="text-[11px] text-rose-300">
                  {tr('Not included in Diff: ', 'Diff にしなかった理由: ')}
                  {m.blocked_reason}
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
