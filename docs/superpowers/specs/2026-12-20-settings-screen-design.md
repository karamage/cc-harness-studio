# 設定画面 設計

## 背景

- デスクトップ版はスタジオサーバーを `127.0.0.1:0`（毎回ランダムポート）で起動する。オリジンが毎回変わるため、localStorage に保存した言語設定 (`hc_studio_locale`) が次回起動時に読めず、毎回言語を切り替え直す必要がある。
- `claude -p` を使う機能は 3 つあるが、モデルを永続的に選べない。
  - Execution Lab の AI タスク: 実行ごとのセレクトはあるが毎回 `default` に戻る。
  - PR レビューの AI 深掘り分析 (`pr_review::ai_deep`): UI から `'sonnet'` 固定で送っている。
  - PR レビューの改善案生成 (`pr_review::ai_plan`): 同じく `'sonnet'` 固定。

## ゴール

1. 言語とモデルの設定を、ポートに依存しない場所へ保存し、再起動後も維持する。
2. `claude -p` を使う各機能ごとに既定モデルを選べるようにする。エイリアスに加えて任意のモデル ID も指定できる。
3. ネイティブメニューの表示言語も保存した言語に合わせる。

## 保存と API

- 保存先: `<config_dir>/CC Harness Studio/settings.json`（macOS: `~/Library/Application Support/CC Harness Studio/settings.json`）。`HC_STUDIO_CONFIG_DIR` で上書きできる（`recent.json` と同じ規則）。
- 形式:

  ```json
  {
    "version": 1,
    "locale": "ja",
    "models": {
      "exec_lab": "default",
      "pr_review_deep": "sonnet",
      "pr_review_plan": "sonnet"
    }
  }
  ```

- `locale` は `"ja" | "en" | null`。`null`（未保存）のときは従来の判定（クエリ → localStorage → ブラウザ／OS 言語）に任せる。
- `models` の既定値は現在の挙動に合わせる: `exec_lab = default`、`pr_review_deep = sonnet`、`pr_review_plan = sonnet`。
- 読み込みでファイルが無い・壊れている・項目が欠けている場合は既定値で補う（起動を止めない）。不正なモデル ID が保存されていた場合、その項目だけ既定値に戻す。
- 書き込みは一時ファイルに書いてから rename する。
- このファイルはアプリ自身の設定であり、対象リポジトリの外にある。`hc_core::sandbox` の Allowlist は対象リポジトリへの書き込みを縛る規則なので、`recent.json` と同じ扱いとし sandbox は通さない。
- 実装は `crates/hc-studio/src/settings.rs` に置く。
- API:
  - `GET /api/settings` → 現在の設定。
  - `PUT /api/settings` → 設定全体を受け取り、検証してから保存し、保存後の設定を返す。不正な値は 400。保存後に WebSocket へ `SettingsChanged { settings }` を流す。

## モデル指定

- `hc_core::ir::ModelChoice` に `Custom(String)` を追加する。`Copy` は外す。
- serde は文字列で表す。`"default" | "sonnet" | "opus" | "haiku"` は既存のバリアント、それ以外は `Custom`。既存のリクエスト形式と互換。
- `Custom` の ID は `[A-Za-z0-9._:\[\]-]`、1〜100 文字、先頭が `-` でないことを検証する。デシリアライズ時に検証し、違反はエラーにする（`claude` の別オプションとして解釈されるのを防ぐ）。
- `cli_alias()` は `Option<&str>` を返し、`Custom` はその ID を返す。
- `build_readonly_claude_args` などは `&ModelChoice` を受け取る。

## 各機能への反映

- PR レビュー (`/api/pr-review/ai-analyze`, `/api/pr-review/ai-plan`): リクエストの `model` を `Option<ModelChoice>` にし、省略時はサーバーが設定値 (`pr_review_deep` / `pr_review_plan`) を使う。UI からは `model` を送らない。
- Execution Lab: 実行ごとのセレクトは残す。初期値は設定値 `exec_lab`。その回だけ変更でき、変更しても設定は書き換えない。セレクトにはカスタム ID の入力欄も付ける。

## UI

- `ui/src/settings/` に API クライアント・コンテキスト (`SettingsProvider`)・`SettingsModal.tsx` を置く。
- ヘッダーに歯車ボタンを置き、モーダルを開く。⌘, でも開く（ブラウザ版は keydown、デスクトップ版はネイティブメニューから `hc:open-settings` イベント）。
- モーダルの内容:
  - 言語: JA / EN。
  - モデル: 機能ごとに 1 行。Default / Sonnet / Opus / Haiku / カスタム（ID 入力欄）。
  - 変更は即時保存する（保存ボタンを持たない）。カスタム ID は入力確定時（blur / Enter）に保存し、不正ならエラーを表示して保存しない。
- ヘッダーの既存の言語切り替えも残し、どちらで変えても保存される。
- `I18nProvider`: 起動時に `/api/settings` を読み、`locale` が保存されていればそれを使う（`?lang=` クエリは引き続き最優先）。`setLocale` は PUT で保存する。localStorage はキャッシュとして書き続ける（初回描画のちらつきを減らすため）。

## ネイティブメニュー

- 起動時の言語は `settings.json` の `locale`、未保存なら従来どおり OS 言語。
- App メニューに「設定…」/「Settings…」（⌘,）を追加し、クリックで `window.dispatchEvent(new CustomEvent('hc:open-settings'))` を `evaluate_script` する。
- WebSocket の `SettingsChanged` を受けて、言語が変わっていればメニューを作り直す（`RepoChanged` と同じ経路）。

## テスト

- Rust:
  - `ModelChoice` の serde 互換（エイリアス、カスタム、不正 ID の拒否）と `--model` 引数の組み立て。
  - settings の既定値・往復・壊れたファイル・不正なモデル ID の扱い。
  - `GET/PUT /api/settings` と、PR レビュー API の `model` 省略時に設定値が使われること。
- UI: `npm run build` で型検査。
- 実機: デスクトップアプリを再起動しても言語とモデル設定が残ることを確認する。

## 対象外

- Context & Bundles のサブエージェント定義の `model` フィールド（対象リポジトリのファイル内容であり、本設定とは無関係）。
- effort など `--model` 以外の CLI オプション。
