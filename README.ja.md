# CC Harness Studio

**AIを自律的に動かすための統合ハーネス設計・配線・検証スタジオ**

リポジトリ内に散在するコンテキスト文書・スキル＋同梱スクリプト・サブエージェント・コマンド・Hooks・MCP・自律ワークフロー（`AGENTS.md`, `CLAUDE.md`, `.claude/**`, `.mcp.json`, `.harness/**`）を単一の **Unified Harness Graph IR** として解析し、設計・配線・シミュレーション・コンパイル・決定論的検証を1つのスタジオで完結させます。

## 5つのスタジオワークスペース

1. **Topology Canvas（全体配線図）**: 5スイムレーン（Context / Entrypoints / Agents & Loops / Skill Bundles / Guardrails & MCP）での俯瞰・ドラッグによる直接配線（`@import` / Skill付与 / MCP許可）・診断オーバーレイ。
2. **Loop & Workflow Studio（自律ループ設計＆コンパイラ）**: ファーストクラスの `Loop Frame`（最大反復回数・終了条件・コンテキスト隔離・進捗台帳・HumanGate）を持つビジュアル設計器、4種の組み込みテンプレート、実行可能な `/run-<name>` コマンド＋検証ゲートスクリプトへの**ワンクリックコンパイル**。
3. **Context & Bundle Workbench**: 対象パス＋タスク入力による**コンテキスト積層シミュレータ＆Token Budget Waterfall**、`AGENTS.md`/`CLAUDE.md` 重複の `@AGENTS.md` 統合リファクタ、`SKILL.md`＋`scripts/`＋`references/` 一体型 CodeMirror 6 エディタ、**Subagent 権限マトリクス**。
4. **Guardrails & Hook Pipeline**: 6段階ライフサイクル（`SessionStart`〜`Stop`）の視覚編集、模擬イベントJSONによる**フック・テストベンチ**（`exit 0` / `exit 2` 判定）、自然言語の禁止・必須ルールを決定論的フックスクリプトへ変換する **Soft-to-Hard Rule Compiler**。
5. **Execution Lab & Diagnostics**: Blocker / Warning / Optimization のアクション直結診断＋Quick Fix、リアルタイムストリーム実行トレース、読み取り専用隔離（`LOCKDOWN_SETTINGS`）の `claude -p --output-format stream-json` 共同設計、複数ファイル横断 Hunk Diff レビュー＆自動スナップショット1クリック復元。

## 使い方

```bash
# UI ビルド & Rust テスト
cd ui && npm install && npm run build && cd ..
cargo test --workspace

# macOS ネイティブデスクトップ起動
cargo run -p cc-harness-studio

# ローカル Web スタジオ起動
cargo run -p cc-harness-studio -- studio --port 4173 --open

# ヘッドレス CLI（静的診断 / コンパイル / ドライラン検証）
cargo run -p cc-harness-studio -- check examples/pocket-ledger
cargo run -p cc-harness-studio -- compile examples/pocket-ledger --workflow feature-loop
cargo run -p cc-harness-studio -- run examples/pocket-ledger --workflow feature-loop

# macOS .app バンドル生成
scripts/bundle.sh
```
