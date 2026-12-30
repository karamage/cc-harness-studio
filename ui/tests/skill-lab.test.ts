import assert from 'node:assert/strict';
import { test } from 'node:test';
import { addTrial, affectsLab, countTrials, forget, judge, type LabSide, missingJobs, percent, recordOf, score, type TrialRecords, type TriggerReport } from '../src/workbench/skillLab.ts';

const side = (fingerprint: string, name = 'db'): LabSide => ({ name, fingerprint, skills: [], hidden: null, note: null, candidates: [] });
const make = (before: LabSide | null): TriggerReport => ({
  repo_root: '/r',
  skills: [],
  skill: 'x/SKILL.md',
  tests_path: 't',
  errors: [],
  cases: [
    { prompt: '追加', should_trigger: true, path: 't', line: 1 },
    { prompt: 'レビュー', should_trigger: false, path: 't', line: 2 },
  ],
  before,
  after: side('new'),
});
const add = (r: TrialRecords, fingerprint: string, prompt: string, ...picks: string[][]) =>
  picks.reduce((acc, skills) => addTrial(acc, 'm', { type: 'result', fingerprint, prompt, skills, model: 'real' }), r);

test('適合率・再現率・競合を、回ごとの結果から数える', () => {
  const report = make(null);
  let r = add({}, 'new', '追加', ['db'], ['ship', 'db'], ['ship'], []);
  r = add(r, 'new', 'レビュー', ['db'], [], ['ship']);
  const s = score(report, report.after!, r, 'm');
  assert.equal(s.precision, 2 / 3);
  assert.equal(s.recall, 2 / 4);
  // 選ばれてほしくない依頼で別の Skill が選ばれるのは、競合ではない
  assert.deepEqual(s.rivals, [['ship', 2]]);
  assert.equal(s.evaluated, 2);
  assert.equal(judge(report.cases[0], report.after!, recordOf(r, report.after!, 'm', '追加')).verdict, 'mixed');
});

test('答えのない回は、選ばれなかった回に数えない', () => {
  const report = make(null);
  const r = addTrial({}, 'm', { type: 'failed', fingerprint: 'new', prompt: 'レビュー', message: 'timeout' });
  const s = score(report, report.after!, r, 'm');
  assert.deepEqual([s.precision, s.recall, s.trials, s.failures], [null, null, 0, 1]);
  assert.equal(judge(report.cases[1], report.after!, recordOf(r, report.after!, 'm', 'レビュー')).verdict, 'none');
  assert.equal(percent(null), '—');
});

test('一覧が変わっていない側の結果は使い回し、足りない回だけ尋ねる', () => {
  const report = make(side('old'));
  const r = add(add({}, 'old', '追加', [], [], []), 'old', 'レビュー', [], []);
  assert.deepEqual(missingJobs(report, r, 'm', 3), [
    { side: 'before', prompt: 'レビュー', times: 1 },
    { side: 'after', prompt: '追加', times: 3 },
    { side: 'after', prompt: 'レビュー', times: 3 },
  ]);
  // 別のモデルの結果は混ぜない
  assert.equal(countTrials(missingJobs(report, r, 'other', 3)), 12);
  assert.equal(countTrials(missingJobs(report, forget(report, r, 'm', { prompts: ['追加'] }), 'm', 3, ['追加'])), 6);
  assert.deepEqual(forget(report, r, 'm', { failuresOnly: true }), r);
});

test('一覧に関わるファイルだけを下書きとして送る', () => {
  assert.ok(affectsLab('.claude/skills/a/SKILL.md') && affectsLab('.harness/skill-tests/a.yaml') && affectsLab('.claude/commands/x/y.md'));
  assert.ok(!affectsLab('AGENTS.md') && !affectsLab('.claude/skills/a/references/x.md'));
});
