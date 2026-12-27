// `npm test`（`ui/`） で動かす（Node 22.18 以降は TypeScript をそのまま実行できる）。
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { applyHunks, countChanges, inlineRange, parseHunks } from '../src/workbench/diff.ts';
import { fuzzy } from '../src/workbench/fuzzy.ts';
import { estimateTokens, findRefs, joinPath, liveFindings, parseFrontmatter } from '../src/workbench/harness.ts';

const OLD = 'a\nb\nc\nd\ne\nf\ng\nh\ni\nj';
const NEW = 'a\nB\nc\nd\ne\nf\ng\nh\ni\nj\nk';
const DIFF = `--- a/x
+++ b/x
@@ -1,5 +1,5 @@
 a
-b
+B
 c
 d
 e
@@ -8,3 +8,4 @@
 h
 i
 j
+k
`;

test('ハンクを選んで当てられる', () => {
  const h = parseHunks(DIFF);
  assert.equal(h.length, 2);
  assert.deepEqual(countChanges(h), { add: 2, del: 1 });
  assert.equal(applyHunks(OLD, NEW, h, [false, false]), OLD);
  assert.equal(applyHunks(OLD, NEW, h, [true, true]), NEW);
  assert.equal(applyHunks(OLD, NEW, h, [true, false]), OLD.replace('b', 'B'));
});

test('本文が @@ や --- で始まってもハンクの区切りと間違えない', () => {
  const h = parseHunks('--- a/x\n+++ b/x\n@@ -1,1 +1,2 @@\n --- \n+@@ -9,9 +9,9 @@\n');
  assert.equal(h.length, 1);
  assert.deepEqual(h[0].lines.map((l) => l.kind), ['ctx', 'add']);
});

test('行内の変更範囲', () => {
  assert.deepEqual(inlineRange('foo bar', 'foo baz'), { a: [6, 7], b: [6, 7] });
  assert.deepEqual(inlineRange('aa', 'aaa'), { a: [2, 2], b: [2, 3] });
});

test('曖昧検索は単語の先頭と連続一致を優先する', () => {
  const rank = (q: string, xs: string[]) =>
    xs
      .map((x) => ({ x, m: fuzzy(q, x) }))
      .filter((r) => r.m)
      .sort((a, b) => b.m!.score - a.m!.score)
      .map((r) => r.x);
  assert.equal(rank('agents', ['packages/api/AGENTS.md', 'AGENTS.md', 'src/magents.ts'])[0], 'AGENTS.md');
  assert.deepEqual(rank('api agents', ['AGENTS.md', 'packages/api/AGENTS.md']), ['packages/api/AGENTS.md']);
  assert.equal(rank('sj', ['.claude/settings.json']).length, 1);
  assert.equal(fuzzy('zzz', 'AGENTS.md'), null);
});

test('トークン数はサーバーと同じ式', () => {
  assert.equal(estimateTokens(''), 0);
  assert.equal(estimateTokens('hello world'), 3);
  assert.equal(estimateTokens('日本語'), 3);
});

test('参照を解決する', () => {
  const files = new Set(['docs/a.md', 'pkg/docs/b.md', '.claude/skills/ship/SKILL.md']);
  const refs = findRefs(
    'see @docs/a.md and @docs/b.md, [x](../docs/a.md) `ship` mail a@b.md ![i](z.md)',
    'pkg/AGENTS.md',
    (p) => files.has(p),
    new Map([['ship', '.claude/skills/ship/SKILL.md']]),
  );
  assert.deepEqual(refs.map((r) => r.path), ['docs/a.md', 'pkg/docs/b.md', 'docs/a.md', '.claude/skills/ship/SKILL.md']);
  assert.equal(joinPath('a', '../../x'), null);
});

test('入力中の問題を見つける', () => {
  const none = () => false;
  const codes = (t: string, p: string, r: 'agent' | 'skill' | null = null) => liveFindings(t, p, r, none).map((f) => f.code);
  assert.deepEqual(codes('x @docs/no.md', 'AGENTS.md'), ['BROKEN_IMPORT']);
  assert.deepEqual(codes('# no frontmatter', '.claude/agents/a.md', 'agent'), ['FRONTMATTER']);
  assert.deepEqual(codes('---\nname: a\ndescription: b\n---\n', '.claude/skills/a/SKILL.md', 'skill'), []);
  assert.deepEqual(codes('{"a": }', '.mcp.json'), ['JSON']);
  assert.equal(parseFrontmatter('---\nname: a\n---\nbody')?.keys.get('name')?.value, 'a');
});
