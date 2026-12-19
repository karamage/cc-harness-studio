import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertCircle,
  ArrowLeft,
  BookOpen,
  CheckCircle2,
  ClipboardCheck,
  Eraser,
  Lock,
  Plus,
  Printer,
  ShieldAlert,
  Trash2,
} from 'lucide-react';
import {
  MAX_PR_CASES,
  MIN_PR_CASES,
  addPrCase,
  createBlankDiagnosis,
  createInvoiceCsvSample,
  enforceAgreementGuard,
  evaluateDiagnosis,
  hasAnyInput,
  removePrCase,
  scopeLabel,
  textOrUnverified,
  verificationStatusLabel,
  type PrCaseEntry,
  type PrCaseScope,
  type ReviewDiagnosisDraft,
  type VerificationRunStatus,
} from './model';
import { PrintSheet } from './PrintSheet';

const PR_SCOPE_OPTIONS: Array<{ value: PrCaseScope; label: string }> = [
  { value: 'unknown', label: '未確認' },
  { value: 'manual_checked', label: '対象（手確認あり）' },
  { value: 'no_manual_check', label: '対象（手確認なし）' },
  { value: 'excluded', label: '合意した対象外' },
];

export interface ReviewFocusRequest {
  targetId: string;
  nonce: number;
}

export interface ReviewWorkspaceProps {
  /** 独立ページ (`review.html`) か、Studio 統合ビュー (`?view=review`) か */
  mode: 'standalone' | 'studio';
  draft: ReviewDiagnosisDraft;
  sessionKey: number;
  previewMode: boolean;
  onDraftChange: (updater: (prev: ReviewDiagnosisDraft) => ReviewDiagnosisDraft) => void;
  onResetDraft: (next: ReviewDiagnosisDraft) => void;
  onPreviewModeChange: (preview: boolean) => void;
  /** コンソール等から特定の未記入欄やセクションへ移動するための要求 */
  focusRequest?: ReviewFocusRequest | null;
  /** Studio 統合時にコンソールへ戻る操作 */
  onBackToConsole?: () => void;
}

