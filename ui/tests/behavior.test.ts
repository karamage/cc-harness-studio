import assert from 'node:assert/strict';
import { test } from 'node:test';
import { type BehaviorDiff, type CaseChange, type CaseDiff, direction, mergeCases, sortDiffs, summarize } from '../src/workbench/behavior.ts';
import type { CaseStatus, Outcome } from '../src/workbench/harnessTests.ts';

const side = (actual: Outcome | null, status: CaseStatus, stage: string, matching = 'matched') => ({ actual, status, given: { stage }, matching: { status: matching } });
const diff = (id: string, change: CaseChange, before: Outcome | null, after: Outcome | null, status: CaseStatus, stage = 'PreToolUse') =>
  ({ id, change, before: side(before, 'passed', stage), after: side(after, status, stage) }) as unknown as CaseDiff;
const report = (fingerprint: string, cases: CaseDiff[]) =>
  ({ fingerprint, cases, dropped_tests: [], errors: [], contexts: [], skills: [], agents: [], permissions: [] }) as unknown as BehaviorDiff;

test('結果が変わったケースを先頭に、変わらないケースを最後に並べる', () => {
  const list = [
    diff('same', 'unchanged', 'blocked', 'blocked', 'passed'),
    diff('wait', 'not_run', null, null, 'not_run'),
    diff('already', 'unchanged', 'allowed', 'allowed', 'failed'),
    diff('fixed', 'changed', 'allowed', 'blocked', 'passed'),
    diff('unknown', 'undetermined', null, null, 'undetermined'),
    diff('broken', 'changed', 'blocked', 'not_matched', 'failed'),
  ];
  assert.deepEqual(sortDiffs(list).map((c) => c.id), ['broken', 'fixed', 'already', 'unknown', 'wait', 'same']);
  const n = summarize(report('a', list));
  assert.deepEqual([n.changed, n.opens, n.stops, n.failed, n.broken, n.not_run, n.undetermined, n.unchanged], [2, 1, 1, 2, 1, 1, 1, 2]);
});

test('通る・止まるの向きは、両方の結果が分かっていて、操作を止めるイベントのときだけ示す', () => {
  assert.equal(direction(diff('a', 'changed', 'blocked', 'not_matched', 'failed')), 'opens');
  // Hook の失敗は操作を止めない
  assert.equal(direction(diff('a', 'changed', 'blocked', 'error', 'failed')), 'opens');
  assert.equal(direction(diff('a', 'changed', 'not_matched', 'ask', 'passed')), 'stops');
  assert.equal(direction(diff('a', 'changed', 'allowed', 'not_matched', 'failed')), null);
  assert.equal(direction(diff('a', 'changed', null, 'not_matched', 'failed')), null);
  assert.equal(direction(diff('a', 'changed', 'blocked', 'allowed', 'failed', 'PostToolUse')), null);
  const missing = { ...diff('a', 'changed', 'blocked', null, 'failed'), after: side(null, 'failed', 'PreToolUse', 'missing') } as unknown as CaseDiff;
  assert.equal(direction(missing), 'opens');
});

test('1 件だけの再実行では、内容が同じ間だけほかの結果を残す', () => {
  const ran = report('a', [diff('x', 'unchanged', 'blocked', 'blocked', 'passed'), diff('y', 'unchanged', 'blocked', 'blocked', 'passed')]);
  const next = (f: string) => report(f, [diff('x', 'not_run', null, null, 'not_run'), diff('y', 'changed', 'blocked', 'allowed', 'failed')]);
  assert.deepEqual(mergeCases(ran, next('a'), ['y']).cases.map((c) => c.change), ['unchanged', 'changed']);
  assert.deepEqual(mergeCases(ran, next('b'), ['y']).cases.map((c) => c.change), ['not_run', 'changed']);
  assert.deepEqual(mergeCases(ran, next('a')).cases.map((c) => c.change), ['not_run', 'changed']);
});
