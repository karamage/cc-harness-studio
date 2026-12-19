import { useEffect, useMemo, useRef, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  Check,
  Copy,
  FileText,
  Printer,
  ShieldCheck,
} from 'lucide-react';
import {
  DEFAULT_SELECTED_SECTIONS,
  MARKDOWN_SECTION_OPTIONS,
  buildDiagnosisMarkdown,
  evaluateDiagnosis,
  formatPrManualWork,
  textOrUnverified,
  verificationStatusLabel,
  type MarkdownSectionId,
  type ReviewDiagnosisDraft,
} from './model';

/** A4 縦 (297mm) から上下余白各 12mm を引いた印刷可能高さ 273mm の 96dpi 相当ピクセル値 */
const A4_PRINTABLE_HEIGHT_PX = Math.round((273 / 25.4) * 96);

interface PrintSheetProps {
  mode?: 'standalone' | 'studio';
  draft: ReviewDiagnosisDraft;
  onBack: () => void;
}

export function PrintSheet({ mode = 'standalone', draft, onBack }: PrintSheetProps) {
  const evaluation = useMemo(() => evaluateDiagnosis(draft), [draft]);
  const contentRef = useRef<HTMLDivElement | null>(null);
  const [contentHeight, setContentHeight] = useState<number>(0);
  const [selectedSections, setSelectedSections] = useState<Record<MarkdownSectionId, boolean>>({
    ...DEFAULT_SELECTED_SECTIONS,
  });
  const [copied, setCopied] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);

  useEffect(() => {
    const el = contentRef.current;
    if (!el) return;
    const update = () => {
      setContentHeight(el.scrollHeight);
    };
    update();
    if (typeof ResizeObserver === 'undefined') return;
    const ro = new ResizeObserver(update);
    ro.observe(el);
    return () => ro.disconnect();
  }, [draft]);

  const estimatedPages = Math.max(1, Math.ceil((contentHeight || 1) / A4_PRINTABLE_HEIGHT_PX));
  const pageFillPct = Math.round((contentHeight / A4_PRINTABLE_HEIGHT_PX) * 100);

  const selectedCount = useMemo(
    () => MARKDOWN_SECTION_OPTIONS.filter((opt) => selectedSections[opt.id]).length,
    [selectedSections],
  );

  const markdown = useMemo(
    () => buildDiagnosisMarkdown(draft, selectedSections),
    [draft, selectedSections],
  );

  const title =
    draft.headline.trim() ||
    draft.stopManualAction.trim() ||
    '〈次にCIへ任せたい確認を1つ〉';

  const toggleSection = (id: MarkdownSectionId) => {
    setSelectedSections((prev) => ({ ...prev, [id]: !prev[id] }));
    setCopied(false);
    setCopyError(null);
  };

  const setAllSections = (checked: boolean) => {
    setSelectedSections({
      header: checked,
      past_prs: checked,
      spec: checked,
      next_check: checked,
      human_decision: checked,
      handoff: checked,
    });
    setCopied(false);
    setCopyError(null);
  };

  const handleCopyMarkdown = async () => {
    if (!markdown.trim()) return;
    setCopyError(null);
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(markdown);
      } else {
        const ta = document.createElement('textarea');
        ta.value = markdown;
        ta.style.position = 'fixed';
        ta.style.opacity = '0';
        document.body.appendChild(ta);
        ta.select();
        document.execCommand('copy');
        document.body.removeChild(ta);
      }
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2500);
    } catch {
      setCopyError('クリップボードへのコピーに失敗しました。下のプレビュー欄から手動で選択してコピーしてください。');
    }
  };

  const statusBadgeClass =
    evaluation.status === 'incomplete'
      ? 'border-amber-300 bg-amber-50 text-amber-900'
      : evaluation.status === 'ready_unagreed'
      ? 'border-sky-300 bg-sky-50 text-sky-900'
      : 'border-emerald-300 bg-emerald-50 text-emerald-900';

  const pageBreakLines = useMemo(() => {
    const lines: number[] = [];
    for (let page = 1; page < estimatedPages; page += 1) {
      lines.push(page * A4_PRINTABLE_HEIGHT_PX);
    }
    return lines;
  }, [estimatedPages]);

  const buggyStatusText = verificationStatusLabel('buggy', draft.buggyCheck.status);
  const fixedStatusText = verificationStatusLabel('fixed', draft.fixedCheck.status);

  const isStudio = mode === 'studio';

  return (
    <div
      className={`review-surface bg-slate-100 text-slate-900 ${
        isStudio ? 'h-full overflow-y-auto' : 'min-h-screen'
      }`}
    >
      {/* 印刷時非表示の操作バー */}
      <header className="no-print sticky top-0 z-20 border-b border-slate-200 bg-white/95 backdrop-blur">
        <div className="mx-auto flex max-w-7xl flex-wrap items-center justify-between gap-3 px-4 py-3 sm:px-6">
          <div className="flex items-center gap-3">
            <button
              type="button"
              onClick={onBack}
              className="inline-flex items-center gap-1.5 rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              編集に戻る
            </button>
            <div>
              <div className="text-sm font-semibold text-slate-900">印刷前に確認（A4縦レイアウト・引き渡し）</div>
              <div className="text-[11.5px] text-slate-500">
                {isStudio
                  ? 'PR入力は送信・自動保存しません（再読込・リポジトリ切替で消去）。印刷または必要な項目だけのMarkdownコピーで顧客側の文書へ残せます。'
                  : '手入力・自動保存なし。印刷または必要な項目だけのMarkdownコピーで顧客側の文書へ残せます。'}
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-xs font-medium ${
                estimatedPages === 1
                  ? 'border-emerald-200 bg-emerald-50 text-emerald-800'
                  : 'border-amber-200 bg-amber-50 text-amber-900'
              }`}
            >
              <FileText className="h-3.5 w-3.5" />
              {estimatedPages === 1
                ? `A4縦 1ページに収まる見込み（約${pageFillPct}%）`
                : `長文のため約${estimatedPages}ページに改ページ（切り捨てなし）`}
            </span>

            <button
              type="button"
              onClick={() => window.print()}
              className="inline-flex items-center gap-1.5 rounded-lg bg-slate-900 px-3.5 py-1.5 text-xs font-semibold text-white transition hover:bg-slate-800"
            >
              <Printer className="h-3.5 w-3.5" />
              印刷 / PDFで保存
            </button>
          </div>
        </div>
      </header>

      <div className="print-sheet-layout mx-auto grid max-w-7xl grid-cols-1 gap-6 px-4 py-6 sm:px-6 xl:grid-cols-[minmax(0,1fr)_360px]">
        {/* 左：A4 縦プレビュー＆印刷対象本体 */}
        <div className="print-sheet-stage flex justify-center">
          <article className="print-only-sheet-frame relative w-full max-w-[210mm] min-h-[297mm] rounded-sm border border-slate-300 bg-white p-6 shadow-md sm:p-[12mm]">
            {/* 画面上だけの改ページ目安線（印刷時は非表示） */}
            {pageBreakLines.map((topPx, idx) => (
              <div
                key={topPx}
                style={{ top: `calc(12mm + ${topPx}px)` }}
                className="no-print pointer-events-none absolute inset-x-0 z-10 flex items-center"
              >
                <div className="w-full border-t border-dashed border-amber-400" />
                <span className="shrink-0 rounded bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-900">
                  ここから {idx + 2} ページ目（改ページ目安）
                </span>
                <div className="w-full border-t border-dashed border-amber-400" />
              </div>
            ))}

            <div
              ref={contentRef}
              className="print-sheet-content space-y-3.5 text-[11.5px] leading-[1.5] text-slate-900"
            >
              {/* 診断書ヘッダー */}
              <div className="border-b-2 border-slate-900 pb-2.5">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="text-[10px] font-semibold tracking-wider text-slate-500">
                        PRレビュー診断書
                      </span>
                      {draft.isSample && (
                        <span className="rounded border border-indigo-300 bg-indigo-50 px-1.5 py-0.2 text-[10px] font-semibold text-indigo-800">
                          架空の記入例
                        </span>
                      )}
                    </div>
                    <h1 className="mt-0.5 break-words text-[16px] font-bold leading-snug text-slate-950">
                      {title}
                    </h1>
                  </div>

                  <span
                    className={`shrink-0 rounded border px-2 py-0.5 text-[10.5px] font-semibold ${statusBadgeClass}`}
                  >
                    {evaluation.statusLabel}
                  </span>
                </div>

                <div className="mt-1.5 flex flex-wrap gap-x-4 gap-y-0.5 text-[10.5px] text-slate-600">
                  <span>対象: {textOrUnverified(draft.teamAlias)}</span>
                  {draft.meetingDate.trim() && <span>面談日: {draft.meetingDate.trim()}</span>}
                  <span>仕様の確認者: {textOrUnverified(draft.specReviewers)}</span>
                  <span>
                    月間対象件数: {draft.monthlyPrCount.trim() ? draft.monthlyPrCount.trim() : '未集計'}
                  </span>
                </div>

                {draft.stopManualAction.trim() && (
                  <div className="mt-2 rounded border border-slate-200 bg-slate-50 px-2.5 py-1.5 text-[11px]">
                    <span className="font-semibold text-slate-700">今回やめたい操作：</span>
                    <span className="whitespace-pre-wrap break-words text-slate-900">
                      {draft.stopManualAction.trim()}
                    </span>
                  </div>
                )}
              </div>

              {/* 不足がある場合は未合意の理由を明示 */}
              {evaluation.missing.length > 0 && (
                <div className="rounded border border-amber-300 bg-amber-50/70 px-2.5 py-1.5 text-[10.5px] text-amber-950">
                  <div className="font-semibold">
                    未合意・記入不足（{evaluation.missing.length}件）— 不足項目が埋まり関係者が確認するまで合意済みにしません
                  </div>
                  <div className="mt-0.5 break-words text-amber-900">
                    {evaluation.missing.map((m) => m.label).join(' ／ ')}
                  </div>
                </div>
              )}

              {/* 1. 今、誰が何を確かめているか */}
              <section className="space-y-1.5">
                <h2 className="review-sheet-section-heading border-l-[3px] border-slate-900 pl-2 text-[12.5px] font-bold text-slate-950">
                  今、誰が何を確かめているか
                </h2>
                <p className="whitespace-pre-wrap break-words text-[11px] text-slate-700">
                  {evaluation.manualCheckedCount > 0
                    ? `調べた${draft.prCases.length}件のうち${evaluation.manualCheckedCount}件で人の再確認を実施。`
                    : `調べた対象は${draft.prCases.length}件。`}
                  {draft.missedImpact.trim() ? ` ${draft.missedImpact.trim()}。` : ''}
                  {draft.monthlyPrCount.trim()
                    ? ` 月間の対象件数は${draft.monthlyPrCount.trim()}。`
                    : ' 月間の対象件数は未集計。'}
                  {(evaluation.totalAuthorMinutes !== null || evaluation.totalReviewerMinutes !== null) && (
                    <span>
                      {' '}
                      実作業合計（待ち時間除く）：
                      {evaluation.totalAuthorMinutes !== null
                        ? `作成者 ${evaluation.totalAuthorMinutes}分`
                        : ''}
                      {evaluation.totalAuthorMinutes !== null &&
                      evaluation.totalReviewerMinutes !== null
                        ? '・'
                        : ''}
                      {evaluation.totalReviewerMinutes !== null
                        ? `レビュー ${evaluation.totalReviewerMinutes}分`
                        : ''}
                      。
                    </span>
                  )}
                </p>

                <table className="w-full border-collapse border border-slate-300 text-[10.5px]">
                  <thead>
                    <tr className="bg-slate-100 text-left text-slate-800">
                      <th className="w-[18%] border border-slate-300 px-2 py-1 font-semibold">PR</th>
                      <th className="w-[18%] border border-slate-300 px-2 py-1 font-semibold">設定上の検査</th>
                      <th className="w-[36%] border border-slate-300 px-2 py-1 font-semibold">
                        対象コミットで見えた記録
                      </th>
                      <th className="w-[28%] border border-slate-300 px-2 py-1 font-semibold">
                        人が補った作業・実作業分
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    {draft.prCases.map((pr) => (
                      <tr key={pr.slot} className="review-sheet-row align-top">
                        <td className="border border-slate-300 px-2 py-1 font-medium text-slate-900">
                          <div className="whitespace-pre-wrap break-words">
                            {pr.slot}
                            {pr.title.trim() ? `　${pr.title.trim()}` : '（未確認）'}
                          </div>
                        </td>
                        <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words text-slate-800">
                          {textOrUnverified(pr.configuredCheck)}
                        </td>
                        <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words text-slate-800">
                          {textOrUnverified(pr.observedResult)}
                        </td>
                        <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words text-slate-800">
                          {formatPrManualWork(pr)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </section>

              {/* 2. 合意した仕様 */}
              <section className="space-y-1">
                <h2 className="review-sheet-section-heading border-l-[3px] border-slate-900 pl-2 text-[12.5px] font-bold text-slate-950">
                  合意した仕様（1条件）
                </h2>
                <div className="rounded border border-slate-200 px-2.5 py-1.5 space-y-1 text-[11px]">
                  <div className="whitespace-pre-wrap break-words">
                    <span className="font-semibold text-slate-700">最小の入力例：</span>
                    {textOrUnverified(draft.specInput)}
                  </div>
                  <div className="whitespace-pre-wrap break-words">
                    <span className="font-semibold text-slate-700">期待値：</span>
                    <span className="font-semibold text-slate-950">
                      {textOrUnverified(draft.specExpected)}
                    </span>
                  </div>
                  {draft.specInsufficientCheckNote.trim() && (
                    <div className="whitespace-pre-wrap break-words text-slate-600">
                      <span className="font-semibold text-slate-700">見落としやすい誤り：</span>
                      {draft.specInsufficientCheckNote.trim()}
                    </div>
                  )}
                </div>
              </section>

              {/* 3. 次のPRで試す検査 */}
              <section className="space-y-1.5">
                <h2 className="review-sheet-section-heading border-l-[3px] border-slate-900 pl-2 text-[12.5px] font-bold text-slate-950">
                  次のPRで試す検査
                </h2>
                <div className="grid grid-cols-1 gap-x-4 gap-y-0.5 text-[11px] sm:grid-cols-3">
                  <div className="break-words">
                    <span className="font-semibold text-slate-700">実装担当：</span>
                    {textOrUnverified(draft.testOwner)}
                  </div>
                  <div className="break-words">
                    <span className="font-semibold text-slate-700">テスト名：</span>
                    {draft.testName.trim() ? (
                      <code className="rounded bg-slate-100 px-1 py-0.2 font-mono text-[10.5px] text-slate-900">
                        {draft.testName.trim()}
                      </code>
                    ) : (
                      '未確認'
                    )}
                  </div>
                  <div className="break-words">
                    <span className="font-semibold text-slate-700">実行ジョブ：</span>
                    {textOrUnverified(draft.testJob)}
                  </div>
                </div>
                {draft.testEvidenceHow.trim() && (
                  <p className="whitespace-pre-wrap break-words text-[11px] text-slate-700">
                    <span className="font-semibold text-slate-700">個別結果の確認方法：</span>
                    {draft.testEvidenceHow.trim()}
                  </p>
                )}

                <table className="w-full border-collapse border border-slate-300 text-[10.5px]">
                  <thead>
                    <tr className="bg-slate-100 text-left text-slate-800">
                      <th className="w-[15%] border border-slate-300 px-2 py-1 font-semibold">試す版</th>
                      <th className="w-[57%] border border-slate-300 px-2 py-1 font-semibold">
                        同じ期待値で確かめたいこと
                      </th>
                      <th className="w-[28%] border border-slate-300 px-2 py-1 font-semibold">現時点の結果</th>
                    </tr>
                  </thead>
                  <tbody>
                    <tr className="review-sheet-row align-top">
                      <td className="border border-slate-300 px-2 py-1 font-semibold">不具合版</td>
                      <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words">
                        {textOrUnverified(draft.buggyCheck.goal)}
                      </td>
                      <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words">
                        <span
                          className={
                            draft.buggyCheck.status === 'not_run'
                              ? 'font-semibold text-slate-700'
                              : draft.buggyCheck.status === 'observed_expected'
                              ? 'font-semibold text-emerald-800'
                              : 'font-semibold text-amber-800'
                          }
                        >
                          {buggyStatusText}
                        </span>
                        {draft.buggyCheck.evidenceNote.trim() && (
                          <div className="mt-0.5 text-[10px] text-slate-600">
                            {draft.buggyCheck.evidenceNote.trim()}
                          </div>
                        )}
                      </td>
                    </tr>
                    <tr className="review-sheet-row align-top">
                      <td className="border border-slate-300 px-2 py-1 font-semibold">修正版</td>
                      <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words">
                        {textOrUnverified(draft.fixedCheck.goal)}
                      </td>
                      <td className="border border-slate-300 px-2 py-1 whitespace-pre-wrap break-words">
                        <span
                          className={
                            draft.fixedCheck.status === 'not_run'
                              ? 'font-semibold text-slate-700'
                              : draft.fixedCheck.status === 'observed_expected'
                              ? 'font-semibold text-emerald-800'
                              : 'font-semibold text-amber-800'
                          }
                        >
                          {fixedStatusText}
                        </span>
                        {draft.fixedCheck.evidenceNote.trim() && (
                          <div className="mt-0.5 text-[10px] text-slate-600">
                            {draft.fixedCheck.evidenceNote.trim()}
                          </div>
                        )}
                      </td>
                    </tr>
                  </tbody>
                </table>
              </section>

              {/* 4. 人に残す判断 */}
              <section className="space-y-1">
                <h2 className="review-sheet-section-heading border-l-[3px] border-slate-900 pl-2 text-[12.5px] font-bold text-slate-950">
                  人に残す判断（例外）
                </h2>
                <div className="whitespace-pre-wrap break-words text-[11px] text-slate-800">
                  {textOrUnverified(draft.humanDecision)}
                </div>
                <div className="flex flex-wrap gap-x-4 gap-y-0.5 text-[10.5px] text-slate-600">
                  <span>
                    <strong className="font-semibold text-slate-700">決める担当：</strong>
                    {textOrUnverified(draft.humanDecisionOwner)}
                  </span>
                  {draft.humanDecisionWhen.trim() && (
                    <span>
                      <strong className="font-semibold text-slate-700">確認時期・条件：</strong>
                      {draft.humanDecisionWhen.trim()}
                    </span>
                  )}
                </div>
              </section>

              {/* 5. 引き継ぎ */}
              <section className="space-y-1">
                <h2 className="review-sheet-section-heading border-l-[3px] border-slate-900 pl-2 text-[12.5px] font-bold text-slate-950">
                  引き継ぎ
                </h2>
                <div className="space-y-0.5 text-[11px] text-slate-800">
                  <div className="flex flex-wrap gap-x-4 gap-y-0.5">
                    <span>
                      <strong className="font-semibold text-slate-700">確認担当：</strong>
                      {textOrUnverified(draft.handoffOwner)}
                    </span>
                    <span>
                      <strong className="font-semibold text-slate-700">次の対象PR・確認日：</strong>
                      {textOrUnverified(draft.handoffTargetPr)}
                    </span>
                  </div>
                  <div className="whitespace-pre-wrap break-words">
                    <strong className="font-semibold text-slate-700">手作業を省く条件：</strong>
                    {textOrUnverified(draft.handoffSkipCondition)}
                  </div>
                  <div className="whitespace-pre-wrap break-words">
                    <strong className="font-semibold text-slate-700">記録がない・不一致のとき：</strong>
                    {textOrUnverified(draft.handoffFallbackAction)}
                  </div>
                  <div className="whitespace-pre-wrap break-words">
                    <strong className="font-semibold text-slate-700">記録先・残す項目：</strong>
                    {textOrUnverified(draft.handoffRecordLocation)}
                  </div>
                </div>
              </section>
            </div>
          </article>
        </div>

        {/* 右：顧客側の文書へ必要な部分だけ残す選択式コピーパネル（印刷時は非表示） */}
        <aside className="no-print space-y-4">
          <div className="rounded-xl border border-slate-200 bg-white p-4 shadow-sm">
            <div className="flex items-start justify-between gap-2">
              <div>
                <h2 className="text-sm font-semibold text-slate-900">顧客側の文書に残す項目を選ぶ</h2>
                <p className="mt-0.5 text-xs text-slate-500">
                  PR本文・Issue・Wiki などへ貼り付けたい項目だけを選んでコピーできます。
                </p>
              </div>
              {evaluation.effectiveAgreed ? (
                <ShieldCheck className="h-4 w-4 shrink-0 text-emerald-600" />
              ) : (
                <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600" />
              )}
            </div>

            <div className="mt-3 flex items-center justify-between text-xs">
              <span className="text-slate-500">
                選択中: {selectedCount} / {MARKDOWN_SECTION_OPTIONS.length}
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setAllSections(true)}
                  className="font-medium text-indigo-600 hover:text-indigo-800"
                >
                  すべて選択
                </button>
                <span className="text-slate-300">|</span>
                <button
                  type="button"
                  onClick={() => setAllSections(false)}
                  className="font-medium text-slate-500 hover:text-slate-800"
                >
                  解除
                </button>
              </div>
            </div>

            <div className="mt-2.5 space-y-1.5">
              {MARKDOWN_SECTION_OPTIONS.map((opt) => (
                <label
                  key={opt.id}
                  className="flex cursor-pointer items-start gap-2 rounded-lg border border-slate-200 px-2.5 py-2 transition hover:bg-slate-50"
                >
                  <input
                    type="checkbox"
                    checked={selectedSections[opt.id]}
                    onChange={() => toggleSection(opt.id)}
                    className="mt-0.5 h-3.5 w-3.5 rounded border-slate-300 text-indigo-600 focus:ring-indigo-500"
                  />
                  <div className="min-w-0">
                    <div className="text-xs font-medium text-slate-900">{opt.label}</div>
                    <div className="text-[11px] text-slate-500">{opt.description}</div>
                  </div>
                </label>
              ))}
            </div>

            <button
              type="button"
              onClick={handleCopyMarkdown}
              disabled={selectedCount === 0}
              className="mt-3 inline-flex w-full items-center justify-center gap-1.5 rounded-lg bg-indigo-600 px-3 py-2 text-xs font-semibold text-white transition hover:bg-indigo-700 disabled:cursor-not-allowed disabled:bg-slate-300"
            >
              {copied ? (
                <>
                  <Check className="h-3.5 w-3.5" />
                  選択した項目をコピーしました
                </>
              ) : (
                <>
                  <Copy className="h-3.5 w-3.5" />
                  選択した項目をMarkdownコピー
                </>
              )}
            </button>

            {copyError && <p className="mt-2 text-xs text-rose-600">{copyError}</p>}

            <div className="mt-3">
              <div className="mb-1 text-[11px] font-medium text-slate-500">コピーされるMarkdownプレビュー</div>
              <textarea
                readOnly
                value={markdown}
                rows={10}
                className="w-full rounded-lg border border-slate-200 bg-slate-50 p-2.5 font-mono text-[11px] leading-relaxed text-slate-700 focus:outline-none"
              />
            </div>
          </div>

          <div className="rounded-xl border border-slate-200 bg-white p-4 text-xs text-slate-600 shadow-sm space-y-1.5">
            <div className="font-semibold text-slate-800">引き渡し前チェック</div>
            <ul className="list-disc space-y-1 pl-4">
              <li>原文ログ・実コード・機密データが含まれていないか</li>
              <li>未実行の検査を「確認済み」と誤解させる記述がないか</li>
              <li>
                {isStudio
                  ? 'ページの再読込・消去・リポジトリ切替で入力内容はすべて破棄されます'
                  : 'ページを再読込・消去すると入力内容はすべて破棄されます'}
              </li>
            </ul>
          </div>
        </aside>
      </div>
    </div>
  );
}