/** 独立ページと Studio 統合ビューで共通利用する PR レビュー診断フォーム＆印刷プレビュー。 */
export function ReviewWorkspace({
  mode,
  draft,
  sessionKey,
  previewMode,
  onDraftChange,
  onResetDraft,
  onPreviewModeChange,
  focusRequest,
  onBackToConsole,
}: ReviewWorkspaceProps) {
  const [pendingAction, setPendingAction] = useState<'load_sample' | 'clear' | null>(null);
  const [highlightedId, setHighlightedId] = useState<string | null>(null);
  const handledFocusNonce = useRef<number | null>(null);

  const evaluation = useMemo(() => evaluateDiagnosis(draft), [draft]);

  const updateDraft = (updater: (prev: ReviewDiagnosisDraft) => ReviewDiagnosisDraft) => {
    onDraftChange((prev) => enforceAgreementGuard(updater(prev)));
  };

  const updatePrCase = (index: number, patch: Partial<PrCaseEntry>) => {
    updateDraft((prev) => ({
      ...prev,
      prCases: prev.prCases.map((item, i) => (i === index ? { ...item, ...patch } : item)),
    }));
  };

  const executeSwitch = (action: 'load_sample' | 'clear') => {
    const next = action === 'load_sample' ? createInvoiceCsvSample() : createBlankDiagnosis();
    onResetDraft(next);
    onPreviewModeChange(false);
    setPendingAction(null);
  };

  const requestSwitch = (action: 'load_sample' | 'clear') => {
    // 手入力の未保存内容がある場合のみ確認を挟む（架空例や空欄からの切替は即座に実行）
    if (!draft.isSample && hasAnyInput(draft)) {
      setPendingAction(action);
      return;
    }
    executeSwitch(action);
  };

  const focusField = (fieldId: string) => {
    const el = document.getElementById(fieldId);
    if (!el) return;
    el.scrollIntoView({ behavior: 'smooth', block: 'center' });
    setHighlightedId(fieldId);
    window.setTimeout(() => {
      setHighlightedId((cur) => (cur === fieldId ? null : cur));
    }, 1800);
    if (
      el instanceof HTMLInputElement ||
      el instanceof HTMLTextAreaElement ||
      el instanceof HTMLSelectElement
    ) {
      el.focus();
      return;
    }
    const firstControl = el.querySelector<HTMLElement>('input, textarea, select, button');
    firstControl?.focus();
  };

  useEffect(() => {
    if (!focusRequest?.targetId || handledFocusNonce.current === focusRequest.nonce) return;
    if (previewMode) {
      onPreviewModeChange(false);
      return;
    }
    handledFocusNonce.current = focusRequest.nonce;
    const timer = window.setTimeout(() => {
      focusField(focusRequest.targetId);
    }, 30);
    return () => window.clearTimeout(timer);
  }, [focusRequest, previewMode, onPreviewModeChange]);

  if (previewMode) {
    return (
      <PrintSheet
        key={`print-${sessionKey}`}
        mode={mode}
        draft={draft}
        onBack={() => onPreviewModeChange(false)}
      />
    );
  }

  const statusTone =
    evaluation.status === 'incomplete'
      ? 'border-amber-200 bg-amber-50 text-amber-900'
      : evaluation.status === 'ready_unagreed'
      ? 'border-sky-200 bg-sky-50 text-sky-900'
      : 'border-emerald-200 bg-emerald-50 text-emerald-900';

  const isStudio = mode === 'studio';

  return (
    <div
      className={`review-surface bg-slate-50 text-slate-900 ${
        isStudio ? 'h-full overflow-y-auto' : 'min-h-screen'
      }`}
    >
      {/* 上部バー（独立版では画面共有に不要な情報を出さず、統合版では送信・保存しない旨を明記） */}
      <header className="no-print sticky top-0 z-20 border-b border-slate-200 bg-white/95 backdrop-blur">
        <div className="mx-auto flex max-w-5xl flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-6">
          <div className="flex flex-wrap items-center gap-2.5">
            {isStudio && onBackToConsole && (
              <button
                type="button"
                onClick={onBackToConsole}
                className="inline-flex items-center gap-1 rounded-lg border border-slate-300 bg-white px-2.5 py-1 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
              >
                <ArrowLeft className="h-3.5 w-3.5" />
                コンソール
              </button>
            )}
            <div className="flex items-center gap-2">
              <ClipboardCheck className="h-5 w-5 text-indigo-600" />
              <h1 className="text-base font-bold tracking-tight text-slate-950">PRレビュー診断</h1>
            </div>
            <span
              className="inline-flex items-center gap-1 rounded-full border border-slate-200 bg-slate-100 px-2.5 py-0.5 text-[11px] font-medium text-slate-700"
              title={
                isStudio
                  ? 'PR診断の入力内容は同じリポジトリの画面移動中だけメモリに保持します。API・AI・ログ・永続ストレージ・Autoには渡さず、再読込やリポジトリ切替で消去されます。'
                  : 'リポジトリ非接続・API/WebSocket通信なし・ブラウザ保存なし。再読込または消去で入力内容はすべて消えます。'
              }
            >
              <Lock className="h-3 w-3 text-slate-500" />
              {isStudio ? 'PR入力は送信・自動保存しません' : '手入力・自動保存なし'}
            </span>
            {isStudio && (
              <span className="text-[11px] text-slate-500">
                再読込・リポジトリ切替で消去
              </span>
            )}
            {draft.isSample && (
              <span className="rounded-full border border-indigo-200 bg-indigo-50 px-2.5 py-0.5 text-[11px] font-semibold text-indigo-700">
                架空の記入例を表示中
              </span>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => requestSwitch('load_sample')}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
            >
              <BookOpen className="h-3.5 w-3.5 text-indigo-600" />
              架空例を開く
            </button>
            <button
              type="button"
              onClick={() => requestSwitch('clear')}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:border-rose-300 hover:bg-rose-50 hover:text-rose-700"
            >
              <Eraser className="h-3.5 w-3.5" />
              内容を消去
            </button>
            <button
              type="button"
              onClick={() => onPreviewModeChange(true)}
              className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800"
            >
              <Printer className="h-3.5 w-3.5" />
              印刷前に確認
            </button>
          </div>
        </div>
      </header>

      {/* 切替・消去の確認バナー（手入力の誤消去を防ぎつつ、確定後は完全に前の内容を消す） */}
      {pendingAction && (
        <div className="no-print border-b border-amber-200 bg-amber-50">
          <div className="mx-auto flex max-w-5xl flex-wrap items-center justify-between gap-3 px-4 py-2.5 text-xs text-amber-950 sm:px-6">
            <div className="flex items-center gap-2">
              <ShieldAlert className="h-4 w-4 shrink-0 text-amber-700" />
              <span>
                {pendingAction === 'load_sample'
                  ? '現在入力している内容をすべて消去し、架空の記入例へ切り替えますか？'
                  : '現在入力している内容をすべて消去して空の診断書に戻しますか？'}
              </span>
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() => setPendingAction(null)}
                className="rounded-md border border-amber-300 bg-white px-2.5 py-1 font-medium text-amber-900 hover:bg-amber-100"
              >
                キャンセル
              </button>
              <button
                type="button"
                onClick={() => executeSwitch(pendingAction)}
                className="rounded-md bg-amber-700 px-2.5 py-1 font-semibold text-white hover:bg-amber-800"
              >
                {pendingAction === 'load_sample' ? '消去して架空例を開く' : 'すべて消去する'}
              </button>
            </div>
          </div>
        </div>
      )}

      {/* 本体：上から順に埋める1画面ワークシート */}
      <main key={sessionKey} className="mx-auto max-w-5xl space-y-5 px-4 py-6 sm:px-6">
        <form autoComplete="off" onSubmit={(e) => e.preventDefault()} className="space-y-5">
          {/* 1. 今回やめたい操作・基本情報 */}
          <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-xs space-y-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="text-sm font-bold text-slate-900">1. 今回やめたい操作</h2>
                <p className="text-xs text-slate-500">
                  シニアが毎回手で確かめる条件を1つに絞ります。原文ログや機密データは入力せず、別名で記入してください。
                </p>
              </div>
              <span className={`rounded-full border px-2.5 py-0.5 text-xs font-semibold ${statusTone}`}>
                {evaluation.statusLabel}
              </span>
            </div>

            <div className="space-y-3">
              <div>
                <label
                  htmlFor="field-stop-manual-action"
                  className="mb-1 block text-xs font-semibold text-slate-700"
                >
                  今回やめたい操作 <span className="text-rose-600">*</span>
                </label>
                <input
                  id="field-stop-manual-action"
                  type="text"
                  value={draft.stopManualAction}
                  onChange={(e) => updateDraft((p) => ({ ...p, stopManualAction: e.target.value }))}
                  placeholder="例：取消済み請求を除いた合計を電卓で確認する"
                  className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none focus:ring-2 focus:ring-indigo-500/20"
                />
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 lg:grid-cols-4">
                <div className="sm:col-span-2">
                  <label htmlFor="field-headline" className="mb-1 block text-xs font-medium text-slate-600">
                    診断書の見出し（任意・空なら上の操作を使用）
                  </label>
                  <input
                    id="field-headline"
                    type="text"
                    value={draft.headline}
                    onChange={(e) => updateDraft((p) => ({ ...p, headline: e.target.value }))}
                    placeholder="例：請求CSVの取消分を合計から除く"
                    className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label htmlFor="field-team-alias" className="mb-1 block text-xs font-medium text-slate-600">
                    チーム／対象の別名
                  </label>
                  <input
                    id="field-team-alias"
                    type="text"
                    value={draft.teamAlias}
                    onChange={(e) => updateDraft((p) => ({ ...p, teamAlias: e.target.value }))}
                    placeholder="例：請求チーム／請求API"
                    className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label htmlFor="field-spec-reviewers" className="mb-1 block text-xs font-medium text-slate-600">
                    仕様の確認者（役割）
                  </label>
                  <input
                    id="field-spec-reviewers"
                    type="text"
                    value={draft.specReviewers}
                    onChange={(e) => updateDraft((p) => ({ ...p, specReviewers: e.target.value }))}
                    placeholder="例：経理担当とテックリード"
                    className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-4">
                <div>
                  <label htmlFor="field-meeting-date" className="mb-1 block text-xs font-medium text-slate-600">
                    面談日（任意）
                  </label>
                  <input
                    id="field-meeting-date"
                    type="text"
                    value={draft.meetingDate}
                    onChange={(e) => updateDraft((p) => ({ ...p, meetingDate: e.target.value }))}
                    placeholder="例：2026-12-22"
                    className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div>
                  <label htmlFor="field-monthly-count" className="mb-1 block text-xs font-medium text-slate-600">
                    月間の対象PR件数（空なら未集計）
                  </label>
                  <input
                    id="field-monthly-count"
                    type="text"
                    value={draft.monthlyPrCount}
                    onChange={(e) => updateDraft((p) => ({ ...p, monthlyPrCount: e.target.value }))}
                    placeholder="例：約10件／月"
                    className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
                <div className="sm:col-span-2">
                  <label htmlFor="field-missed-impact" className="mb-1 block text-xs font-medium text-slate-600">
                    見落としたときの影響・懸念
                  </label>
                  <input
                    id="field-missed-impact"
                    type="text"
                    value={draft.missedImpact}
                    onChange={(e) => updateDraft((p) => ({ ...p, missedImpact: e.target.value }))}
                    placeholder="例：取消行が消えていても請求額が過大になる心配があった"
                    className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                </div>
              </div>
            </div>
          </section>

          {/* 2. 過去のPR比較（1〜3件・未記入は未確認・4件目は追加しない） */}
          <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-xs space-y-4">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <h2 className="text-sm font-bold text-slate-900">
                  2. 過去のPR比較（{draft.prCases.length} / {MAX_PR_CASES}件）
                </h2>
                <p className="text-xs text-slate-500">
                  直近のPRを最大3件まで並べます。未記入の欄は「未確認」として扱い、記録がない理由や実行有無は推測しません。
                </p>
              </div>
              <button
                type="button"
                onClick={() => updateDraft((p) => ({ ...p, prCases: addPrCase(p.prCases) }))}
                disabled={draft.prCases.length >= MAX_PR_CASES}
                className="inline-flex items-center gap-1 rounded-lg border border-slate-300 bg-white px-2.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50 disabled:cursor-not-allowed disabled:bg-slate-100 disabled:text-slate-400"
              >
                <Plus className="h-3.5 w-3.5" />
                {draft.prCases.length >= MAX_PR_CASES ? '最大3件まで' : 'PRを追加'}
              </button>
            </div>

            <div className="space-y-3">
              {draft.prCases.map((pr, idx) => (
                <div
                  key={pr.slot}
                  className="rounded-lg border border-slate-200 bg-slate-50/60 p-3.5 space-y-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="inline-flex h-6 w-6 items-center justify-center rounded-md bg-slate-900 text-xs font-bold text-white">
                        {pr.slot}
                      </span>
                      <input
                        id={`field-pr-${idx}-title`}
                        type="text"
                        value={pr.title}
                        onChange={(e) => updatePrCase(idx, { title: e.target.value })}
                        placeholder="PRの別名・変更内容（例：明細の抽出）"
                        className="w-56 rounded-md border border-slate-300 bg-white px-2.5 py-1 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none sm:w-64"
                      />
                      <select
                        aria-label={`PR ${pr.slot} の区分`}
                        value={pr.scope}
                        onChange={(e) =>
                          updatePrCase(idx, { scope: e.target.value as PrCaseScope })
                        }
                        className="rounded-md border border-slate-300 bg-white px-2 py-1 text-xs text-slate-700 focus:border-indigo-500 focus:outline-none"
                      >
                        {PR_SCOPE_OPTIONS.map((opt) => (
                          <option key={opt.value} value={opt.value}>
                            {opt.label}
                          </option>
                        ))}
                      </select>
                    </div>

                    {draft.prCases.length > MIN_PR_CASES && (
                      <button
                        type="button"
                        onClick={() =>
                          updateDraft((p) => ({ ...p, prCases: removePrCase(p.prCases, idx) }))
                        }
                        className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs text-slate-500 transition hover:bg-rose-50 hover:text-rose-700"
                      >
                        <Trash2 className="h-3.5 w-3.5" />
                        削除
                      </button>
                    )}
                  </div>

                  <div className="grid grid-cols-1 gap-3 md:grid-cols-3">
                    <div>
                      <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                        設定上の検査
                        <span className="ml-1 font-normal text-slate-400">
                          （未記入→{textOrUnverified(pr.configuredCheck) === '未確認' ? '未確認' : '記入済み'}）
                        </span>
                      </label>
                      <textarea
                        rows={2}
                        value={pr.configuredCheck}
                        onChange={(e) => updatePrCase(idx, { configuredCheck: e.target.value })}
                        placeholder="例：CSVテスト／文書のみは除外"
                        className="w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                      />
                    </div>

                    <div>
                      <label className="mb-1 block text-[11px] font-semibold text-slate-600">
                        その版（対象コミット）で見えた結果
                      </label>
                      <textarea
                        rows={2}
                        value={pr.observedResult}
                        onChange={(e) => updatePrCase(idx, { observedResult: e.target.value })}
                        placeholder="例：個別結果に列名・件数の成功を確認。金額の記録なし"
                        className="w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                      />
                    </div>

                    <div className="space-y-1.5">
                      <label className="block text-[11px] font-semibold text-slate-600">
                        人が補った作業・実作業分
                      </label>
                      <textarea
                        rows={2}
                        value={pr.manualWorkNote}
                        onChange={(e) => updatePrCase(idx, { manualWorkNote: e.target.value })}
                        placeholder="例：作成者がデータ準備5分、レビューで手計算15分"
                        className="w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                      />
                      <div className="grid grid-cols-3 gap-1.5">
                        <input
                          type="text"
                          inputMode="decimal"
                          value={pr.authorMinutes}
                          onChange={(e) => updatePrCase(idx, { authorMinutes: e.target.value })}
                          placeholder="作成者(分)"
                          aria-label={`PR ${pr.slot} 作成者の実作業分`}
                          className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                        />
                        <input
                          type="text"
                          inputMode="decimal"
                          value={pr.reviewerMinutes}
                          onChange={(e) => updatePrCase(idx, { reviewerMinutes: e.target.value })}
                          placeholder="レビュー(分)"
                          aria-label={`PR ${pr.slot} レビュアーの実作業分`}
                          className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                        />
                        <input
                          type="text"
                          value={pr.waitTimeNote}
                          onChange={(e) => updatePrCase(idx, { waitTimeNote: e.target.value })}
                          placeholder="待ち時間(別記)"
                          aria-label={`PR ${pr.slot} 待ち時間（別記）`}
                          className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                        />
                      </div>
                    </div>
                  </div>
                </div>
              ))}
            </div>

            <div className="flex flex-wrap items-center gap-x-5 gap-y-1 rounded-lg bg-slate-50 px-3 py-2 text-xs text-slate-600">
              <span>
                記入済み: <strong className="text-slate-900">{evaluation.filledPrCount}件</strong> / {draft.prCases.length}件
              </span>
              <span>
                手確認あり: <strong className="text-slate-900">{evaluation.manualCheckedCount}件</strong>
              </span>
              <span>
                対象外: <strong className="text-slate-900">{evaluation.excludedCount}件</strong>
              </span>
              {(evaluation.totalAuthorMinutes !== null || evaluation.totalReviewerMinutes !== null) && (
                <span>
                  実作業合計（待ち時間除く）:{' '}
                  <strong className="text-slate-900">
                    作成者 {evaluation.totalAuthorMinutes ?? 0}分 ／ レビュー {evaluation.totalReviewerMinutes ?? 0}分
                  </strong>
                </span>
              )}
              <span className="text-[11px] text-slate-400">
                区分サマリ: {draft.prCases.map((p) => `${p.slot}=${scopeLabel(p.scope)}`).join(' / ')}
              </span>
            </div>
          </section>

          {/* 3. 次の検査（合意した仕様1条件 ＋ 検証状況） */}
          <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-xs space-y-4">
            <div>
              <h2 className="text-sm font-bold text-slate-900">3. 次の検査（1条件の仕様と検証状況）</h2>
              <p className="text-xs text-slate-500">
                入力と期待値を1組に絞り、指定テストの識別方法と、不具合版・修正版の検証状況を明記します。
              </p>
            </div>

            <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
              <div>
                <label htmlFor="field-spec-input" className="mb-1 block text-xs font-semibold text-slate-700">
                  最小の入力例 <span className="text-rose-600">*</span>
                </label>
                <textarea
                  id="field-spec-input"
                  rows={2}
                  value={draft.specInput}
                  onChange={(e) => updateDraft((p) => ({ ...p, specInput: e.target.value }))}
                  placeholder="例：同じ月に確定 A01 が1,000円、取消済み B02 が300円ある"
                  className="w-full rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div>
                <label htmlFor="field-spec-expected" className="mb-1 block text-xs font-semibold text-slate-700">
                  期待値（出力・判定値） <span className="text-rose-600">*</span>
                </label>
                <textarea
                  id="field-spec-expected"
                  rows={2}
                  value={draft.specExpected}
                  onChange={(e) => updateDraft((p) => ({ ...p, specExpected: e.target.value }))}
                  placeholder="例：CSVの明細IDは A01 だけ、合計は 1,000円"
                  className="w-full rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label htmlFor="field-spec-insufficient" className="mb-1 block text-xs font-medium text-slate-600">
                不十分な検査で見落とす誤り（任意）
              </label>
              <input
                id="field-spec-insufficient"
                type="text"
                value={draft.specInsufficientCheckNote}
                onChange={(e) =>
                  updateDraft((p) => ({ ...p, specInsufficientCheckNote: e.target.value }))
                }
                placeholder="例：行数が1でも、取消前に集計すると1,300円になり得る"
                className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
              <div>
                <label htmlFor="field-test-owner" className="mb-1 block text-xs font-semibold text-slate-700">
                  実装担当（役割） <span className="text-rose-600">*</span>
                </label>
                <input
                  id="field-test-owner"
                  type="text"
                  value={draft.testOwner}
                  onChange={(e) => updateDraft((p) => ({ ...p, testOwner: e.target.value }))}
                  placeholder="例：API担当"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div>
                <label htmlFor="field-test-name" className="mb-1 block text-xs font-semibold text-slate-700">
                  テスト名（識別子） <span className="text-rose-600">*</span>
                </label>
                <input
                  id="field-test-name"
                  type="text"
                  value={draft.testName}
                  onChange={(e) => updateDraft((p) => ({ ...p, testName: e.target.value }))}
                  placeholder="例：invoice-cancel-total"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 font-mono text-xs text-slate-900 placeholder:font-sans placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div>
                <label htmlFor="field-test-job" className="mb-1 block text-xs font-medium text-slate-600">
                  実行するジョブ（既存CI）
                </label>
                <input
                  id="field-test-job"
                  type="text"
                  value={draft.testJob}
                  onChange={(e) => updateDraft((p) => ({ ...p, testJob: e.target.value }))}
                  placeholder="例：既存のCSVジョブ"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label htmlFor="field-test-evidence-how" className="mb-1 block text-xs font-medium text-slate-600">
                対象コミットでこのテストが走ったと分かる記録の残し方
              </label>
              <input
                id="field-test-evidence-how"
                type="text"
                value={draft.testEvidenceHow}
                onChange={(e) => updateDraft((p) => ({ ...p, testEvidenceHow: e.target.value }))}
                placeholder="例：明細IDの一覧と合計を両方比較し、対象コミットの個別結果を残す"
                className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
              />
            </div>

            {/* 検証状況（不具合版・修正版） */}
            <div
              id="section-review-verification"
              className={`rounded-lg border p-3.5 space-y-3 transition ${
                highlightedId === 'section-review-verification'
                  ? 'border-indigo-400 bg-indigo-50/40 ring-2 ring-indigo-500/20'
                  : 'border-slate-200 bg-slate-50/70'
              }`}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="text-xs font-semibold text-slate-800">検証状況（不具合版 ／ 修正版）</div>
                <span className="text-[11px] text-slate-500">
                  初回診断では「未実行」のまま記載できます。起動失敗や実行0件は再現成功に含めません。
                </span>
              </div>

              <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
                {/* 不具合版 */}
                <div className="rounded-lg border border-slate-200 bg-white p-3 space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold text-slate-900">不具合版</span>
                    <select
                      aria-label="不具合版の検証状況"
                      value={draft.buggyCheck.status}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          buggyCheck: {
                            ...p.buggyCheck,
                            status: e.target.value as VerificationRunStatus,
                          },
                        }))
                      }
                      className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] font-medium text-slate-800 focus:border-indigo-500 focus:outline-none"
                    >
                      <option value="not_run">{verificationStatusLabel('buggy', 'not_run')}</option>
                      <option value="observed_expected">
                        {verificationStatusLabel('buggy', 'observed_expected')}
                      </option>
                      <option value="unverified">
                        {verificationStatusLabel('buggy', 'unverified')}
                      </option>
                    </select>
                  </div>
                  <input
                    type="text"
                    value={draft.buggyCheck.goal}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        buggyCheck: { ...p.buggyCheck, goal: e.target.value },
                      }))
                    }
                    placeholder="例：合計が1,300円なら、期待した1,000円との差で失敗する"
                    className="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                  {draft.buggyCheck.status !== 'not_run' && (
                    <input
                      type="text"
                      value={draft.buggyCheck.evidenceNote}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          buggyCheck: { ...p.buggyCheck, evidenceNote: e.target.value },
                        }))
                      }
                      placeholder="結果の根拠メモ（観測値・実行記録の別名など）"
                      className="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                    />
                  )}
                </div>

                {/* 修正版 */}
                <div className="rounded-lg border border-slate-200 bg-white p-3 space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-bold text-slate-900">修正版</span>
                    <select
                      aria-label="修正版の検証状況"
                      value={draft.fixedCheck.status}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          fixedCheck: {
                            ...p.fixedCheck,
                            status: e.target.value as VerificationRunStatus,
                          },
                        }))
                      }
                      className="rounded border border-slate-300 bg-white px-2 py-1 text-[11px] font-medium text-slate-800 focus:border-indigo-500 focus:outline-none"
                    >
                      <option value="not_run">{verificationStatusLabel('fixed', 'not_run')}</option>
                      <option value="observed_expected">
                        {verificationStatusLabel('fixed', 'observed_expected')}
                      </option>
                      <option value="unverified">
                        {verificationStatusLabel('fixed', 'unverified')}
                      </option>
                    </select>
                  </div>
                  <input
                    type="text"
                    value={draft.fixedCheck.goal}
                    onChange={(e) =>
                      updateDraft((p) => ({
                        ...p,
                        fixedCheck: { ...p.fixedCheck, goal: e.target.value },
                      }))
                    }
                    placeholder="例：明細がA01だけで、合計1,000円に一致する"
                    className="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                  />
                  {draft.fixedCheck.status !== 'not_run' && (
                    <input
                      type="text"
                      value={draft.fixedCheck.evidenceNote}
                      onChange={(e) =>
                        updateDraft((p) => ({
                          ...p,
                          fixedCheck: { ...p.fixedCheck, evidenceNote: e.target.value },
                        }))
                      }
                      placeholder="結果の根拠メモ（観測値・実行記録の別名など）"
                      className="w-full rounded border border-slate-300 px-2.5 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                    />
                  )}
                </div>
              </div>
            </div>
          </section>

          {/* 4. 人に残す判断（例外） */}
          <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-xs space-y-3">
            <div>
              <h2 className="text-sm font-bold text-slate-900">4. 人に残す判断（例外）</h2>
              <p className="text-xs text-slate-500">
                今回のテスト範囲に含めない例外と、それを決める担当を明記します。
              </p>
            </div>

            <div>
              <label htmlFor="field-human-decision" className="mb-1 block text-xs font-semibold text-slate-700">
                未合意の例外・人に残す確認 <span className="text-rose-600">*</span>
              </label>
              <textarea
                id="field-human-decision"
                rows={2}
                value={draft.humanDecision}
                onChange={(e) => updateDraft((p) => ({ ...p, humanDecision: e.target.value }))}
                placeholder="例：月をまたぐ取消をどちらの月に反映するかは経理担当が決める。それまではこのケースを手で確認する"
                className="w-full rounded-lg border border-slate-300 px-3 py-2 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label
                  htmlFor="field-human-decision-owner"
                  className="mb-1 block text-xs font-semibold text-slate-700"
                >
                  決める人（例外の担当） <span className="text-rose-600">*</span>
                </label>
                <input
                  id="field-human-decision-owner"
                  type="text"
                  value={draft.humanDecisionOwner}
                  onChange={(e) =>
                    updateDraft((p) => ({ ...p, humanDecisionOwner: e.target.value }))
                  }
                  placeholder="例：経理担当"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div>
                <label
                  htmlFor="field-human-decision-when"
                  className="mb-1 block text-xs font-medium text-slate-600"
                >
                  決める時期・補足（任意）
                </label>
                <input
                  id="field-human-decision-when"
                  type="text"
                  value={draft.humanDecisionWhen}
                  onChange={(e) =>
                    updateDraft((p) => ({ ...p, humanDecisionWhen: e.target.value }))
                  }
                  placeholder="例：次回確認時まで手確認を維持"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>
          </section>

          {/* 5. 引き継ぎ */}
          <section className="rounded-xl border border-slate-200 bg-white p-5 shadow-xs space-y-3">
            <div>
              <h2 className="text-sm font-bold text-slate-900">5. 引き継ぎ（次のPRで誰が何を省けるか）</h2>
              <p className="text-xs text-slate-500">
                立ち会いなしの次のPRで、顧客が自力で結果を読み、手作業を省けるかを判断する条件を残します。
              </p>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label htmlFor="field-handoff-owner" className="mb-1 block text-xs font-semibold text-slate-700">
                  次のPRでの確認担当 <span className="text-rose-600">*</span>
                </label>
                <input
                  id="field-handoff-owner"
                  type="text"
                  value={draft.handoffOwner}
                  onChange={(e) => updateDraft((p) => ({ ...p, handoffOwner: e.target.value }))}
                  placeholder="例：テックリード"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div>
                <label htmlFor="field-handoff-target-pr" className="mb-1 block text-xs font-semibold text-slate-700">
                  次の対象PRまたは確認日 <span className="text-rose-600">*</span>
                </label>
                <input
                  id="field-handoff-target-pr"
                  type="text"
                  value={draft.handoffTargetPr}
                  onChange={(e) => updateDraft((p) => ({ ...p, handoffTargetPr: e.target.value }))}
                  placeholder="例：次の集計変更PR"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>

            <div>
              <label
                htmlFor="field-handoff-skip-condition"
                className="mb-1 block text-xs font-semibold text-slate-700"
              >
                手作業を省く条件（何が見えたら何をやめるか） <span className="text-rose-600">*</span>
              </label>
              <input
                id="field-handoff-skip-condition"
                type="text"
                value={draft.handoffSkipCondition}
                onChange={(e) =>
                  updateDraft((p) => ({ ...p, handoffSkipCondition: e.target.value }))
                }
                placeholder="例：対象コミットの個別結果が一致したら同月取消の手計算を省く"
                className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div>
                <label htmlFor="field-handoff-fallback" className="mb-1 block text-xs font-medium text-slate-600">
                  記録がない・不一致のときの対応
                </label>
                <input
                  id="field-handoff-fallback"
                  type="text"
                  value={draft.handoffFallbackAction}
                  onChange={(e) =>
                    updateDraft((p) => ({ ...p, handoffFallbackAction: e.target.value }))
                  }
                  placeholder="例：記録がなければ手計算を続け、CI担当が起動条件を調べる"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
              <div>
                <label htmlFor="field-handoff-record" className="mb-1 block text-xs font-medium text-slate-600">
                  記録先・残す項目
                </label>
                <input
                  id="field-handoff-record"
                  type="text"
                  value={draft.handoffRecordLocation}
                  onChange={(e) =>
                    updateDraft((p) => ({ ...p, handoffRecordLocation: e.target.value }))
                  }
                  placeholder="例：PRに省けた作業、残した理由、作成者とレビュアーの実作業分を記録"
                  className="w-full rounded-lg border border-slate-300 px-3 py-1.5 text-xs text-slate-900 placeholder:text-slate-400 focus:border-indigo-500 focus:outline-none"
                />
              </div>
            </div>
          </section>

          {/* 6. 不足チェックと合意確認（未合意のまま合意済みにさせない） */}
          <section
            id="section-review-agreement"
            className={`rounded-xl border bg-white p-5 shadow-xs space-y-4 transition ${
              highlightedId === 'section-review-agreement'
                ? 'border-indigo-400 ring-2 ring-indigo-500/20'
                : 'border-slate-200'
            }`}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-sm font-bold text-slate-900">6. 不足チェックと合意確認</h2>
              <span className={`rounded-full border px-2.5 py-0.5 text-xs font-semibold ${statusTone}`}>
                {evaluation.statusLabel}
              </span>
            </div>

            {evaluation.missing.length > 0 ? (
              <div className="rounded-lg border border-amber-200 bg-amber-50/70 p-3.5 space-y-2">
                <div className="flex items-center gap-1.5 text-xs font-semibold text-amber-900">
                  <AlertCircle className="h-4 w-4 shrink-0 text-amber-700" />
                  <span>
                    不足項目が {evaluation.missing.length} 件あるため、合意済みにできません
                  </span>
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {evaluation.missing.map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      onClick={() => focusField(m.fieldId)}
                      className="rounded-md border border-amber-300 bg-white px-2.5 py-1 text-xs font-medium text-amber-950 transition hover:bg-amber-100"
                    >
                      {m.label}
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              <div className="flex items-center gap-2 rounded-lg border border-emerald-200 bg-emerald-50/70 px-3.5 py-2.5 text-xs text-emerald-900">
                <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-700" />
                <span>
                  担当・期待値・例外・引き継ぎの必須項目が揃っています。関係者で確認できたら下の合意チェックを入れてください。
                </span>
              </div>
            )}

            <div className="flex flex-wrap items-center justify-between gap-4 border-t border-slate-100 pt-3">
              <label
                className={`flex items-start gap-2.5 text-xs ${
                  evaluation.canAgree ? 'cursor-pointer text-slate-800' : 'cursor-not-allowed text-slate-400'
                }`}
              >
                <input
                  type="checkbox"
                  checked={evaluation.effectiveAgreed}
                  disabled={!evaluation.canAgree}
                  onChange={(e) => updateDraft((p) => ({ ...p, agreed: e.target.checked }))}
                  className="mt-0.5 h-4 w-4 rounded border-slate-300 text-emerald-600 focus:ring-emerald-500 disabled:cursor-not-allowed"
                />
                <span>
                  <strong className="font-semibold">
                    仕様・例外の担当・次のPRでの判断条件を関係者で確認し、合意した
                  </strong>
                  <span className="block text-[11px] text-slate-500">
                    ※ テストが未実行の場合、合意済みになっても「テスト未実行」と明記されます。
                  </span>
                </span>
              </label>

              <button
                type="button"
                onClick={() => onPreviewModeChange(true)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-4 py-2 text-xs font-semibold text-white transition hover:bg-slate-800"
              >
                <Printer className="h-4 w-4" />
                印刷前に確認
              </button>
            </div>
          </section>
        </form>
      </main>
    </div>
  );
}

/** 独立 `review` サーバー用の互換エントリ（リポジトリ非接続・通信遮断・メモリ状態のみ）。 */
export function ReviewApp() {
  const [draft, setDraft] = useState<ReviewDiagnosisDraft>(() => createBlankDiagnosis());
  // 案件切替・消去のたびにキーを更新し、DOM 側のフォーカスや未確定入力を残さない
  const [sessionKey, setSessionKey] = useState(0);
  const [previewMode, setPreviewMode] = useState(false);

  return (
    <ReviewWorkspace
      mode="standalone"
      draft={draft}
      sessionKey={sessionKey}
      previewMode={previewMode}
      onDraftChange={(updater) => setDraft(updater)}
      onResetDraft={(next) => {
        setDraft(next);
        setSessionKey((k) => k + 1);
      }}
      onPreviewModeChange={setPreviewMode}
    />
  );
}
