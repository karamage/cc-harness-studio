/**
 * PRレビュー診断シートのドメインモデル・架空例・不足検査・Markdown 出力。
 *
 * 画面共有の打ち合わせ中に手入力で使うため、自動保存・外部通信・リポジトリ接続は
 * いっさい持たない純粋なデータ構造と関数だけで構成する。
 */

export const MIN_PR_CASES = 1;
export const MAX_PR_CASES = 3;
export const PR_SLOT_LABELS = ['A', 'B', 'C'] as const;

export type PrCaseScope = 'unknown' | 'manual_checked' | 'no_manual_check' | 'excluded';

export type VerificationRunStatus = 'not_run' | 'observed_expected' | 'unverified';

export interface PrCaseEntry {
  /** A / B / C のスロット記号 */
  slot: (typeof PR_SLOT_LABELS)[number];
  /** PR の別名・変更概要（機密や実リンクを入れない） */
  title: string;
  /** 対象区分 */
  scope: PrCaseScope;
  /** 設定上の検査（Doctor や CI 設定から分かる範囲） */
  configuredCheck: string;
  /** その版（対象コミット）で見えた個別結果・記録 */
  observedResult: string;
  /** 人が補った作業の説明 */
  manualWorkNote: string;
  /** 作成者の実作業分（任意・待ち時間は含めない） */
  authorMinutes: string;
  /** レビュアーの実作業分（任意・待ち時間は含めない） */
  reviewerMinutes: string;
  /** 待ち時間（任意・実作業とは別記し合算しない） */
  waitTimeNote: string;
}

export interface VerificationTarget {
  /** 同じ期待値で確かめたいこと */
  goal: string;
  /** 現時点の検証状態（初回診断では未実行が基本） */
  status: VerificationRunStatus;
  /** 実行済み・未確認の根拠メモ */
  evidenceNote: string;
}

export interface ReviewDiagnosisDraft {
  /** 架空の記入例として読み込まれた状態か */
  isSample: boolean;
  /** 今回やめたい操作（1つに絞る） */
  stopManualAction: string;
  /** 診断書の見出し（空なら stopManualAction を見出しに使う） */
  headline: string;
  /** チーム／対象の別名（実名やURLを避ける） */
  teamAlias: string;
  /** 面談日（任意） */
  meetingDate: string;
  /** 仕様の確認者（役割） */
  specReviewers: string;
  /** 月間の対象PR件数（空なら「未集計」） */
  monthlyPrCount: string;
  /** 見落とすと起きる具体的な影響 */
  missedImpact: string;

  /** 過去のPR比較（1〜3件、4件目は追加しない） */
  prCases: PrCaseEntry[];

  /** 合意した仕様（1条件） */
  specInput: string;
  specExpected: string;
  specInsufficientCheckNote: string;

  /** 次のPRで試す検査 */
  testOwner: string;
  testName: string;
  testJob: string;
  testEvidenceHow: string;
  buggyCheck: VerificationTarget;
  fixedCheck: VerificationTarget;

  /** 人に残す判断（例外） */
  humanDecision: string;
  humanDecisionOwner: string;
  humanDecisionWhen: string;

  /** 引き継ぎ */
  handoffOwner: string;
  handoffTargetPr: string;
  handoffSkipCondition: string;
  handoffFallbackAction: string;
  handoffRecordLocation: string;

  /** 関係者が合意した明示チェック（不足項目がある間は有効にならない） */
  agreed: boolean;
}

export interface MissingField {
  id: string;
  section: string;
  label: string;
  fieldId: string;
}

export type AgreementStatus =
  | 'incomplete'
  | 'ready_unagreed'
  | 'agreed_not_run'
  | 'agreed_recorded';

