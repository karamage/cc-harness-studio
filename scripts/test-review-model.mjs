import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import test from 'node:test';
import {
  MAX_PR_CASES,
  MIN_PR_CASES,
  addPrCase,
  buildDiagnosisMarkdown,
  createBlankDiagnosis,
  createInvoiceCsvSample,
  enforceAgreementGuard,
  evaluateDiagnosis,
  formatPrManualWork,
  hasAnyInput,
  removePrCase,
  summarizeReviewForConsole,
  textOrUnverified,
} from '../ui/src/review/model.ts';

test('A1: 過去のPR比較は1〜3件に制限され、4件目は追加できない', () => {
  const blank = createBlankDiagnosis();
  assert.equal(blank.prCases.length, MIN_PR_CASES);
  assert.equal(blank.prCases[0].slot, 'A');

  // 最小1件は削除できない
  assert.equal(removePrCase(blank.prCases, 0).length, MIN_PR_CASES);

  // 最大3件まで追加でき、4件目は増えない
  const two = addPrCase(blank.prCases);
  const three = addPrCase(two);
  const stillThree = addPrCase(three);
  assert.deepEqual(
    three.map((p) => p.slot),
    ['A', 'B', 'C'],
  );
  assert.equal(stillThree.length, MAX_PR_CASES);

  // 途中を削除すると A, B に詰め直される
  const edited = three.map((p, i) => ({ ...p, title: `PR-${i + 1}` }));
  const afterRemoveMiddle = removePrCase(edited, 1);
  assert.deepEqual(
    afterRemoveMiddle.map((p) => [p.slot, p.title]),
    [
      ['A', 'PR-1'],
      ['B', 'PR-3'],
    ],
  );
});

test('A1: 未記入の項目はすべて「未確認」として扱われる', () => {
  const blank = createBlankDiagnosis();
  assert.equal(textOrUnverified(''), '未確認');
  assert.equal(textOrUnverified('   '), '未確認');
  assert.equal(formatPrManualWork(blank.prCases[0]), '未確認');

  const md = buildDiagnosisMarkdown(blank);
  assert.match(md, /\| A（未確認） \| 未確認 \| 未確認 \| 未確認 \|/);
});

test('A2: 担当・期待値などが不足している間は合意済みにできず、不足時に自動解除される', () => {
  const blank = createBlankDiagnosis();
  const evalBlank = evaluateDiagnosis({ ...blank, agreed: true });
  assert.equal(evalBlank.canAgree, false);
  assert.equal(evalBlank.effectiveAgreed, false);
  assert.equal(evalBlank.status, 'incomplete');
  assert.ok(evalBlank.missing.some((m) => m.id === 'specExpected'));
  assert.ok(evalBlank.missing.some((m) => m.id === 'humanDecisionOwner'));
  assert.ok(evalBlank.missing.some((m) => m.id === 'handoffOwner'));

  const guarded = enforceAgreementGuard({ ...blank, agreed: true });
  assert.equal(guarded.agreed, false);

  // 架空例は必須項目が揃っているが、初期状態は未合意かつ不具合版・修正版とも未実行
  const sample = createInvoiceCsvSample();
  assert.equal(sample.isSample, true);
  assert.equal(sample.agreed, false);
  assert.equal(sample.buggyCheck.status, 'not_run');
  assert.equal(sample.fixedCheck.status, 'not_run');

  const evalSample = evaluateDiagnosis(sample);
  assert.equal(evalSample.missing.length, 0);
  assert.equal(evalSample.canAgree, true);
  assert.equal(evalSample.effectiveAgreed, false);
  assert.equal(evalSample.status, 'ready_unagreed');
  assert.equal(evalSample.totalAuthorMinutes, 10);
  assert.equal(evalSample.totalReviewerMinutes, 27);

  // 合意してもテスト未実行なら「合意済み（テスト未実行）」と明示される
  const agreedSample = evaluateDiagnosis({ ...sample, agreed: true });
  assert.equal(agreedSample.effectiveAgreed, true);
  assert.equal(agreedSample.status, 'agreed_not_run');
  assert.equal(agreedSample.statusLabel, '合意済み（テスト未実行）');

  // 合意後に期待値や例外担当を消すと合意が自動で取り消される
  const clearedExpected = enforceAgreementGuard({
    ...sample,
    agreed: true,
    specExpected: '   ',
  });
  assert.equal(clearedExpected.agreed, false);
  assert.equal(evaluateDiagnosis(clearedExpected).effectiveAgreed, false);
});

