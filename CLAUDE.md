# CLAUDE.md

**CC Harness Studio** — AIを自律的に動かすための統合ハーネス設計・配線・検証スタジオ。
Rust Native Engine (`hc-core` / `hc-runtime` / `hc-spec` / `hc-prose` / `hc-doctor` / `cc-harness-studio`) + WKWebView ネイティブデスクトップ (`tao` / `wry`) + ローカル Web スタジオ (`axum` + WebSocket) + React 19 / `@xyflow/react` / CodeMirror 6 で構築されている。

## コマンド

```bash
cargo run -p hc-mcp -- examples/mcp-drift    # MCP 設定の横断比較（単体 CLI）
cargo test --workspace                       # Rust コア・ランタイムの全テスト
cd ui && npm run build                       # React Studio UI の型検査＋本番ビルド
cd ui && npm test                            # エディタの純粋関数のテスト
cargo run -p cc-harness-studio -- studio     # ローカル Web スタジオ起動 (http://127.0.0.1:4173)
cargo run -p cc-harness-studio -- review     # 対象repoの直近1ヶ月のPRレビュー診断＆機械化改善リスト CLI
cargo run -p cc-harness-studio -- review --ai --ai-preflight  # 環境チェックと指摘の分類を claude -p で行う
cargo run -p cc-harness-studio -- check      # ヘッドレス静的ハーネス診断 CLI
cargo run -p cc-harness-studio -- doctor     # harness-doctor 7領域43ルール静的環境診断 CLI
cargo run -p cc-harness-studio -- test examples/pocket-ledger  # .harness/tests のハーネス単体テスト CLI（--no-exec で照合のみ）
cargo run -p cc-harness-studio -- compile    # ループグラフのハーネスコンパイル CLI
scripts/bundle.sh                            # ui/dist + Release バイナリ + target/CC Harness Studio.app 生成
```

## アーキテクチャ構成

- `crates/hc-core` — UI・ネットワーク非依存のコアエンジン。Unified Harness Graph IR (`ir.rs`)、高速スキャナ (`scan.rs`)、コンテキスト積層シミュレータ＆重複統合 (`simulator.rs`)、Soft-to-Hard ルール抽出＆フック生成 (`rules.rs`)、ロスレス双方向ループパーサ (`workflow.rs`)、ハーネスコンパイラ (`compiler.rs`)、アクション直結診断＆Quick Fix (`lint.rs`)、ダイレクト配線＆資産作成 (`wiring.rs`)、Scoped Harness Sandbox 書き込み＆スナップショット復元 (`sandbox.rs`)、エディタ用のファイル一覧・横断検索・複数ファイルの変更案 (`files.rs`)、ハーネス単体テストの読み込みと設定の照合 (`harness_test.rs`、外部コマンドは起動しない)、変更案の適用前後の挙動の比較 (`behavior.rs`、`repo_copy.rs` の一時的な写しを使い、Hook は起動しない)、指示の切り出し・移動・Skill 名の変更と参照の更新 (`refactor.rs`、変更案を返すだけで書き込まない)、AI に見せる Skill の一覧・キーワード照合・依頼文 `.harness/skill-tests/*.yaml` の読み込みと編集 (`skill_trigger.rs`、照合は Context Simulator と共用)。
- `crates/hc-mcp` — デスクトップ非依存の MCP 比較・同期 CLI。Studio の `mcp` サブコマンドと同じ実装。
- `crates/hc-runtime` — 非同期実行エンジン。模擬 JSON ペイロードによるフックテストベンチ (`hook_test.rs`)、保存したハーネステストの実行と合否判定 (`harness_test.rs`)、依頼文ごとに AI が選ぶ Skill の評価 (`skill_trial.rs`、ツールもリポジトリも渡さない)、自律ループ検証ランナー (`loop_runner.rs`)、`claude -p --output-format stream-json` の読み取り専用隔離ストリーム実行器 (`ai_runner.rs`)、AI パネルの会話と編集ブロックの解釈 (`composer.rs`、ディスクへは書かない)。
- `crates/hc-spec` — meta-lang（GitHub `karamage/meta-lang` の git タグ `v0.1.2` に依存）統合。ライブ解析＆証明ビュー (`analyze.rs`)、バイト→UTF-16 オフセット変換 (`offsets.rs`)、アウトライン＆決定表抽出 (`outline.rs`)、exec 系チェックを除いた静的ゲート＆エクスポート (`gate.rs`)、仕様ファイル列挙＆テンプレート＆フック配線 (`workspace.rs`)。
- `crates/hc-prose` — rubicon（GitHub `karamage/rubicon` の git タグ `v0.1.1` に依存、内部で meta-lang `v0.2.1` を使う）統合。自然言語 Markdown 仕様書のライブ解析＆診断の UTF-16 変換 (`analyze.rs` / `offsets.rs`)、判定表の抜け・重なりの厳密列挙と状態機械の到達性分析 (`insight.rs`)、Gherkin・SARIF などの出力 (`scenes.rs`)、破壊的変更の検出 (`compat.rs`)、exec 系チェックを除いた静的ゲート (`gate.rs`)、仕様書の列挙＆テンプレート＆Stop フック配線 (`workspace.rs`)。
- `crates/hc-doctor` — harness-doctor（GitHub `karamage/harness-doctor` の git タグ `v0.2.0` に依存）統合。7 領域 43 ルールの静的・読み取り専用ハーネス環境診断 (`lib.rs`)、日英ルールカタログ＆オフライン解説 (`catalog.rs`)、秘密ファイル・シンボリックリンク遮断＆構造化フィールド行解決付き証拠インスペクタ (`inspector.rs`)、安全境界内の個別／一括 Quick Fix＆ベースライン保存 (`quickfix.rs`)、`cc-harness-studio doctor` CLI (`cli.rs`)。
- `crates/hc-studio` — ハイブリッドホスト。Axum REST + WebSocket API (`server.rs`、Spec Studio 用 `/api/spec/*` は `spec_api.rs`、Prose Studio 用 `/api/prose/*` は `prose_api.rs`、Harness Doctor 用 `/api/doctor/*` は `doctor_api.rs`、ユーザー設定 `/api/settings` は `settings_api.rs`、ハーネス単体テスト `/api/harness-tests*` は `harness_test_api.rs`、Skill の選択の評価 `/api/skill-lab/*` は `skill_lab_api.rs`、エディタ用 `/api/files*`・`/api/refactor/*`・`/api/composer/run`・`/api/ui-state` は `editor_api.rs`)、言語・`claude -p` モデル設定の永続化 (`settings.rs`、`<config_dir>/CC Harness Studio/settings.json`)、`notify` ファイルシステム監視 (`state.rs`)、macOS ネイティブ WKWebView ウィンドウ (`desktop.rs`)、ヘッドレス CLI (`main.rs`)。
- `ui/` — React 19 + TypeScript + Tailwind CSS v4 + `@xyflow/react` + CodeMirror 6 による統合スタジオUI（エディタ / Topology / Doctor / Loops / Context & Bundles / MCP Sync / Guardrails / Execution Lab / Spec Studio / Prose Studio + AI パネル・下のパネル・ステータスバー）。エディタと画面の枠は `ui/src/workbench/`、Spec Studio の言語定義・パネル群は `ui/src/spec/`、Prose Studio は `ui/src/prose/`、Harness Doctor は `ui/src/doctor/`。