export interface DiagnosisEvaluation {
  missing: MissingField[];
  canAgree: boolean;
  effectiveAgreed: boolean;
  status: AgreementStatus;
  statusLabel: string;
  filledPrCount: number;
  manualCheckedCount: number;
  excludedCount: number;
  totalAuthorMinutes: number | null;
  totalReviewerMinutes: number | null;
  anyTestExecuted: boolean;
}

export type ConsoleReviewActionKind = 'missing_field' | 'continue' | 'verify_execution';

export interface ConsoleReviewSummary {
  /** コンソールに出す次の行動種別 */
  actionKind: ConsoleReviewActionKind;
  /** PR診断画面を開いたときにフォーカス・スクロールする対象ID */
  targetFieldId: string | null;
  /** コンソールの「要確認」枠に載せるべき未実行・未確認の検査か */
  isUnverifiedCheck: boolean;
  /** 表示用の見出し（headline または stopManualAction） */
  title: string;
  /** 診断シートの評価結果 */
  evaluation: DiagnosisEvaluation;
  /** 過去のPR件数 */
  prCount: number;
  /** 手確認ありのPR件数 */
  manualCheckedCount: number;
  /** 対象テスト名・ジョブ名 */
  testName: string;
  testJob: string;
  /** 不具合版・修正版の検証状況ラベル */
  buggyStatusLabel: string;
  fixedStatusLabel: string;
  /** 最初の未記入項目（missing_field の場合） */
  nextMissing: MissingField | null;
}

export type MarkdownSectionId =
  | 'header'
  | 'past_prs'
  | 'spec'
  | 'next_check'
  | 'human_decision'
  | 'handoff';

export interface MarkdownSectionOption {
  id: MarkdownSectionId;
  label: string;
  description: string;
}

export const MARKDOWN_SECTION_OPTIONS: readonly MarkdownSectionOption[] = [
  {
    id: 'header',
    label: '件名・前提・合意状況',
    description: '見出し、今回やめたい操作、対象別名、合意と未実行の明記',
  },
  {
    id: 'past_prs',
    label: '過去のPR比較',
    description: '最大3件の設定・個別結果・人が補った実作業の比較表',
  },
  {
    id: 'spec',
    label: '合意した仕様',
    description: '1条件に絞った最小入力例と期待値',
  },
  {
    id: 'next_check',
    label: '次のPRで試す検査',
    description: '担当・テスト名・ジョブ・不具合版／修正版の検証状況',
  },
  {
    id: 'human_decision',
    label: '人に残す判断',
    description: '未合意の例外と決める担当',
  },
  {
    id: 'handoff',
    label: '引き継ぎ',
    description: '次の対象PR・確認担当・手作業を省く条件と記録先',
  },
] as const;

export const DEFAULT_SELECTED_SECTIONS: Record<MarkdownSectionId, boolean> = {
  header: true,
  past_prs: true,
  spec: true,
  next_check: true,
  human_decision: true,
  handoff: true,
};

export function createEmptyPrCase(slot: (typeof PR_SLOT_LABELS)[number]): PrCaseEntry {
  return {
    slot,
    title: '',
    scope: 'unknown',
    configuredCheck: '',
    observedResult: '',
    manualWorkNote: '',
    authorMinutes: '',
    reviewerMinutes: '',
    waitTimeNote: '',
  };
}

/** 空の診断シートを生成する（再読込・消去・新規案件の初期状態）。 */
export function createBlankDiagnosis(): ReviewDiagnosisDraft {
  return {
    isSample: false,
    stopManualAction: '',
    headline: '',
    teamAlias: '',
    meetingDate: '',
    specReviewers: '',
    monthlyPrCount: '',
    missedImpact: '',
    prCases: [createEmptyPrCase('A')],
    specInput: '',
    specExpected: '',
    specInsufficientCheckNote: '',
    testOwner: '',
    testName: '',
    testJob: '',
    testEvidenceHow: '',
    buggyCheck: {
      goal: '',
      status: 'not_run',
      evidenceNote: '',
    },
    fixedCheck: {
      goal: '',
      status: 'not_run',
      evidenceNote: '',
    },
    humanDecision: '',
    humanDecisionOwner: '',
    humanDecisionWhen: '',
    handoffOwner: '',
    handoffTargetPr: '',
    handoffSkipCondition: '',
    handoffFallbackAction: '',
    handoffRecordLocation: '',
    agreed: false,
  };
}

