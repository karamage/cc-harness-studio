import assert from 'node:assert/strict';
import { test } from 'node:test';
import { unwrapResponse } from '../src/keepAlive.ts';

test('通常の応答はそのまま返す', () => {
  assert.deepEqual(unwrapResponse(200, false, '{"status":"ok"}'), { status: 200, data: { status: 'ok' } });
  assert.deepEqual(unwrapResponse(500, false, 'oops'), { status: 500, data: {} });
});

test('長引いた応答は、空白を読み飛ばして元のステータスと本文に戻す', () => {
  assert.deepEqual(unwrapResponse(200, true, '   {"status":400,"body":{"error":"失敗"}}'), {
    status: 400,
    data: { error: '失敗' },
  });
});

test('途中で切れた応答を成功とみなさない', () => {
  assert.equal(unwrapResponse(200, true, '    ').status, 502);
});
