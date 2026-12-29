/** 時間のかかる応答の受け取り方。サーバー側は `crates/hc-studio/src/keep_alive.rs`。 */
export const KEEP_ALIVE_HEADER = 'x-hc-keep-alive';

type Json = any;

/**
 * 長引いた処理は、空白を送り続けた後に `{"status":…,"body":…}` で包んで返ってくる。
 * 包まれていない応答と同じ形に戻す。
 */
export function unwrapResponse(
  status: number,
  wrapped: boolean,
  text: string,
): { status: number; data: Json } {
  let data: Json;
  try {
    data = JSON.parse(text);
  } catch {
    // 包みが途中で切れた場合、HTTP の 200 を成功とみなさない
    return { status: wrapped ? 502 : status, data: {} };
  }
  return wrapped ? { status: data.status, data: data.body ?? {} } : { status, data };
}