/**
 * 商談・デモ用の架空例（請求CSVの取消分を合計から除く）を生成する。
 * `plans/pr-review/invoice-csv.md` と `plans/pr-review/README.md` に準拠する。
 */
export function createInvoiceCsvSample(): ReviewDiagnosisDraft {
  return {
    isSample: true,
    stopManualAction: '取消済み請求を除いた合計を電卓で確認する',
    headline: '請求CSVの取消分を合計から除く',
    teamAlias: '請求チーム／請求API',
    meetingDate: '',
    specReviewers: '経理担当とテックリード',
    monthlyPrCount: '',
    missedImpact: '取消行が消えていても請求額が過大になる心配があった',
    prCases: [
      {
        slot: 'A',
        title: '明細の抽出',
        scope: 'manual_checked',
        configuredCheck: 'CSVテスト',
        observedResult: '個別結果に列名・件数の成功を確認。金額の記録なし',
        manualWorkNote: '作成者がデータ準備5分、レビューで手計算15分',
        authorMinutes: '5',
        reviewerMinutes: '15',
        waitTimeNote: '',
      },
      {
        slot: 'B',
        title: '集計の変更',
        scope: 'manual_checked',
        configuredCheck: 'CSVテスト',
        observedResult: 'ジョブ成功。個別結果が残っておらず、合計の検査は未確認',
        manualWorkNote: '作成者がデータ準備5分、レビューで手計算12分',
        authorMinutes: '5',
        reviewerMinutes: '12',
        waitTimeNote: '',
      },
      {
        slot: 'C',
        title: '説明文の修正',
        scope: 'excluded',
        configuredCheck: '文書のみは除外',
        observedResult: '合意した対象外。抽出・集計・出力に変更なし',
        manualWorkNote: '手計算なし',
        authorMinutes: '',
        reviewerMinutes: '',
        waitTimeNote: '',
      },
    ],
    specInput: '同じ月に確定 A01 が1,000円、取消済み B02 が300円ある',
    specExpected: 'CSVの明細IDは A01 だけ、合計は 1,000円',
    specInsufficientCheckNote: '行数が1でも、取消前に集計すると1,300円になり得る',
    testOwner: 'API担当',
    testName: 'invoice-cancel-total',
    testJob: '既存のCSVジョブ',
    testEvidenceHow: '出力した明細IDの一覧と合計を両方比較し、対象コミットでこのテストが走ったと分かる個別結果を残す',
    buggyCheck: {
      goal: '合計が1,300円なら、期待した1,000円との差で失敗する',
      status: 'not_run',
      evidenceNote: '',
    },
    fixedCheck: {
      goal: '明細がA01だけで、合計1,000円に一致する',
      status: 'not_run',
      evidenceNote: '',
    },
    humanDecision: '月をまたぐ取消をどちらの月に反映するかは経理担当が決める。それまではこのケースを手で確認する',
    humanDecisionOwner: '経理担当',
    humanDecisionWhen: '次回確認時まで手確認を維持',
    handoffOwner: 'テックリード',
    handoffTargetPr: '次の集計変更PR',
    handoffSkipCondition: '対象コミットの個別結果が一致したら同月取消の手計算を省く',
    handoffFallbackAction: '記録がなければ手計算を続け、CI担当が起動条件を調べる',
    handoffRecordLocation: 'PRに省けた作業、残した理由、作成者とレビュアーの実作業分を記録する',
    agreed: false,
  };
}

