// クリップボードへの書き込み。
// WebKit（Safari / WKWebView）はクリック直後の同期区間で呼ばれた書き込みしか許さず、
// API 応答を await してから writeText すると NotAllowedError になる。
// 本文をサーバーから取ってくる場合は Promise のまま渡し、クリックの同期区間で
// ClipboardItem に包んで書き込みを開始する。
export async function copyText(source: string | Promise<string>): Promise<void> {
  if (typeof source === 'string') {
    await navigator.clipboard.writeText(source);
    return;
  }
  if (typeof ClipboardItem === 'undefined' || !navigator.clipboard?.write) {
    // ClipboardItem が無い環境では取得後に書き込む（WebKit 以外は通る）
    await navigator.clipboard.writeText(await source);
    return;
  }
  const blob = source.then((text) => new Blob([text], { type: 'text/plain' }));
  const writing = navigator.clipboard.write([new ClipboardItem({ 'text/plain': blob })]);
  // 本文の取得失敗は書き込み側の汎用エラーより原因が分かるので先に報告する
  const [fetched, written] = await Promise.allSettled([source, writing]);
  if (fetched.status === 'rejected') throw fetched.reason;
  if (written.status === 'rejected') throw written.reason;
}
