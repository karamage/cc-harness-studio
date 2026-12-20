# 設定画面 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 言語と `claude -p` 機能ごとのモデルを、ポートに依存しない `settings.json` に保存し、設定モーダルから変更できるようにする。

**Architecture:** `hc-studio/src/settings.rs` が `<config_dir>/CC Harness Studio/settings.json` を読み書きし、`StudioState` が現在値を保持する。`GET/PUT /api/settings` で UI と共有し、変更は WebSocket `settings_changed` で配信する。PR レビュー API は `model` 省略時に設定値を使い、デスクトップはメニュー言語を設定から決める。

**Tech Stack:** Rust (axum, serde, muda/tao/wry), React 19 + TypeScript + Tailwind v4

仕様: `docs/superpowers/specs/2026-12-20-settings-screen-design.md`

## Global Constraints

- コメントは日本語。
- `claude -p` に `Write` / `Edit` / `Bash` を付与しない（既存の `build_readonly_claude_args` を使い続ける）。
- カスタムモデル ID: `[A-Za-z0-9._:\[\]-]`、1〜100 文字、先頭 `-` 禁止。
- 既定モデル: `exec_lab = default`、`pr_review_deep = sonnet`、`pr_review_plan = sonnet`。
- `HC_STUDIO_CONFIG_DIR` で保存先を上書きできる。

---

### Task 1: `ModelChoice` に任意 ID を追加

**Files:**
- Modify: `crates/hc-core/src/ir.rs`（`ModelChoice`）
- Modify: `crates/hc-runtime/src/ai_runner.rs`、`crates/hc-studio/src/pr_review/{ai_deep,ai_plan,api}.rs`（参照渡しへ）

**Interfaces:**
- Produces: `enum ModelChoice { Default, Sonnet, Opus, Haiku, Custom(String) }`（`Clone`、非 `Copy`）。`ModelChoice::parse(&str) -> Result<ModelChoice, String>`、`fn as_str(&self) -> &str`、`fn cli_alias(&self) -> Option<&str>`。serde は文字列。
- `build_readonly_claude_args(prompt, schema, repo, model: &ModelChoice)`、`run_readonly_claude_json(..., model: &ModelChoice, ...)`。

- [ ] テスト: エイリアス／カスタムの往復、`"-x"`・空文字・101 文字・空白入りの拒否、`--model claude-opus-5-5` が引数に入る。
- [ ] 実装して `cargo test -p hc-core -p hc-runtime` が通る。

### Task 2: `settings.rs`（保存と検証）

**Files:**
- Create: `crates/hc-studio/src/settings.rs`
- Modify: `crates/hc-studio/src/main.rs`（`mod settings;`）、`state.rs`（`settings: RwLock<StudioSettings>`、`WsEvent::SettingsChanged { settings }`）

**Interfaces:**
- Produces:
  - `struct ModelSettings { exec_lab, pr_review_deep, pr_review_plan: ModelChoice }`
  - `struct StudioSettings { version: u32, locale: Option<SettingsLocale>, models: ModelSettings }`（`SettingsLocale` は `"ja" | "en"`）
  - `fn load_from(path: &Path) -> StudioSettings`（欠損・破損は既定値、項目単位で補完）
  - `fn save_to(path: &Path, s: &StudioSettings) -> anyhow::Result<()>`（tmp → rename）
  - `fn store_path() -> Option<PathBuf>`、`fn load() -> StudioSettings`、`fn save(&StudioSettings) -> Result<()>`
- `StudioState::new_for_test*` は設定を保存しない（`persist_recent` と同じフラグを流用）。

- [ ] テスト: 既定値、往復、壊れた JSON、`models.pr_review_plan` だけ不正な場合はその項目だけ既定値。
- [ ] 実装して `cargo test -p cc-harness-studio settings` が通る。

### Task 3: API と PR レビューのモデル解決

**Files:**
- Modify: `crates/hc-studio/src/server.rs`（`/api/settings` GET/PUT）
- Modify: `crates/hc-studio/src/pr_review/api.rs`（`model: Option<ModelChoice>`、省略時は `st.settings`）

**Interfaces:**
- `GET /api/settings` → `StudioSettings`、`PUT /api/settings`（body `StudioSettings`）→ 保存後の `StudioSettings`。不正値は serde で 4xx。
- 保存後 `ws_tx` に `SettingsChanged`。

- [ ] テスト: GET 既定値、PUT 往復、不正モデル ID が 4xx、PUT 後に `ws_tx` へ `SettingsChanged` が流れる。
- [ ] `cargo test --workspace` が通る。

### Task 4: デスクトップのメニュー言語と ⌘,

**Files:**
- Modify: `crates/hc-studio/src/desktop.rs`

- [ ] 起動時ロケール = 設定の `locale` → なければ `system_locale()`。
- [ ] メニュー構築を `build_menu(locale) -> Result<MenuParts>` に切り出し、App メニューへ「設定…」(⌘,) を追加。クリックで `webview.evaluate_script("window.dispatchEvent(new CustomEvent('hc:open-settings'))")`。
- [ ] `SettingsChanged` を `UserEvent::LocaleChanged(Locale)` として受け、言語が変わっていれば作り直して `init_for_nsapp()`。
- [ ] `cargo build -p cc-harness-studio` が通る。

### Task 5: UI（設定モーダル・i18n 連携・各機能）

**Files:**
- Create: `ui/src/settings/api.ts`、`ui/src/settings/SettingsContext.tsx`、`ui/src/settings/SettingsModal.tsx`、`ui/src/settings/ModelPicker.tsx`
- Modify: `ui/src/main.tsx`、`ui/src/i18n/index.tsx`、`ui/src/i18n/locales/{ja,en}.ts`、`ui/src/App.tsx`、`ui/src/views/ExecutionLabView.tsx`、`ui/src/pr-review/api.ts`、`ui/src/views/PrReviewView.tsx`

**Interfaces:**
- `type StudioSettings = { version: number; locale: 'ja' | 'en' | null; models: { exec_lab: string; pr_review_deep: string; pr_review_plan: string } }`
- `useSettings(): { settings: StudioSettings | null; update(patch): Promise<void>; open(): void }`
- `I18nProvider` に `onLocaleChange` を渡す代わりに、`SettingsProvider` を `I18nProvider` の内側に置き、起動時に保存済み locale を `setLocale` に反映、`setLocale` 呼び出しは `hc:locale-changed` を経由せず `SettingsProvider` がラップした `changeLocale` で保存する。
- `isValidModelId(id: string): boolean`（Rust と同じ規則）。

- [ ] 歯車ボタン・⌘, keydown・`hc:open-settings` でモーダルを開く。
- [ ] ヘッダーの JA/EN も保存する。WebSocket `settings_changed` で他ウィンドウの変更を反映。
- [ ] Execution Lab のセレクト初期値を設定値に、カスタム ID 入力可。
- [ ] PR レビューは `model` を送らない。
- [ ] `cd ui && npm run build` が通る。

### Task 6: 実機確認

- [ ] `scripts/bundle.sh` 相当でデスクトップを起動し、言語とモデルを変更 → 再起動して保持されていることを確認。