/** PR 比較行を追加する（最大3件まで。4件目は追加しない）。 */
export function addPrCase(cases: readonly PrCaseEntry[]): PrCaseEntry[] {
  if (cases.length >= MAX_PR_CASES) {
    return [...cases];
  }
  const nextSlot = PR_SLOT_LABELS[cases.length];
  return [...cases, createEmptyPrCase(nextSlot)];
}

/** PR 比較行を削除し、残りのスロット記号を A, B, C に詰め直す（最小1件を保持）。 */
export function removePrCase(cases: readonly PrCaseEntry[], index: number): PrCaseEntry[] {
  if (cases.length <= MIN_PR_CASES || index < 0 || index >= cases.length) {
    return [...cases];
  }
  return cases
    .filter((_, i) => i !== index)
    .map((item, i) => ({
      ...item,
      slot: PR_SLOT_LABELS[i],
    }));
}

/** 未記入を「未確認」として表示するヘルパー。 */
export function textOrUnverified(value: string, fallback = '未確認'): string {
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : fallback;
}

export function scopeLabel(scope: PrCaseScope): string {
  switch (scope) {
    case 'manual_checked':
      return '対象（手確認あり）';
    case 'no_manual_check':
      return '対象（手確認なし）';
    case 'excluded':
      return '合意した対象外';
    case 'unknown':
    default:
      return '未確認';
  }
}

export function verificationStatusLabel(
  kind: 'buggy' | 'fixed',
  status: VerificationRunStatus,
): string {
  switch (status) {
    case 'not_run':
      return '未実行';
    case 'observed_expected':
      return kind === 'buggy' ? '意図した不一致を確認' : '期待値に一致を確認';
    case 'unverified':
      return '未確認（記録なし・0件・起動失敗）';
  }
}

function parseNonNegativeMinutes(raw: string): number | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (!/^\d+(\.\d+)?$/.test(trimmed)) return null;
  const n = Number(trimmed);
  return Number.isFinite(n) && n >= 0 ? n : null;
}

/** PR 行に1つでも実質的な記載があるかを判定する。 */
export function hasPrCaseContent(entry: PrCaseEntry): boolean {
  return (
    entry.title.trim().length > 0 ||
    entry.configuredCheck.trim().length > 0 ||
    entry.observedResult.trim().length > 0 ||
    entry.manualWorkNote.trim().length > 0 ||
    entry.authorMinutes.trim().length > 0 ||
    entry.reviewerMinutes.trim().length > 0 ||
    entry.scope !== 'unknown'
  );
}

/** 人が補った作業セルの表示文を組み立てる（未記入は「未確認」）。 */
export function formatPrManualWork(entry: PrCaseEntry): string {
  const parts: string[] = [];
  const note = entry.manualWorkNote.trim();
  if (note) {
    parts.push(note);
  } else {
    const author = parseNonNegativeMinutes(entry.authorMinutes);
    const reviewer = parseNonNegativeMinutes(entry.reviewerMinutes);
    const mins: string[] = [];
    if (author !== null) mins.push(`作成者 ${author}分`);
    if (reviewer !== null) mins.push(`レビュー ${reviewer}分`);
    if (mins.length > 0) {
      parts.push(mins.join('／'));
    }
  }
  const wait = entry.waitTimeNote.trim();
  if (wait) {
    parts.push(`待ち時間（別記）: ${wait}`);
  }
  if (parts.length === 0) {
    return entry.scope === 'excluded' ? 'なし（対象外）' : '未確認';
  }
  return parts.join(' ／ ');
}