## セキュリティ＆開発規則

- ファイル書き込みは必ず `hc_core::sandbox` を通し、Allowlist（`AGENTS.md`, `CLAUDE.md`, `.claude/**`, `**/SKILL.md` + `scripts/`/`references/`/`examples/`, `.harness/**`, `.claude/settings.json`, `.mcp.json`, `*.meta`, rubicon 規約の Markdown 仕様書 = `spec.md` / `*.spec.md` / `*.feature(.md)` / `specs/` 配下の `.md`）以外への書き込みおよび秘密ファイル・シンボリックリンク脱出を拒否する。
- MCP Sync の `hc_core::mcp` だけが、プロジェクト直下の `.codex/config.toml` と `.gemini/settings.json` に不足する定義を追加できる。汎用編集には開放せず、適用時に選択とファイルのハッシュを再照合し、`sandbox` で保存・復元する。
- `hc_runtime::ai_runner` の `claude -p` 実行には絶対に `Write` / `Edit` / `Bash` を付与しない（`Read,Grep,Glob` のみ + `LOCKDOWN_SETTINGS`）。
- すべての変更操作は事前に `TransactionPlan`（ユニファイド Diff）として提示し、適用時に自動スナップショットを作成する。
- Spec Studio・Prose Studio のゲート実行では `run` / `cases` / `forall` / `bind` など外部コマンドを起動するチェックを必ず除外する（`hc_spec::gate::run_static_gate` / `hc_prose::gate::run_static_gate`）。
- ハーネス単体テストは、設定の照合だけを自動で行う。Hook のコマンドは利用者が実行を選んだとき（画面の「実行」と CLI の `test`）だけ起動し、未実行・判定不能を合格に数えない。変更案の Hook は、リポジトリの写しの中で起動する。
- Skill の選択の評価は、利用者が実行を選んだときだけモデルを呼ぶ。応答がなかった回を「選ばれなかった」に数えない。
- AI の提案とエディタの編集は下書きとして `ui/src/workbench/store.ts` に持ち、差分を見せてから適用する。未保存の編集を再スキャンや画面の切り替えで捨てない。操作の品質基準は `docs/ux-quality.ja.md`。
- コメントは日本語で書く。

## リリース手順

- バージョン更新対象: `Cargo.toml`、`Cargo.lock`、`crates/hc-studio/assets/Info.plist`（`CFBundleShortVersionString` と `CFBundleVersion`）、`ui/package.json`、`ui/package-lock.json`、`docs/index.html`、`docs/ja/index.html`。
- 公証用の `xcrun notarytool` キーチェーンプロファイル名は `cc-harness-notary`（識別名のみで認証情報本体ではない）。`SIGN_IDENTITY` は `security find-identity -v -p codesigning` の `Developer ID Application` を使う。
- `ARCH=arm64` と `ARCH=x86_64` の両方で `SIGN_IDENTITY="..." NOTARY_PROFILE=cc-harness-notary scripts/release.sh` を実行し、`target/dist` の該当バージョン成果物 6 ファイルと `SHA256SUMS.txt` を `gh release create vX.Y.Z` で公開する。