test('A3: 案件切替・消去で前の状態が残らず、必要なセクションだけをMarkdown出力できる', () => {
  const sampleA = createInvoiceCsvSample();
  sampleA.prCases[0].title = '書き換えたPR';
  const sampleB = createInvoiceCsvSample();
  assert.equal(sampleB.prCases[0].title, '明細の抽出');

  const blank = createBlankDiagnosis();
  assert.equal(hasAnyInput(blank), false);

  const partialMd = buildDiagnosisMarkdown(sampleB, {
    header: false,
    past_prs: false,
    spec: true,
    next_check: false,
    human_decision: false,
    handoff: true,
  });
  assert.match(partialMd, /## 合意した仕様/);
  assert.match(partialMd, /## 引き継ぎ/);
  assert.doesNotMatch(partialMd, /## 今、誰が何を確かめているか/);
  assert.doesNotMatch(partialMd, /## 次のPRで試す検査/);
});

test('Phase2: コンソール連携は空欄と架空例から候補を作らず、入力状態と未実行検査を正確に分類する', () => {
  // 空欄からは候補を作らない
  const blank = createBlankDiagnosis();
  assert.equal(summarizeReviewForConsole(blank), null);

  // 架空例からは未合意でも合意済みでも候補を作らない
  const sample = createInvoiceCsvSample();
  assert.equal(summarizeReviewForConsole(sample), null);
  assert.equal(summarizeReviewForConsole({ ...sample, agreed: true }), null);

  // 実案件で途中まで記入した状態 → 「次に未記入の項目を開く」
  const partial = {
    ...blank,
    stopManualAction: '取消済み請求を除いた合計を電卓で確認する',
  };
  const partialSummary = summarizeReviewForConsole(partial);
  assert.ok(partialSummary);
  assert.equal(partialSummary.actionKind, 'missing_field');
  assert.equal(partialSummary.isUnverifiedCheck, false);
  assert.equal(partialSummary.targetFieldId, 'field-pr-0-title');

  // 実案件で3件中2件が手確認あり・必須項目は揃っているが未合意 → 「PR診断を続ける」
  const realUnagreed = {
    ...sample,
    isSample: false,
    agreed: false,
  };
  const unagreedSummary = summarizeReviewForConsole(realUnagreed);
  assert.ok(unagreedSummary);
  assert.equal(unagreedSummary.actionKind, 'continue');
  assert.equal(unagreedSummary.isUnverifiedCheck, false);
  assert.equal(unagreedSummary.targetFieldId, 'section-review-agreement');
  assert.equal(unagreedSummary.prCount, 3);
  assert.equal(unagreedSummary.manualCheckedCount, 2);

  // 合意後も未実行の検査があれば要確認に載せ、「合意した検査の実行記録を確認する」を返す
  const realAgreedNotRun = {
    ...realUnagreed,
    agreed: true,
  };
  const notRunSummary = summarizeReviewForConsole(realAgreedNotRun);
  assert.ok(notRunSummary);
  assert.equal(notRunSummary.actionKind, 'verify_execution');
  assert.equal(notRunSummary.isUnverifiedCheck, true);
  assert.equal(notRunSummary.targetFieldId, 'section-review-verification');
  assert.equal(notRunSummary.prCount, 3);
  assert.equal(notRunSummary.manualCheckedCount, 2);

  // 片方が確認済みでも、もう片方が未確認（記録なし・0件・起動失敗）なら要確認のまま
  const realPartiallyUnverified = {
    ...realAgreedNotRun,
    buggyCheck: { ...realAgreedNotRun.buggyCheck, status: 'observed_expected' },
    fixedCheck: { ...realAgreedNotRun.fixedCheck, status: 'unverified' },
  };
  const partialUnverifiedSummary = summarizeReviewForConsole(realPartiallyUnverified);
  assert.ok(partialUnverifiedSummary);
  assert.equal(partialUnverifiedSummary.actionKind, 'verify_execution');
  assert.equal(partialUnverifiedSummary.isUnverifiedCheck, true);

  // 不具合版・修正版の両方で期待どおりの確認が記録されたら要確認から外れる
  const realBothVerified = {
    ...realAgreedNotRun,
    buggyCheck: { ...realAgreedNotRun.buggyCheck, status: 'observed_expected' },
    fixedCheck: { ...realAgreedNotRun.fixedCheck, status: 'observed_expected' },
  };
  const verifiedSummary = summarizeReviewForConsole(realBothVerified);
  assert.ok(verifiedSummary);
  assert.equal(verifiedSummary.actionKind, 'continue');
  assert.equal(verifiedSummary.isUnverifiedCheck, false);
});

test('A3: ビルド済み review.html バンドルに外部通信・API・WS・ブラウザ保存が含まれない', () => {
  const distDir = path.resolve(import.meta.dirname, '../ui/dist');
  const reviewHtmlPath = path.join(distDir, 'review.html');
  assert.ok(fs.existsSync(reviewHtmlPath), 'ui/dist/review.html must exist after UI build');

  const html = fs.readFileSync(reviewHtmlPath, 'utf8');
  const directRefs = [...html.matchAll(/(?:src|href)="\/(assets\/[^"]+)"/g)].map((m) => m[1]);
  assert.ok(directRefs.length >= 2, 'review.html should reference built JS and CSS assets');

  // 共有チャンクも含めて review.html から辿れるすべての JS を検査する
  const visited = new Set(directRefs);
  const queue = [...directRefs];
  while (queue.length > 0) {
    const rel = queue.pop();
    if (!rel || !rel.endsWith('.js')) continue;
    const code = fs.readFileSync(path.join(distDir, rel), 'utf8');
    for (const match of code.matchAll(/(?:from|import)\s*["']\.\/([^"']+\.js)["']/g)) {
      const next = `assets/${match[1]}`;
      if (!visited.has(next)) {
        visited.add(next);
        queue.push(next);
      }
    }
    assert.doesNotMatch(code, /\bfetch\s*\(/, `${rel} must not call fetch()`);
    assert.doesNotMatch(code, /new\s+WebSocket\s*\(/, `${rel} must not open WebSocket`);
    assert.doesNotMatch(code, /\blocalStorage\b/, `${rel} must not access localStorage`);
    assert.doesNotMatch(code, /\bsessionStorage\b/, `${rel} must not access sessionStorage`);
    assert.doesNotMatch(code, /\bindexedDB\b/, `${rel} must not access indexedDB`);
    assert.doesNotMatch(code, /["']\/api\//, `${rel} must not reference /api/`);
  }
});