/** 診断シートに手入力があるか判定する（消去・切替時の確認用）。 */
export function hasAnyInput(draft: ReviewDiagnosisDraft): boolean {
  if (
    draft.stopManualAction.trim() ||
    draft.headline.trim() ||
    draft.teamAlias.trim() ||
    draft.meetingDate.trim() ||
    draft.specReviewers.trim() ||
    draft.monthlyPrCount.trim() ||
    draft.missedImpact.trim() ||
    draft.specInput.trim() ||
    draft.specExpected.trim() ||
    draft.specInsufficientCheckNote.trim() ||
    draft.testOwner.trim() ||
    draft.testName.trim() ||
    draft.testJob.trim() ||
    draft.testEvidenceHow.trim() ||
    draft.buggyCheck.goal.trim() ||
    draft.buggyCheck.evidenceNote.trim() ||
    draft.buggyCheck.status !== 'not_run' ||
    draft.fixedCheck.goal.trim() ||
    draft.fixedCheck.evidenceNote.trim() ||
    draft.fixedCheck.status !== 'not_run' ||
    draft.humanDecision.trim() ||
    draft.humanDecisionOwner.trim() ||
    draft.humanDecisionWhen.trim() ||
    draft.handoffOwner.trim() ||
    draft.handoffTargetPr.trim() ||
    draft.handoffSkipCondition.trim() ||
    draft.handoffFallbackAction.trim() ||
    draft.handoffRecordLocation.trim()
  ) {
    return true;
  }
  return draft.prCases.some(hasPrCaseContent);
}

/**
 * 診断シートの不足項目・合意可否・集計サマリを評価する。
 *
 * 担当・期待値などの必須項目が不足している間は `canAgree = false`、
 * `effectiveAgreed = false` となり、未合意のまま「合意済み」にできない。
 */
export function evaluateDiagnosis(draft: ReviewDiagnosisDraft): DiagnosisEvaluation {
  const missing: MissingField[] = [];

  if (!draft.stopManualAction.trim()) {
    missing.push({
      id: 'stopManualAction',
      section: '対象と背景',
      label: '今回やめたい操作が未記入',
      fieldId: 'field-stop-manual-action',
    });
  }

  const filledPrCount = draft.prCases.filter(hasPrCaseContent).length;
  if (filledPrCount === 0) {
    missing.push({
      id: 'prCases',
      section: '過去のPR比較',
      label: '過去のPR（1〜3件）が未記入',
      fieldId: 'field-pr-0-title',
    });
  }

  if (!draft.specInput.trim()) {
    missing.push({
      id: 'specInput',
      section: '合意した仕様',
      label: '最小の入力例が未記入',
      fieldId: 'field-spec-input',
    });
  }

  if (!draft.specExpected.trim()) {
    missing.push({
      id: 'specExpected',
      section: '合意した仕様',
      label: '期待値が未記入',
      fieldId: 'field-spec-expected',
    });
  }

  if (!draft.testOwner.trim()) {
    missing.push({
      id: 'testOwner',
      section: '次のPRで試す検査',
      label: 'テストの実装担当が未記入',
      fieldId: 'field-test-owner',
    });
  }

  if (!draft.testName.trim()) {
    missing.push({
      id: 'testName',
      section: '次のPRで試す検査',
      label: '指定するテスト名（識別子）が未記入',
      fieldId: 'field-test-name',
    });
  }

  if (!draft.humanDecision.trim()) {
    missing.push({
      id: 'humanDecision',
      section: '人に残す判断',
      label: '人に残す例外・確認が未記入',
      fieldId: 'field-human-decision',
    });
  }

  if (!draft.humanDecisionOwner.trim()) {
    missing.push({
      id: 'humanDecisionOwner',
      section: '人に残す判断',
      label: '例外を決める担当が未記入',
      fieldId: 'field-human-decision-owner',
    });
  }

  if (!draft.handoffOwner.trim()) {
    missing.push({
      id: 'handoffOwner',
      section: '引き継ぎ',
      label: '次のPRでの確認担当が未記入',
      fieldId: 'field-handoff-owner',
    });
  }

  if (!draft.handoffTargetPr.trim()) {
    missing.push({
      id: 'handoffTargetPr',
      section: '引き継ぎ',
      label: '次の対象PRまたは確認日が未記入',
      fieldId: 'field-handoff-target-pr',
    });
  }

  if (!draft.handoffSkipCondition.trim()) {
    missing.push({
      id: 'handoffSkipCondition',
      section: '引き継ぎ',
      label: '手作業を省く条件が未記入',
      fieldId: 'field-handoff-skip-condition',
    });
  }

  const canAgree = missing.length === 0;
  const effectiveAgreed = canAgree && draft.agreed;
  const anyTestExecuted =
    draft.buggyCheck.status !== 'not_run' || draft.fixedCheck.status !== 'not_run';

  let status: AgreementStatus;
  let statusLabel: string;
  if (!canAgree) {
    status = 'incomplete';
    statusLabel = `未合意（不足 ${missing.length}件）`;
  } else if (!effectiveAgreed) {
    status = 'ready_unagreed';
    statusLabel = '記入完了・未合意';
  } else if (!anyTestExecuted) {
    status = 'agreed_not_run';
    statusLabel = '合意済み（テスト未実行）';
  } else {
    status = 'agreed_recorded';
    statusLabel = '合意済み（検証記録あり）';
  }

  let authorSum = 0;
  let authorSeen = false;
  let reviewerSum = 0;
  let reviewerSeen = false;
  let manualCheckedCount = 0;
  let excludedCount = 0;

  for (const pr of draft.prCases) {
    if (pr.scope === 'manual_checked') manualCheckedCount += 1;
    if (pr.scope === 'excluded') excludedCount += 1;
    const a = parseNonNegativeMinutes(pr.authorMinutes);
    if (a !== null) {
      authorSum += a;
      authorSeen = true;
    }
    const r = parseNonNegativeMinutes(pr.reviewerMinutes);
    if (r !== null) {
      reviewerSum += r;
      reviewerSeen = true;
    }
  }

  return {
    missing,
    canAgree,
    effectiveAgreed,
    status,
    statusLabel,
    filledPrCount,
    manualCheckedCount,
    excludedCount,
    totalAuthorMinutes: authorSeen ? authorSum : null,
    totalReviewerMinutes: reviewerSeen ? reviewerSum : null,
    anyTestExecuted,
  };
}

