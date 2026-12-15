# MCP Sync の設計判断

調査対象は [CC Switch の 4da6f08](https://github.com/farion1231/cc-switch/tree/4da6f08a5d3f9cbdd4fd63936f5cc6898a72007d)。MIT ライセンスの同プロジェクトから、複数ツールの設定を横断して比較・選択する操作を参考にした。実装、テストデータ、画面は CC Harness Studio 用に新規作成した。

## 何を取り込むか

| 調査箇所 | CC Switch の設計 | Studio での判断 |
|---|---|---|
| [MCP サービス](https://github.com/farion1231/cc-switch/blob/4da6f08/src-tauri/src/services/mcp.rs) | 各アプリから未管理のサーバーを検出し、保存した定義を選択先に反映する | 共有設定は Git のファイルを正本にする。別の DB や常駐同期は設けず、比較のたびに読み直す |
| [アプリ別マトリクス](https://github.com/farion1231/cc-switch/blob/4da6f08/src/components/mcp/AppMatrix.tsx) | 検索・絞り込みと列単位の一括操作を組み合わせる | 表示中の不足分を列ごとに選択する。選択と書き込みの間に差分確認を置く |
| [Codex 変換](https://github.com/farion1231/cc-switch/blob/4da6f08/src-tauri/src/mcp/codex.rs) と [回帰テスト](https://github.com/farion1231/cc-switch/blob/4da6f08/src-tauri/tests/integration/golden/mcp_bytes.rs) | 通信方式によって設定項目を変換し、既存設定の保持を検証する | 標準入出力と HTTP の共通部分だけを変換する。固有項目がある定義は丸ごと保留する |
| [プロンプト](https://github.com/farion1231/cc-switch/blob/4da6f08/src-tauri/src/services/prompt.rs) と [スキル](https://github.com/farion1231/cc-switch/blob/4da6f08/src-tauri/src/services/skill.rs) | 既存内容の退避、インポート、アプリ別の反映を行う | Studio の差分・スナップショットを再利用する。指示ファイルやスキルの一括置き換えは行わない |
| [プロバイダー](https://github.com/farion1231/cc-switch/tree/4da6f08/src-tauri/src/services/provider) と [利用量](https://github.com/farion1231/cc-switch/tree/4da6f08/src-tauri/src/services/usage_stats) | 個人の接続先、アカウント、利用履歴を扱う | チームが PR で検証できる設定を優先する。認証情報の保管、通信の中継、セッション履歴の収集は対象外とした |

## 比較と書き込み

1. 選択した 2〜3 ツールのプロジェクト設定を読み、同名の定義をまとめる。対象外のツールは判定に参加しない。
2. 既存の定義に固有設定や認証関連の項目があれば要確認にする。比較可能な定義が異なる場合は、コマンド・引数・URL・通信方式のどれが異なるかを示す。多数決や先勝ちで決めない。
3. 定義が一致し、不足しているクライアントがあれば、追加先を選べる。JSON は対象オブジェクトの先頭に挿入し、TOML はテーブルを末尾に追記する。再解析した結果が「元の全定義＋選択した追加分」に一致しなければ停止する。
4. プレビューには追加分だけを返す。Studio の適用時にはプロジェクト、比較対象、元ファイルの内容、選択を再照合する。受信した差分の本文は書き込みに使わない。復元用のスナップショットには旧ファイル全体を保存する。
5. 同じ判定をデスクトップに依存しない CLI から呼び出す。CI で差異を検出しても設定は変更しない。

[実行例と制約](../examples/mcp-drift/README.md) · [コアのテスト](../crates/hc-core/tests/mcp.rs) · [CLI のテスト](../crates/hc-mcp/tests/cli.rs)
