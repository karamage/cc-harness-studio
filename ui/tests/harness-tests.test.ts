import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type CaseStatus, mergeListed, mergeRan, sortCases, type TestReport } from '../src/workbench/harnessTests.ts';

const report = (fingerprint: string, ...statuses: CaseStatus[]) =>
  ({ repo_root: '/r', fingerprint, errors: [], cases: statuses.map((status, i) => ({ id: `t#${i}`, status })) }) as unknown as TestReport;
const statuses = (r: TestReport) => r.cases.map((c) => c.status);

test('内容が変わらない再スキャンでは実行結果を残し、変わったら未実行に戻す', () => {
  const ran = report('a', 'passed', 'failed');
  assert.deepEqual(statuses(mergeListed(ran, report('a', 'not_run', 'not_run'))), ['passed', 'failed']);
  assert.deepEqual(statuses(mergeListed(ran, report('b', 'not_run', 'not_run'))), ['not_run', 'not_run']);
  assert.deepEqual(statuses(mergeListed({ ...ran, repo_root: '/other' }, report('a', 'not_run'))), ['not_run']);
});

test('1 件だけの再実行では、有効な間だけほかの結果を残す', () => {
  const ran = report('a', 'passed', 'failed');
  assert.deepEqual(statuses(mergeRan(ran, report('a', 'not_run', 'passed'), ['t#1'])), ['passed', 'passed']);
  assert.deepEqual(statuses(mergeRan(ran, report('b', 'not_run', 'passed'), ['t#1'])), ['not_run', 'passed']);
  assert.deepEqual(statuses(mergeRan(ran, report('a', 'passed', 'passed'))), ['passed', 'passed']);
});

test('直す必要があるものを先に並べる', () => {
  assert.deepEqual(
    sortCases(report('a', 'passed', 'not_run', 'failed', 'undetermined').cases).map((c) => c.id),
    ['t#2', 't#3', 't#1', 't#0'],
  );
});