/** 状態更新後に必須項目が欠けていれば合意フラグを自動で解除する。 */
export function enforceAgreementGuard(draft: ReviewDiagnosisDraft): ReviewDiagnosisDraft {
  const evalResult = evaluateDiagnosis(draft);
  if (!evalResult.canAgree && draft.agreed) {
    return { ...draft, agreed: false };
  }
  return draft;
}

/**
 * コンソールに表示する PR 診断の続き・要確認サマリを算出する。
 *
 * - 架空例 (`isSample === true`) と空欄 (`!hasAnyInput(draft)`) からは候補を作らない。
 * - 合意後であっても不具合版・修正版の実行記録が未実行または未確認のままであれば、
 *   要確認 (`isUnverifiedCheck = true`) として「合意した検査の実行記録を確認する」を返す。
 * - CI 設定の有無などの外部情報だけで実行成功とみなさない。
 */
export function summarizeReviewForConsole(
  draft: ReviewDiagnosisDraft,
): ConsoleReviewSummary | null {
  if (draft.isSample || !hasAnyInput(draft)) {
    return null;
  }

  const evaluation = evaluateDiagnosis(draft);
  const title = draft.headline.trim() || draft.stopManualAction.trim();
  const prCount = draft.prCases.length;
  const manualCheckedCount = evaluation.manualCheckedCount;
  const testName = draft.testName.trim();
  const testJob = draft.testJob.trim();
  const buggyStatusLabel = verificationStatusLabel('buggy', draft.buggyCheck.status);
  const fixedStatusLabel = verificationStatusLabel('fixed', draft.fixedCheck.status);
  const hasUnverifiedExecution =
    draft.buggyCheck.status !== 'observed_expected' ||
    draft.fixedCheck.status !== 'observed_expected';

  if (evaluation.missing.length > 0) {
    const nextMissing = evaluation.missing[0];
    return {
      actionKind: 'missing_field',
      targetFieldId: nextMissing.fieldId,
      isUnverifiedCheck: false,
      title,
      evaluation,
      prCount,
      manualCheckedCount,
      testName,
      testJob,
      buggyStatusLabel,
      fixedStatusLabel,
      nextMissing,
    };
  }

  if (evaluation.effectiveAgreed && hasUnverifiedExecution) {
    return {
      actionKind: 'verify_execution',
      targetFieldId: 'section-review-verification',
      isUnverifiedCheck: true,
      title,
      evaluation,
      prCount,
      manualCheckedCount,
      testName,
      testJob,
      buggyStatusLabel,
      fixedStatusLabel,
      nextMissing: null,
    };
  }

  return {
    actionKind: 'continue',
    targetFieldId: evaluation.effectiveAgreed ? null : 'section-review-agreement',
    isUnverifiedCheck: false,
    title,
    evaluation,
    prCount,
    manualCheckedCount,
    testName,
    testJob,
    buggyStatusLabel,
    fixedStatusLabel,
    nextMissing: null,
  };
}

