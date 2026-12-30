import assert from 'node:assert/strict';
import { test } from 'node:test';
import { ciStep, parseNaming, type RefactorForm, splitPaths, toAction } from '../src/workbench/refactor.ts';

const form = (f: Partial<RefactorForm>): RefactorForm => ({ name: 'release', description: '', paths: '', access: 'read', ...f });

test('項目が揃うまで変更案を作らない', () => {
  assert.equal(toAction('extract_skill', form({})), null);
  assert.equal(toAction('extract_skill', form({ name: 'Release', description: 'x' })), null);
  assert.equal(toAction('move_to_rule', form({ paths: ' \n' })), null);
  assert.deepEqual(toAction('rename_skill', form({ name: ' ship-it ' })), { kind: 'rename_skill', name: 'ship-it' });
  assert.deepEqual(toAction('extract_agent', form({ description: ' x ' })), { kind: 'extract_agent', name: 'release', description: 'x', access: 'read' });
});

test('波括弧の中のカンマではパスを分けない', () => {
  assert.deepEqual(splitPaths('src/**/*.{ts,tsx}, lib/**\n docs/*.md\n'), ['src/**/*.{ts,tsx}', 'lib/**', 'docs/*.md']);
});

test('AI の応答から名前と説明を読む', () => {
  assert.deepEqual(parseNaming('name: `db-migration`\ndescription: "列を追加: するとき"'), { name: 'db-migration', description: '列を追加: するとき' });
  assert.deepEqual(parseNaming('- **name**: a\n- **description**: b'), { name: 'a', description: 'b' });
  assert.equal(parseNaming('name: 移行\ndescription: b'), null);
  assert.equal(parseNaming('手順をまとめました'), null);
});

test('CI のステップは、つないだコマンドを 1 行ずつ実行する', () => {
  assert.equal(ciStep('pnpm test && pnpm lint'), '- name: Verify\n  run: |\n    pnpm test\n    pnpm lint\n');
});