function escapeTableCell(value: string): string {
  return value.replace(/\|/g, '｜').replace(/\r?\n/g, '<br>');
}

/**
 * 顧客が必要なセクションだけを顧客側の文書へ貼り付けられるよう Markdown を組み立てる。
 */
export function buildDiagnosisMarkdown(
  draft: ReviewDiagnosisDraft,
  selected: Record<MarkdownSectionId, boolean> = DEFAULT_SELECTED_SECTIONS,
): string {
  const evalResult = evaluateDiagnosis(draft);
  const blocks: string[] = [];
  const title =
    draft.headline.trim() ||
    draft.stopManualAction.trim() ||
    '〈次にCIへ任せたい確認を1つ〉';

  if (selected.header) {
    const metaParts: string[] = [];
    if (draft.isSample) metaParts.push('**架空の記入例**');
    if (draft.teamAlias.trim()) metaParts.push(draft.teamAlias.trim());
    if (draft.meetingDate.trim()) metaParts.push(`面談日: ${draft.meetingDate.trim()}`);
    if (draft.specReviewers.trim()) {
      metaParts.push(`仕様の確認者: ${draft.specReviewers.trim()}`);
    }
    metaParts.push(`状態: ${evalResult.statusLabel}`);

    const lines = [`# PRレビュー診断書 ｜ ${title}`, '', metaParts.join('　')];
    if (draft.stopManualAction.trim()) {
      lines.push('', `- 今回やめたい操作: ${draft.stopManualAction.trim()}`);
    }
    if (evalResult.missing.length > 0) {
      lines.push(
        `- 未記入・要確認 (${evalResult.missing.length}件): ${evalResult.missing
          .map((m) => m.label)
          .join('／')}`,
      );
    }
    blocks.push(lines.join('\n'));
  }

  if (selected.past_prs) {
    const summaryParts: string[] = [];
    if (draft.prCases.length > 0) {
      if (evalResult.manualCheckedCount > 0) {
        summaryParts.push(
          `調べた${draft.prCases.length}件のうち${evalResult.manualCheckedCount}件で人の再確認を実施。`,
        );
      } else {
        summaryParts.push(`調べた対象は${draft.prCases.length}件。`);
      }
    }
    if (draft.missedImpact.trim()) {
      summaryParts.push(`${draft.missedImpact.trim()}。`);
    }
    summaryParts.push(
      draft.monthlyPrCount.trim()
        ? `月間の対象件数は${draft.monthlyPrCount.trim()}。`
        : '月間の対象件数は未集計。',
    );

    const rows = draft.prCases.map((pr) => {
      const prLabel = pr.title.trim() ? `${pr.slot}　${pr.title.trim()}` : `${pr.slot}（未確認）`;
      const configured = textOrUnverified(pr.configuredCheck);
      const observed = textOrUnverified(pr.observedResult);
      const manual = formatPrManualWork(pr);
      return `| ${escapeTableCell(prLabel)} | ${escapeTableCell(configured)} | ${escapeTableCell(observed)} | ${escapeTableCell(manual)} |`;
    });

    blocks.push(
      [
        '## 今、誰が何を確かめているか',
        '',
        summaryParts.join(' '),
        '',
        '| PR | 設定上の検査 | 対象コミットで見えた記録 | 人が補った作業・実作業分 |',
        '| --- | --- | --- | --- |',
        ...rows,
      ].join('\n'),
    );
  }

  if (selected.spec) {
    const lines = [
      '## 合意した仕様',
      '',
      `- 最小の入力例: ${textOrUnverified(draft.specInput)}`,
      `- 期待値: ${textOrUnverified(draft.specExpected)}`,
    ];
    if (draft.specInsufficientCheckNote.trim()) {
      lines.push(`- 不十分な検査で見落とす誤り: ${draft.specInsufficientCheckNote.trim()}`);
    }
    blocks.push(lines.join('\n'));
  }

  if (selected.next_check) {
    const buggyStatus = verificationStatusLabel('buggy', draft.buggyCheck.status);
    const fixedStatus = verificationStatusLabel('fixed', draft.fixedCheck.status);
    const buggyResult = draft.buggyCheck.evidenceNote.trim()
      ? `${buggyStatus}（${draft.buggyCheck.evidenceNote.trim()}）`
      : buggyStatus;
    const fixedResult = draft.fixedCheck.evidenceNote.trim()
      ? `${fixedStatus}（${draft.fixedCheck.evidenceNote.trim()}）`
      : fixedStatus;

    blocks.push(
      [
        '## 次のPRで試す検査',
        '',
        `- 担当: ${textOrUnverified(draft.testOwner)}`,
        `- テスト名: ${draft.testName.trim() ? `\`${draft.testName.trim()}\`` : '未確認'}`,
        `- 実行ジョブ: ${textOrUnverified(draft.testJob)}`,
        `- 個別結果の確認方法: ${textOrUnverified(draft.testEvidenceHow)}`,
        '',
        '| 試す版 | 同じ期待値で確かめたいこと | 現時点の結果 |',
        '| --- | --- | --- |',
        `| 不具合版 | ${escapeTableCell(textOrUnverified(draft.buggyCheck.goal))} | ${escapeTableCell(buggyResult)} |`,
        `| 修正版 | ${escapeTableCell(textOrUnverified(draft.fixedCheck.goal))} | ${escapeTableCell(fixedResult)} |`,
      ].join('\n'),
    );
  }

  if (selected.human_decision) {
    const lines = [
      '## 人に残す判断',
      '',
      `- 残す例外・確認: ${textOrUnverified(draft.humanDecision)}`,
      `- 決める担当: ${textOrUnverified(draft.humanDecisionOwner)}`,
    ];
    if (draft.humanDecisionWhen.trim()) {
      lines.push(`- 確認時期・条件: ${draft.humanDecisionWhen.trim()}`);
    }
    blocks.push(lines.join('\n'));
  }

  if (selected.handoff) {
    const lines = [
      '## 引き継ぎ',
      '',
      `- 確認担当: ${textOrUnverified(draft.handoffOwner)}`,
      `- 次の対象PR・確認日: ${textOrUnverified(draft.handoffTargetPr)}`,
      `- 手作業を省く条件: ${textOrUnverified(draft.handoffSkipCondition)}`,
      `- 記録がない・不一致のとき: ${textOrUnverified(draft.handoffFallbackAction)}`,
      `- 記録先・残す項目: ${textOrUnverified(draft.handoffRecordLocation)}`,
    ];
    blocks.push(lines.join('\n'));
  }

  return blocks.join('\n\n');
}
