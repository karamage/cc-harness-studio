<h1 align="center">
  <a href="https://karamage.github.io/cc-harness-studio/ja/">
    <img src="docs/images/eyecatch.png" alt="CC Harness Studio" width="1200">
  </a>
</h1>

<div align="center">
  <p><strong>AI への指示とスキルを可視化。意図しない編集を防げるか検証。</strong></p>
  <p>
    <a href="https://github.com/karamage/cc-harness-studio/releases/latest"><img src="docs/images/download.ja.svg" alt="macOS 版を入手" width="148"></a>
    <a href="https://karamage.github.io/cc-harness-studio/ja/#playground"><img src="docs/images/simulator.ja.svg" alt="ブラウザで試す" width="132"></a>
  </p>
  <p>
    <a href="https://karamage.github.io/cc-harness-studio/ja/">公式サイト</a> &nbsp;·&nbsp;
    <a href="https://karamage.github.io/cc-harness-studio/ja/#studio">画面を見る</a> &nbsp;·&nbsp;
    <a href="README.md">English</a>
  </p>
  <p>
    <a href="https://github.com/karamage/cc-harness-studio/actions/workflows/ci.yml"><img src="https://github.com/karamage/cc-harness-studio/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI"></a>
    <img src="https://img.shields.io/badge/macOS-13%2B-154BFF?logo=apple&logoColor=white" alt="macOS 13 以降">
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-154BFF.svg" alt="MIT License"></a>
  </p>
</div>

## 🌟 概要

**CC Harness Studio** は、`AGENTS.md`、`CLAUDE.md`、スキル、フック、MCP 設定のつながりを一枚の図にまとめます。対象ファイルを選んで、エージェントが読み込む指示と推定トークン数を確認できます。

[ブラウザ版シミュレーター](https://karamage.github.io/cc-harness-studio/ja/#playground) で `0001.sql` を選び、フックをオン・オフしてみてください。指示書に「直接編集しない」と書いた場合と、`PreToolUse` フックで編集を止める場合の違いを確認できます。

ワークフローの再試行回数やサブエージェントに許可するツールも設定できます。macOS アプリ、ローカルの Web 版、CI 用の CLI は共通の Rust エンジン（`hc-core`）で動作します。

> [!NOTE]
> このプロジェクトは個人開発者による独立したプロジェクトで、Anthropic とは関係がなく、Anthropic の承認や支援も受けていません。Claude は Anthropic, PBC の商標です。

## 🆚 ほかの方法との違い

| | CC Harness Studio | Markdown / JSON の手書き | クラウド型エージェントビルダー（Dify 等） |
|---|---|---|---|
| データの正本 | リポジトリ内の標準ファイル（Git 管理・ロックインゼロ） | 標準ファイルだが複数フォルダに散在 | ベンダー独自 DB / 独自 YAML |
| 全体像と配線 | 5 スイムレーンの Topology Canvas で直接配線＆リアルタイム診断 | 頭の中で管理。リンク切れ `@import` や孤立スキルに気づきにくい | ビジュアル図はあるが Claude Code / Codex 実環境と分断 |
| 自然言語ルールとフック | **Soft-to-Hard 変換**＋模擬イベント **Hook テストベンチ**（`exit 0` / `2`） | `$CLAUDE_FILE_PATHS` 誤記などの壊れたフックに気づけない | Claude Code のライフサイクルフック検証なし |
| コンテキスト消費の可視化 | 対象ファイル別の **Context Stack Simulator**＆トークン内訳バー | 何が何トークン読み込まれるか見えない | 単発プロンプト管理のみ |
| 変更の安全性 | **Scoped Harness Sandbox**＋横断 Hunk Diff＋1 クリック復元 | 直接上書きで JSON / シェル構文を壊しやすい | リモート保存 |

<sub>右 2 列は一般的な構成です。環境や製品によって異なります。</sub>

## 📋 目次

- [🌟 概要](#-概要)
- [🆚 ほかの方法との違い](#-ほかの方法との違い)
- [✨ 機能](#-機能)
  - [1. ハーネスエディタと AI パネル](#1-ハーネスエディタと-ai-パネル)
  - [2. System Topology Canvas（全体配線図）](#2-system-topology-canvas全体配線図)
  - [3. Autonomous Loop & Workflow Studio（自律ループ設計＆コンパイラ）](#3-autonomous-loop--workflow-studio自律ループ設計コンパイラ)
  - [4. Context & Bundle Workbench（文脈階層＆バンドル統合編集）](#4-context--bundle-workbench文脈階層バンドル統合編集)
  - [5. Guardrails & Hook Pipeline（決定論的フック・安全境界）](#5-guardrails--hook-pipeline決定論的フック安全境界)
  - [6. Execution Lab & Diagnostics（診断・ライブ実行ラボ）](#6-execution-lab--diagnostics診断ライブ実行ラボ)
  - [7. 横断 Diff レビュー・スナップショット・3 つの実行形態](#7-横断-diff-レビュースナップショット3-つの実行形態)
  - [8. Spec Studio（meta-lang 仕様エディタ）](#8-spec-studiometa-lang-仕様エディタ)
  - [9. Prose Studio（Markdown 仕様書の論理検査）](#9-prose-studiomarkdown-仕様書の論理検査)
  - [10. MCP Sync](#10-mcp-sync)
  - [11. Harness Doctor IDE（7領域43ルールのハーネス環境診断）](#11-harness-doctor-ide7領域43ルールのハーネス環境診断)
  - [12. PR レビュー診断（繰り返す指摘をチェックに置き換える）](#12-pr-レビュー診断繰り返す指摘をチェックに置き換える)
- [🚀 インストール](#-インストール)
- [📖 使い方](#-使い方)
  - [スタジオでの作業フロー](#スタジオでの作業フロー)
  - [直近の PR レビューを診断する](#直近の-pr-レビューを診断する)
  - [ヘッドレス CLI（CI・自動化向け）](#ヘッドレス-clici自動化向け)
  - [対応するハーネス資産](#対応するハーネス資産)
  - [組み込み自律ループテンプレート](#組み込み自律ループテンプレート)
  - [診断の重大度](#診断の重大度)
- [🏗 仕組み](#-仕組み)
- [🔒 セキュリティ](#-セキュリティ)
- [🛠 開発](#-開発)
- [🤝 コントリビュート](#-コントリビュート)
- [📄 ライセンス](#-ライセンス)
- [🙏 謝辞](#-謝辞)

## ✨ 機能

### 1. ハーネスエディタと AI パネル
- **ファイルから始める編集**: 指示書・ルール・スキル・サブエージェント・コマンド・フック・MCP・ワークフロー・仕様を役割ごとに並べ、タブで開きます。`⌘P` でファイル、`⌘⇧P` でコマンド、`⌘⇧F` でハーネス全体の検索と置換ができます。
- **書きながら分かる**: `@path`・スキル・コマンド・MCP の参照を補完し、`F12` か `⌘クリック` で参照先を開きます。リンク切れや frontmatter の不備はその場に表示し、トークン数の増減も出します。
- **AI に頼む（`⌘L` / `⌘K`）**: 会話で変更を頼む、または選んだ行だけを書き換えます。提案はエディタ内の差分として届き、1 か所ずつ採用・却下できます。AI は読み取り専用で動き、適用するまでファイルは変わりません。`claude` CLI へのログインが必要です。
- **リファクタリング（`⌘.`）**: 指示を Skill・サブエージェント・パス別ルール・Hook へ移し、参照もまとめて直します。
- **Skill の選択を試す**: `description` を書き換えながら、どの依頼文でその Skill が選ばれるかを変更前後で比べます。
- **確認してから書き込む**: `⌘S` で差分を確認し、もう一度 `⌘S`（または `⌘↵`）で適用します。適用後の通知から元に戻せます。下書き・タブ・会話は再起動しても残ります。

<p align="center">
  <img src="docs/images/editor.png" alt="ハーネスエディタ: ファイル一覧、AI の提案の差分、AI パネル" width="880">
  <br>
  <sub>ハーネスエディタ — AI の提案をエディタ内の差分で確認し、1 か所ずつ採用・却下する</sub>
</p>

### 2. System Topology Canvas（全体配線図）
- **5 つの論理スイムレーン**: `Context Hierarchy` → `Entrypoints (Commands)` → `Agents & Loops` → `Skill Bundles` → `Guardrails & MCP` で自動整列。自由なパン・ズーム・ミニマップ・問題ノードのみのフィルタに対応します。
- **ドラッグによる直接配線**: `Context → Context` を繋げば `@path` インポートを挿入、`Agent → Skill` でスキル参照を追記、`Agent → MCP` で `mcp__<name>__*` 権限を付与、`Command → Workflow/Agent/Skill` で起動経路を結線します。
- **リアルタイム診断オーバーレイ**: リンク切れ `@import`、孤立スキル、ツール無制限継承エージェント、環境変数誤記フックをキャンバス上のバッジとエッジ色で即座に識別できます。
- **クイック作成（`⌘⇧P`）**: テンプレート付きで新規 Skill Bundle（`SKILL.md`＋`scripts/`＋`references/`）・Subagent・Loop Graph・Guardrail Hook・Rule・Command・MCP をその場で生成します。

<p align="center">
  <img src="docs/images/topology.png" alt="CC Harness Studio の System Topology Canvas: 5スイムレーン全体配線図とリアルタイム診断" width="880">
  <br>
  <sub>System Topology Canvas — 5 つのスイムレーンでハーネス全体を俯瞰し、ドラッグ配線やリンク切れ・権限過多の即時診断を行う（サンプル: <code>examples/pocket-ledger</code>）</sub>
</p>

### 3. Autonomous Loop & Workflow Studio（自律ループ設計＆コンパイラ）
- **「死んだ図」ではない実行可能なループグラフ**: `Trigger`, `ContextPrime`, `ActionStep`, `SkillInvoke`, `AgentDelegate`, `ScriptGate`, `CriticGate`, `HumanGate`, `End` の各ノードと、アニメーション付きフィードバック辺をビジュアルに組み立てられます。
- **ファーストクラスの `LoopFrame` 制御契約**: 最大反復回数（`max_iterations`）、終了条件（`exit_condition`）、コンテキスト汚染防止策（`fresh_subagent` / `progress_ledger` / `shared_window`）、進捗台帳ファイル（`progress_file`）、上限到達時のエスカレーション先をフォームで定義できます。
- **プロジェクトスクリプト自動検出**: `package.json` や `Cargo.toml` のテスト・Lint・マイグレーションコマンドを自動検出し、1 クリックで `ScriptGate` として追加できます。
- **ワンクリック・ハーネスコンパイル**: 設計したループグラフから以下を一括生成します（必ず Diff プレビュー付き）。
  - ロスレス正本 `.harness/workflows/<name>.md`（拡張 Mermaid＋`loop_frames`＋各ステップ本文）
  - Claude Code でそのまま呼べるスラッシュコマンド `.claude/commands/run-<name>.md`
  - 決定論的検証ゲートスクリプト `.harness/scripts/run-<name>-gate.sh`（終了コード `0` / `2`）
  - 任意の `Stop` フック自動結線（`.claude/settings.json`）

<p align="center">
  <img src="docs/images/loops.png" alt="Autonomous Loop & Workflow Studio: LoopFrame 反復制御・自動検出スクリプト・ワンクリックコンパイラ" width="880">
  <br>
  <sub>Autonomous Loop Studio — 反復上限や進捗台帳を持つ <code>LoopFrame</code> と <code>ScriptGate</code> / <code>CriticGate</code> / <code>HumanGate</code> を組み、実行可能なコマンド＆検証スクリプトへコンパイルする</sub>
</p>

### 4. Context & Bundle Workbench（文脈階層＆バンドル統合編集）
- **Context Stack Simulator & Token Budget Waterfall**: リポジトリ内の任意ファイルパス（例: `packages/api/src/index.ts`）と想定タスクを入れると、ルート `AGENTS.md` / `CLAUDE.md` → 全スキルメタデータ → MCP スキーマ → 親ディレクトリ `AGENTS.md` → 一致する `.claude/rules/*.md` → `@import` 再帰展開 → 発火した `SKILL.md` 本文の読込順とトークン内訳を可視化します。
- **重複・矛盾ディテクタ＆統合リファクタ**: `AGENTS.md` と `CLAUDE.md` の重複率を検出し、`CLAUDE.md` を `@AGENTS.md` 参照＋Claude 固有差分のみへ 1 クリック統合できます。
- **Capability Bundle 一体型エディタ**: `SKILL.md` と同梱の `scripts/*.sh`, `scripts/*.py`, `references/*`, `examples/*` をタブ付き **CodeMirror 6**（Markdown / Shell / Python / JSON / YAML、日本語 IME 完全対応）で一体編集・スクリプト追加できます。
- **Subagent 権限マトリクス**: 全サブエージェントのモデル割当（`inherit` / `opus` / `sonnet` / `haiku`）とツール権限（`Read` / `Grep` / `Glob` / `Edit` / `Write` / スコープ付き `Bash` / MCP）を一覧比較し、過剰権限を即座に絞れます。

<p align="center">
  <img src="docs/images/context.png" alt="Context Stack Simulator: Token Budget Waterfall・AGENTS.md/CLAUDE.md 重複検出・階層コンテキスト解決" width="880">
  <br>
  <sub>Context Stack Simulator — 対象ファイルごとの合成トークン予算・Glob ルール・再帰 <code>@import</code> 展開・発火スキルを可視化し、<code>@AGENTS.md</code> への統合もワンクリックで実行</sub>
</p>

### 5. Guardrails & Hook Pipeline（決定論的フック・安全境界）
- **6 段階ライフサイクル・パイプライン**: `SessionStart` → `UserPromptSubmit` → `PreToolUse` → `PostToolUse` → `SubagentStop` → `Stop` の各段階フックと `permissions.allow` / `deny` を GUI で編集できます（`.claude/settings.json` の未知キーは破壊しません）。
- **フック・テストベンチ**: 模擬ツール呼び出し JSON（例: `Edit` で `packages/api/drizzle/0001.sql` を変更）を標準入力へ流してフックスクリプトをサンドボックス実行し、`ALLOWED (exit 0)` / `BLOCKED (exit 2 + AI への stderr フィードバック)` / `$CLAUDE_FILE_PATHS` 誤記ヒントをその場で検証します。
- **Soft-to-Hard Rule Compiler**: `AGENTS.md` / `CLAUDE.md` に自然言語で書かれた禁止・必須ルール（「`packages/api/drizzle/` を手編集しない」「`.env` をコミットしない」「完了前に `pnpm test` を通す」等）を抽出し、実フックスクリプトの中身まで照合した上で、未保護ルールを決定論的フックスクリプト＋`settings.json` エントリへ自動変換します。

<p align="center">
  <img src="docs/images/guardrails.png" alt="Guardrails & Hook Pipeline: 6段階ライフサイクル・フックテストベンチ・権限境界・Soft-to-Hard 変換" width="880">
  <br>
  <sub>Guardrails & Hook Pipeline — 6 段階フックの視覚編集、模擬ペイロードによるサンドボックス検証、自然言語ルールから決定論的ガードレールへの昇華</sub>
</p>

### 6. Execution Lab & Diagnostics（診断・ライブ実行ラボ）
- **Actionable Harness Diagnostics**: 曖昧な総合点数ではなく、`Blocker` / `Warning` / `Optimization` 別に具体的な構造欠陥を列挙し、全項目に「対象画面で開く」と自動修復可能な項目の「Quick Fix 差分を生成」を直結しています。
- **読み取り専用隔離 AI 共同設計ラボ**: ローカルの `claude -p --output-format stream-json` を読み取り専用隔離で起動し、AI が今どのファイルを読み・どのツールを呼んでいるかを下部ライブトレースでリアルタイム観測しながら、ハーネス監査・改善差分提案・自律ループ設計を行えます。

<p align="center">
  <img src="docs/images/lab.png" alt="Execution Lab & Diagnostics: Blocker/Warning/Optimization 診断リスト・Quick Fix・読み取り専用 AI 共同設計ラボ" width="880">
  <br>
  <sub>Execution Lab & Diagnostics — 重要度別の構造診断から 1 クリック Quick Fix 差分生成、読み取り専用隔離 AI 監査のライブ観測までを一画面で完結</sub>
</p>

### 7. 横断 Diff レビュー・スナップショット・3 つの実行形態
- **複数ファイル横断の差分確認**: 配線・コンパイル・編集・Quick Fix・AI 提案はすべて事前に統一 Diff で確認でき、ファイル単位と変更箇所単位のチェックボックスで適用対象を選べます。
- **自動スナップショット＆1 クリック復元**: 適用ごとに変更前の状態を Git ツリー外へ自動保存し、いつでもワンクリックで任意の世代へ戻せます。
- **3 つの起動形態**: 約 6.7 MB の macOS ネイティブ `.app`（WKWebView）、ローカル Web スタジオ（`studio`）、CI 向けヘッドレス CLI（`check` / `compile` / `run`）。

### 8. Spec Studio（meta-lang 仕様エディタ）
システムの「意図」を [meta-lang](https://github.com/karamage/meta-lang)（`*.meta`）の構造化データとして書けます。型・決定表・状態機械・時相法則・コンポーネント・ADR を記述すると、**入力するそばから証明されます**。

- **キー入力ごとの形式検証**: 本物の meta-lang コンパイラをプロセス内で実行します（一般的な仕様で 1〜5 ms）。決定表は網羅性と排他性を証明し、状態機械は全状態空間をモデル検査し、`always` / `leads_to` / `reachable` などの時相性質を検証します。エラーは `uncovered input: (category: Travel, used: 0)` のような反例付きでエディタ上に出ます。
- **決定表をスプレッドシートとして編集**: グリッドで編集すると `meta fmt` と同じ整形でソースへ書き戻します。漏れているケースは **1 クリックで修正**できます。反例の値を、隙間を埋める最小の範囲（10 行ではなく `120..=129`）に広げて追加します。証明から 60 件のテストベクタも合成します。
- **状態空間エクスプローラ**: 検査済みの状態グラフを dagre で描画します。アクションを 1 ステップずつ実行したり、ランダムウォークしたり、合成された適合トレースを再生したりでき、変化したフィールドを強調表示します。
- **アーキテクチャと ADR**: `component` 境界、`forbids … per ADR` の依存禁止、却下した代替案、保護ファイル、waiver を 1 画面で確認できます。
- **Quality Gate とエージェント契約**: リポジトリに対して静的ゲート（import 境界・ロック・ファイル規則）を実行します。コマンドを起動するチェックは安全のため実行しません。任意のファイルについてコーディングエージェントが受け取る編集契約を確認でき、`meta hook claude-guard` / `claude-stop` を `.claude/settings.json` へ Diff レビュー経由で配線できます。
- **エクスポート**: Markdown、TLA+、SMT-LIB2、エージェント向けプロンプト、GitHub Actions、Graphviz、雛形コード（TS / Python / Rust / Go）、Gate IR JSON、単体で動く対話型 HTML エクスプローラ。
- **エディタ機能**: シンタックスハイライト、全ブロックのスニペット、キーワードのホバー解説（日英）、折りたたみ、アウトラインとパンくず、宣言ごとの証明ガター（✓ / ✗）、外部変更の検知、スターターテンプレート。

保存も他の編集と同じく `TransactionPlan` → Hunk Diff → スナップショットの流れを通ります。サンドボックスの許可リストに追加したのは `*.meta` だけです。

<p align="center">
  <img src="docs/images/spec-tables.png" alt="Spec Studio: グリッドで編集する meta-lang の決定表。網羅性と無矛盾性が証明され、60 件のテストベクタが合成されている" width="880">
  <br>
  <sub>Spec Studio — 決定表はキー入力ごとに網羅性・無矛盾性が証明され、そのままスプレッドシートとして編集できる</sub>
</p>

<p align="center">
  <img src="docs/images/spec-machines.png" alt="Spec Studio: 台帳エントリ状態機械のモデル検査済み状態グラフと対話型ステッパー" width="880">
  <br>
  <sub>到達可能な 13 状態すべてをモデル検査した台帳エントリの状態機械。遷移をクリックで辿ったり、合成トレースを再生したりできる</sub>
</p>

> [!TIP]
> `examples/pocket-ledger` を開いて **Spec** を選んでください。このサンプルを書いている最中に、検証器が実際のバグを見つけました。`approve_void` に `fair` を付け忘れていたため、「保留中のエントリはいずれ確定する」が永遠に成り立たない実行が存在したのです。キーワード 1 つで直りました。Spec Studio は、こうした誤りをコードを書く前に見つけます。

### 9. Prose Studio（Markdown 仕様書の論理検査）
形式仕様を書くチームは多くありませんが、`spec.md` ならどのチームでも書いています。Prose Studio は [rubicon](https://github.com/karamage/rubicon) をプロセス内で動かし、普段どおりの Markdown（日本語・英語）をプログラムとして検査します。要件 ID・RFC 2119 の助動詞・用語集・判定表・状態遷移表・Gherkin シナリオを型付きの IR に持ち上げ、表は meta-lang で**証明**します。入力のたびに走り、LLM もネットワークも使いません。

- **57 の決定論的ルールをエディタ上に表示**: 要件 ID の重複・未定義参照、曖昧な語（`適切に`・`速やかに`）、閉じていない列挙（`など`）、未決のプレースホルダ（`未定`・`TBD`）、用語集にない語、矛盾する数値制約（「12文字以上」と「8文字以下」）、1 文に助動詞が 2 つある要件などを検出します。各検出にはコードと理由が付き、安全に直せるものには Quick Fix があります（評価順の行を挿入、表記ゆれを一括統一、助動詞を大文字化、この行だけ無視）。
- **判定表を厳密に全数評価**: 行の境界で入力空間を分割して区間ごとに評価するので、抜けは `(チーム, -)` や `10..=19` のようにまとめた区間で報告されます。**1 クリック**で不足行を `未定` として挿入でき、誰かが決めるまで仕様書は正直なままです。重なる行は食い違う入力そのものを示し、評価器で「(プロ, 12) なら表は何と言うか」を確かめられます。
- **状態機械のモデル検査**: 到達不能な状態・行き止まり・非決定的なイベントを状態図に描き、シミュレータで遷移をたどれます。
- **行動につながるカバレッジ**: すべての MUST を「証明済み」「ゲートで検査」「テストで追跡」「検査なし」に分類します。カバレッジリング、行ごとのガター、トレース行列、論理グラフ（未定義参照は赤い `?` ノード）が同じ行を指します。
- **散文から Quality Gate へ**: 仕様書を meta-lang のゲートにコンパイルし（Markdown への行対応マップ付き）、リポジトリに対して静的に実行します（外部コマンドを起動するチェックは除外）。`rubicon check` を Claude Code の `Stop` フックに配線したり、GitHub Actions のワークフローを生成したりできます。
- **「この変更は誰かを壊すか？」**: 編集中の内容を保存済みファイル・`HEAD`・任意のリビジョンと比べます。rubicon が旧版の表が扱っていた全入力を評価し、出力の変化・列挙子の削除・入力範囲の縮小を破壊的変更として報告します。
- **出力**: meta-lang、IR JSON、Gherkin（`.feature`、タグ式で絞り込み可）、境界値と異常系を合成したシナリオ、テストベクタ、pickles、トレース行列、エージェント向け修正リスト、SARIF。
- **エディタの機能**: ID と助動詞の意味ハイライト、要件と用語のホバーカード、Mod+クリック / F12 で定義へ移動、`/` スラッシュコマンドとブロックスニペット（日英）、空き ID・用語・列挙値の補完、アウトラインとパンくず、問題パネル、外部変更の検知。

一般的な仕様書なら解析は数ミリ秒です。保存はほかの編集と同じく `TransactionPlan` → Hunk Diff → スナップショットの流れを通ります。サンドボックスの書き込み許可に加わるのは rubicon の規約に沿ったパス（`spec.md`・`*.spec.md`・`*.feature(.md)`・`specs/` 配下の `.md`）だけです。それ以外の場所にあり front matter で `spec:` を宣言した Markdown は読み取り専用で開きます。

<p align="center">
  <img src="docs/images/prose-health.png" alt="Prose Studio: 曖昧な語と検査のない MUST がエディタ上で指摘され、診断パネルが形式化カバレッジ 14% を示している日本語の Markdown 仕様書" width="880">
  <br>
  <sub>Prose Studio — 普通の日本語 Markdown を論理で検査する。曖昧な語・未検証の MUST・失敗した証明が、それぞれの行を指す</sub>
</p>

<p align="center">
  <img src="docs/images/prose-models.png" alt="Prose Studio: 抜けが 1 区間・重なりが 1 区間ある Markdown の判定表と「行を追加」ボタン、評価器" width="880">
  <br>
  <sub>割引率の表には <code>(チーム, -)</code> の抜けと、<code>(プロ, 12)</code> で食い違う 2 行がある。どちらも全数評価で見つかり、抜けは 1 クリックで埋まる</sub>
</p>

> [!TIP]
> 任意のリポジトリを開いて **Prose** を選び、「壊れた仕様（日本語デモ）」テンプレートを開いてください。普通の文章に 12 個の論理エラーが紛れ込んだ、課金仕様書の例です。

### 10. MCP Sync

Claude Code・Codex・Gemini CLI のプロジェクト設定を比較します。**MCP** 画面で不足している定義を選び、差分を確認してスナップショット付きで適用できます。競合する定義や各ツール固有の設定はそのまま残します。

[![MCP Sync の設定比較画面](docs/images/mcp.png)](https://karamage.github.io/cc-harness-studio/ja/#mcp)

リポジトリのルートで次のコマンドを実行すると、サンプルの設定を比較し、Codex に追加する内容をプレビューできます。必要なのは Rust 安定版だけです。

```sh
cargo run --locked -p hc-mcp -- examples/mcp-drift
cargo run --locked -p hc-mcp -- examples/mcp-drift --to codex --server api-docs
```

CI では `cargo install --locked --path crates/hc-mcp` で CLI をインストールし、対象プロジェクトで `hc-mcp --check --json` を実行します。不足・競合・要確認がある場合は終了コード `2` を返します。この機能は v0.3.0 以降の配布版に含まれます。

[ブラウザで試す](https://karamage.github.io/cc-harness-studio/ja/#mcp) · [CLI の使い方と注意点（英語）](examples/mcp-drift/README.md) · [設計判断と CC Switch の調査結果](docs/mcp-design.ja.md)

### 11. Harness Doctor IDE（7領域43ルールのハーネス環境診断）

AI エージェントに開発を任せる前に、リポジトリのハーネス環境が十分に整っているかを IDE 上で一括診断・修正できます。**[harness-doctor](https://github.com/karamage/harness-doctor)**（`v0.2.0`）をプロセス内へ直接統合し、**7 領域（指示とSkills / 開発環境 / 検証可能な仕様 / テストとCI / 設定と変更管理 / 反復の上限と引き継ぎ / 後から確認できる記録）・43 ルール**を静的・読み取り専用・通信ゼロで検査します。

- **ライブ充足率スコア＆7領域スコアカード**: ヘッダー常駐の健全性バッジ（`Doctor 71%`）と 7 枚のインタラクティブカードで、ファイル編集や Quick Fix 適用に伴う充足率・判定率の変化をリアルタイムに追跡します。
- **該当行ジャンプ付き CodeMirror 6 根拠インスペクタ**: 診断根拠（`AGENTS.md:22` や `.mcp.json` の `mcpServers.postgres.args[1]` などの構造化フィールド）をクリックすると、下部の CodeMirror 6 エディタで該当行へ即座にスクロール＆ハイライト。ハーネス安全境界内のファイルはその場で編集して `Cmd+S` で Diff プレビューでき、境界外のファイル（CI ワークフローや `package.json` 等）は安全に読み取り専用で閲覧できます。
- **1 クリック安全 Quick Fix＆一括修正（Fix All）**: 安全境界内で自動修正可能なルール（`CTX-001/003/005/006/010`, `SPC-001/002/004`, `GRD-003/005`, `LOP-001/002/003`, `OBS-001`）を個別または横断一括の `TransactionPlan` として生成。Diff 確認＆自動スナップショット付きで適用でき、失敗しても 1 クリックで元に戻せます。
- **ベースライン差分比較（新規 / 既知 / 解消）**: 現状を `.harness/doctor-baseline.json` へ保存して既存指摘を受け入れつつ、新規発生した回帰（`NEW`）や修正で解消したルール（`Resolved`）、スコア増減（`+14%` 等）を可視化します。
- **AI 修正プロンプト・SARIF・CI 出力**: 全件または単一ルールの **AI 修正プロンプト** を 1 クリックでコピーして Claude Code / Codex にそのまま渡せるほか、決定論的 `harness-doctor/v1` JSON・**SARIF 2.1.0**・Markdown・GitHub 注釈・選択中スコープを反映した GitHub Actions YAML を出力できます。

<p align="center">
  <img src="docs/images/doctor.png" alt="CC Harness Studio の Harness Doctor IDE: 7領域スコアカード・43静的ルール・一括Quick Fix・該当行ジャンプ付き CodeMirror 6 エディタ" width="880">
  <br>
  <sub>Harness Doctor IDE — <code>examples/pocket-ledger</code> の 7 領域 43 ルールを静的診断し、<code>AGENTS.md</code> 22 行目の参照切れへ直接ジャンプしてインライン修正や 1 クリック Quick Fix を適用できる</sub>
</p>

### 12. PR レビュー診断（繰り返す指摘をチェックに置き換える）

レビューで何度も出る指摘を見つけ、Linter・CI・フック・テストに置き換えるための機能です。**PR診断** 画面と `review` コマンドは、GitHub CLI（`gh`）で直近の PR を読み取り、似た指摘をまとめて改善バックログを作ります。

- **調べるもの**: 行ごとのレビューコメント、レビュー本文、PR の会話コメント、2 件以上の PR に出てくる手作業のチェックリスト項目を調べます。既定では、直近 30 日に更新された PR を最大 80 件まで読みます。Bot のコメントは、指定しない限り含めません。
- **過去の障害とバグ**: バグ修正・障害対応・リバートの PR を原因ごとにまとめ、合うものがあれば静的チェックの案を出します。1 件だけでも一覧に載ります。PR の文章から原因が分からないものは、人が調べる項目として残します。
- **指摘ごとに分かること**: 完全に機械化できるか、半自動化できるか、人に残すべきかを判定します。根拠の PR、既存チェックの不足、チェックの具体案も確認できます。
- **指摘から変更まで**: `.claude/rules/` のルール、`Stop` フック付きのチェックスクリプト、`specs/*.spec.md` の決定表を作れます。どれも適用前に差分を確認できます。Claude Code や Codex に渡す修正プロンプトもコピーできます。Linter の設定、CI ワークフロー、アプリ本体のコードは自動では変更しません。
- **効果の確認**: 項目を「導入済」にして、後日もう一度調査します。導入後に同じ指摘が出れば再発として知らせ、出なければ「検証可能」と表示します。
- **AI モード（任意）**: 既定の分類は固定のルールで行うため、Claude Code は不要です。AI モードでは、集めた指摘を読み取り専用の `claude -p` に渡して分類します。件数・PR 番号・優先度は AI に任せず、Studio が計算します。

<p align="center">
  <img src="docs/images/pr-review-ja.png" alt="PR レビュー診断の画面: 集計カード、改善バックログ、根拠になった過去の PR の指摘、ESLint ルールの具体案" width="880">
  <br>
  <sub>内蔵デモデータで診断した例。先頭の項目は 4 件の PR で繰り返された指摘で、ESLint のルールに置き換えられる</sub>
</p>

手順は [直近の PR レビューを診断する](#直近の-pr-レビューを診断する) を参照してください。

## 🚀 インストール

### ダウンロード（macOS / Apple Silicon・Intel）

最新版は **[GitHub Releases](https://github.com/karamage/cc-harness-studio/releases/latest)** から入手できます。

| ファイル | 内容 |
|---|---|
| `CC-Harness-Studio-<ver>-macos-arm64.dmg` | ネイティブ `.app`（Applications へドラッグ） |
| `CC-Harness-Studio-<ver>-macos-arm64.zip` | 同じ `.app` の zip 版 |
| `cc-harness-studio-<ver>-macos-arm64.tar.gz` | 単体 CLI バイナリ（`studio` / `check` / `doctor` / `review` / `compile` / `run`） |

Intel Mac 向けには、ファイル名の `arm64` が `x86_64` になった同じ構成のファイルを用意しています。

リリースビルドは Developer ID で署名し、Apple の公証（notarization）を通しているため、Gatekeeper の警告なしで起動できます。

### 必要なもの

<img src="https://img.shields.io/badge/Claude_Code-optional-154BFF" alt="Claude Code は任意">

- **macOS 13 以降**（Apple Silicon / Intel）
- **Rust**（`stable`、`rust-toolchain.toml` で固定）および **Node.js 20 以降**
- **[Claude Code](https://claude.com/claude-code)**（`claude`）2.1.248 以降 — *任意*（AI 共同設計ラボ・AI 修正・PR レビュー診断の AI 機能を使う場合のみ必要）
- **[GitHub CLI](https://cli.github.com/)**（`gh`）— *任意*（PR レビュー診断で実際の PR を調べる場合に必要）

### ソースからビルドする

```bash
git clone https://github.com/karamage/cc-harness-studio.git
cd cc-harness-studio

# 1. フロントエンド依存のインストールと UI ビルド
cd ui && npm install && npm run build && cd ..

# 2. Rust コア＆ランタイムのテスト実行
cargo test --workspace

# 3. 自己完結型 macOS .app バンドルの作成（約 6.7 MB）
scripts/bundle.sh
```

できたアプリを起動します:

```bash
open "target/CC Harness Studio.app"
```

> [!IMPORTANT]
> 手元でビルドした `.app` はアドホック署名です。初回起動時に macOS がブロックする場合は「システム設定 → プライバシーとセキュリティ → このまま開く」で許可するか、`cargo run -p cc-harness-studio` で直接起動してください。

## 📖 使い方

### スタジオでの作業フロー

<p align="center">
  <img src="docs/images/console.png" width="880" alt="メインコンソールで参照切れを最優先に表示し、AGENTS.md の22行目へ案内する例">
</p>

```
リポジトリを開く → 最優先の1件を確認 → 根拠を調べる・修正差分を見る → 適用 → 再診断
```

1. **最初の1件を確認する。** `cargo run -p cc-harness-studio -- desktop examples/pocket-ledger` で同梱サンプルを開きます。メインコンソールは通常診断とDoctorの結果をまとめて表示します。先頭のボタンを押すと、参照切れがある `AGENTS.md` の22行目を確認できます。
2. **次の作業を選ぶ。** 「今回は保留」で項目を一時的に外せます。「すべて見る」では優先度・診断元・影響範囲・対応方法で絞り込めます。「すべての機能」と 左端のアイコン、**⌘⇧P** から各画面を開けます。`?view=topology` などの直接リンクも使えます。
3. **差分を確認する。** 「修正差分を見る」ではファイルは変更されません。下部の「変更の確認」で内容と対象ファイルを確認し、「適用」を押すと、コンソールの診断結果が更新されます。

### 直近の PR レビューを診断する

Studio では **PR診断** を開き、対象リポジトリと期間を確認して「直近30日のPRを調査」を押します。「デモデータで試す」を選べば、GitHub に接続せずに画面を確認できます。

ターミナルでは次のように実行します。

```bash
# 内蔵のサンプル PR で試す（GitHub には接続しない）
cc-harness-studio review examples/pocket-ledger --demo

# 直近 30 日を調べる（GitHub CLI へのログインが必要）
gh auth login
cc-harness-studio review path/to/repo

# 期間（1〜180 日）・PR の上限（1〜200 件）・対象リポジトリを変える
cc-harness-studio review path/to/repo --days 90 --max-prs 200 --include-bots
cc-harness-studio review path/to/repo --repo-slug owner/repo

# Markdown レポートを保存する、または JSON で出力する
cc-harness-studio review path/to/repo --markdown > pr-review.md
cc-harness-studio review path/to/repo --json

# 環境を確認してから、claude -p で指摘を分類する（Claude Code が必要）
cc-harness-studio review path/to/repo --ai --ai-preflight --model sonnet
```

- 出力の言語は Studio で選んだ言語（右上の EN / JA）に従います。選んでいない場合は日本語です。
- 指摘が見つかっても終了コードは `0` です。CI を失敗させる用途には使えません。
- 最新の結果とバックログは、リポジトリごとに Git ツリー外の Studio 設定フォルダへ保存します。レビューコメントとレビュアー名も含みます。デモの結果も保存されます。消すには PR診断 画面の「リセット」を使ってください。

### ヘッドレス CLI（CI・自動化向け）

```bash
# macOS ネイティブデスクトップ起動（デフォルト）
cc-harness-studio [リポジトリパス]

# ローカル Web スタジオ起動（ファイル監視＆WebSocket 付き）
cc-harness-studio studio [リポジトリパス] --port 4173 --open

# 静的ハーネス診断（Blocker 検出時は終了コード 2 で終了）
cc-harness-studio check examples/pocket-ledger
cc-harness-studio check examples/pocket-ledger --json

# 保存したハーネステストを実行（合格以外があれば終了コード 1）
cc-harness-studio test examples/pocket-ledger
cc-harness-studio test examples/pocket-ledger --no-exec   # Hook を起動せず、設定の照合だけ行う
cc-harness-studio test examples/pocket-ledger --json

# 7領域43ルールの Harness Doctor 環境診断（human / json / sarif / markdown / github / prompt）
cc-harness-studio doctor examples/pocket-ledger
cc-harness-studio doctor examples/pocket-ledger --format sarif --fail-on critical
cc-harness-studio doctor examples/pocket-ledger --format prompt --scope context,guardrails
cc-harness-studio doctor --explain VER-004

# 直近の PR で繰り返されたレビュー指摘を診断
cc-harness-studio review examples/pocket-ledger --demo

# ワークフローを /run-<name> コマンド＆ゲートスクリプトへコンパイル
cc-harness-studio compile examples/pocket-ledger --workflow feature-loop          # ドライラン
cc-harness-studio compile examples/pocket-ledger --workflow feature-loop --write  # スナップショット付き適用

# ワークフローの検証・決定論的 ScriptGate 実行
cc-harness-studio run examples/pocket-ledger --workflow feature-loop
cc-harness-studio run examples/pocket-ledger --workflow feature-loop --execute-gates
```

### ハーネスの単体テスト

守りたい条件を `.harness/tests/*.yaml` に保存し、下のパネルの「テスト」と CI で同じケースを実行できます。スクリプト単体ではなく、**そのイベントで Hook が呼ばれるか**から確かめるので、`matcher` から `Write` が抜けたことも検出します。

```yaml
name: 生成SQLへの Write を拒否する
given:
  stage: PreToolUse
  tool: Write
  target: packages/api/drizzle/0001.sql   # 模擬イベントに渡すだけで、書き換えない
expect:
  hook: .harness/hooks/block-drizzle-edit.sh
  result: blocked
```

- `result` は `blocked`（拒否）、`allowed`（Hook が呼ばれて通過）、`ask`（確認）、`not_matched`（Hook が呼ばれない）のいずれかです。`PostToolUse` の `blocked` は、実行後に問題を知らせることを指します。
- `given` には、ツールのイベントで `tool`・`target`・`command`・`input`（`content` などの追加項目）、`UserPromptSubmit` で `prompt`、`SessionStart` で `source`、`SubagentStop` で `agent` を書けます。
- `expect.hook` を省くと、そのイベントで呼ばれる Hook をすべて実行します。1 ファイルに一覧で複数件を書くこともできます。
- 画面では設定の照合だけを自動で行います。Hook のコマンドは「実行」を押したときに、CLI では `--no-exec` を付けない限り、リポジトリ内で実際に起動します。信頼できないリポジトリでは実行しないでください。
- 対象は `.claude/settings.json` です。`settings.local.json`、個人設定、`permissions` は判定に含みません。`if` 条件やコマンド以外の Hook は「判定不能」とし、合格に数えません。
- ガードレール画面のテストベンチで試した操作は、「テストとして保存」から追加できます。

#### 挙動の差分

変更を書き込む前に、保存済みの内容と変更後の内容へ同じテストを当て、結果が変わる操作を先頭に並べます。エディタで差分を見ているときは下のバーの「挙動の差分」、まとめて確認するときは「変更の確認」の同じ名前のタブで開きます。変更の一部だけを選ぶと、その内容で比べ直します。

- 設定の照合は自動です。「Hook を実行して比べる」を押すと、変更の前後それぞれの一時的な写しの中でコマンドを起動するので、まだ書き込んでいないスクリプトも確かめられます。
- 写しに複製するのは `.gitignore` で除外されていないファイルです。`.git` や `node_modules` などは元の場所を参照するので、そこへ書き込む Hook の影響は残ります。リポジトリの一部のフォルダだけを開いている場合、写しは Git の管理下にならず、`git` を使う Hook の結果は実際と異なることがあります。
- テストのほかに、`permissions`、サブエージェントのツール、Skill の説明と自動選択の可否、読み込む指示書の推定トークン数の変化も示します。

#### ハーネスのリファクタリング

指示書の節にカーソルを置くか範囲を選び、`⌘.` を押すと、その場所でできる操作が並びます。変わるファイルと、常に読み込む推定トークン数の増減を見てから、「変更の確認」で適用します。

| 操作 | 変わるもの |
| --- | --- |
| Skill に切り出す / サブエージェントに分ける | 新しいファイルを作り、元の場所には短い案内を残します。名前と説明は AI に書いてもらえます |
| パス別ルールに移す | `paths` 付きの `.claude/rules/*.md` に移します。`AGENTS.md` には、ほかのエージェント向けの案内を残します |
| Hook に変換する | 編集の禁止、秘密ファイルの読み取り禁止、終了前のコマンド実行を Hook や `permissions` にします。編集の禁止には回帰テストも付けます |
| 回帰テストを作る | 編集を禁止する Hook に、止める操作と通す操作のテストを作ります |
| CI のチェックとしてコピー | GitHub Actions のステップをコピーします。Studio は `.github/workflows` に書き込みません |
| Skill の名前を変える | 同梱ファイルを移し、指示書、サブエージェント、設定などの参照を直します |

- 移した文章の相対リンクと、移した見出しへのリンクも直します。`@` の取り込みは、Skill とサブエージェントでは必要なときに読むパスの記述に変えます。
- Studio が書き込めないファイルの参照と、別の意味かもしれない記述は変えず、場所を示します。
- 未保存の変更があるファイルでは使えません。先に適用するか破棄してください。

#### Skill の選択の評価

`SKILL.md` を開いて「選択を試す」を押すと、下のパネルに「Skill の選択」タブが開きます。その Skill が選ばれてほしい依頼文と、選ばれてほしくない依頼文を書いておき、`description` を直すたびに結果を比べます。依頼文は `.harness/skill-tests/*.yaml` に保存します。

```yaml
# .harness/skill-tests/db-migration.yaml
skill: db-migration
should_trigger:
  - DBにカラムを追加して
  - Add a database column
should_not_trigger:
  - マイグレーションをレビューして
```

- **キーワードの候補**は、依頼文と、Skill の名前か説明の両方にある語から推測した目安です。入力に合わせてすぐ変わり、モデルは使いません。
- **モデルで評価**を押したときだけ `claude` を呼びます。依頼文ごとに 1〜10 回尋ね、適合率、再現率、代わりに選ばれた Skill を表示します。説明を変えていれば、保存済みと下書きの両方を試します。呼び出す回数はボタンに表示します。
- 評価では、ツールを渡さず、Skill も実行しません。応答がなかった回は、選ばれなかった回とは分けて数えます。
- モデルに見せるのは、リポジトリ内の Skill とコマンドの名前と説明だけです。会話の流れ、個人設定やプラグインの Skill は含まないので、実際の選択と違うことがあります。
- 評価の結果は保存しません。Studio を閉じるか再読み込みすると消えます。

### 対応するハーネス資産

| カテゴリ | 対応パス |
|---|---|
| コンテキスト＆ルール | `AGENTS.md`, `CLAUDE.md`, `GEMINI.md`（任意階層）, `.claude/rules/**/*.md`, `.cursor/rules/**/*`, `.github/copilot-instructions.md` |
| スキルバンドル | `**/SKILL.md` ＋ 同梱 `scripts/**`, `references/**`, `examples/**` |
| サブエージェント＆コマンド | `.claude/agents/**/*.md`, `.claude/commands/**/*.md` |
| ガードレール＆MCP | `.claude/settings.json`（`hooks`, `permissions`）, `.harness/hooks/**`, `.mcp.json` |
| MCP Sync | `.mcp.json`, `.codex/config.toml`, `.gemini/settings.json` |
| 自律ループ＆台帳 | `.harness/workflows/*.md`, `.harness/scripts/*-gate.sh`, `.harness/progress/*.md` |
| 仕様（meta-lang） | `**/*.meta`（`gate.meta`、`specs/**/*.meta` など）。`.gitignore` を尊重し、シンボリックリンクは読まない |
| 仕様（Markdown） | `spec.md`、`*.spec.md`、`*.feature.md`、`*.feature`、`specs/**/*.md`。front matter に `spec:` を持つその他の `.md` は読み取り専用 |

### 組み込み自律ループテンプレート

| テンプレート | フロー概要 |
|---|---|
| `feature-tdd-loop` | 計画 → 小ステップ実装 → `write-tests` スキル → `ScriptGate` → 読み取り専用 `CriticGate` → `HumanGate` |
| `ci-auto-repair` | CI 失敗ログ → 最小再現テスト → 原因修正 → 回帰検証 `ScriptGate` → `CriticGate` → `HumanGate` |
| `safe-db-migration` | スキーマ編集 → `db-migration` スキル＆スクリプト → 適用テスト `ScriptGate` → 破壊的変更 `HumanGate` |
| `multi-agent-spec-to-pr` | Architect → Worker × `test-runner` 隔離ループ → セキュリティ/品質 `CriticGate` → `HumanGate` |

### 診断の重大度

| 重大度 | 意味 | 主な検出例 |
|---|---|---|
| `Blocker` | 実行時に確実に壊れる・暴走リスクがある構造欠陥 | リンク切れ `@import`、フックの `$CLAUDE_FILE_PATHS` 誤記、フックスクリプト不在、反復上限なしループ |
| `Warning` | 意図せぬ逸脱やガード欠如のリスク | 全ツール無制限エージェント、未保護の Soft Rule、`AGENTS.md`/`CLAUDE.md` 重複、コンテキスト予算超過 |
| `Optimization` | 運用性・自律発火精度を高める改善提案 | 未コンパイルのワークフロー、孤立スキル（自動発火が無効でどこからも未参照）、曖昧なスキル発火 `description`、`Stop` フック未設定 |

## 🏗 仕組み

```
CC Harness Studio.app（約 6.7 MB の単一 Rust バイナリ＋UI 完全内蔵）
├── ネイティブデスクトップ殻（tao + wry WKWebView）  ローカル URL を開き、rfd でフォルダ選択
├── ローカルスタジオホスト（axum + WebSocket + notify）
│   ├── 埋め込み React 19 UI（rust-embed ← ui/dist）
│   ├── ファイル監視で外部エディタ・Git 操作の変更を /ws へ即配信
│   └── REST API ＋ ライブ実行トレースのストリーム配信
├── hc-spec（meta-lang 統合: ライブ解析・UTF-16 オフセット変換・アウトライン・静的ゲート・エクスポート）
├── hc-prose（rubicon 統合: Markdown 仕様書の解析・判定表の抜けの厳密列挙・互換性・ゲート・出力）
├── hc-doctor（harness-doctor 統合: 7領域43ルール静的診断・ベースライン差分・証拠インスペクタ・安全 Quick Fix・SARIF/Fix Prompt 出力）
├── hc-core（純 Rust コアエンジン）
│   ├── Unified Harness Graph IR ＆ .gitignore 準拠高速スキャナ
│   ├── Context Stack Simulator ＆ AGENTS/CLAUDE 重複統合
│   ├── Soft-to-Hard ルール抽出＆ガードレール生成
│   ├── ロスレス LoopGraph パーサ＆ハーネスコンパイラ
│   └── Scoped Harness Sandbox（Allowlist・sh -n/JSON 検証・Hunk Diff・スナップショット）
└── hc-runtime（tokio 非同期実行エンジン）
    ├── フック・テストベンチ（模擬 JSON stdin → exit 0 / exit 2 判定）
    ├── 自律ループ＆ScriptGate 検証ランナー
    └── 読み取り専用隔離 `claude -p --output-format stream-json` ランナー
```

## 🔒 セキュリティ

1. **ローカルループバック限定**: サーバは `127.0.0.1` にのみバインドします（デスクトップモードでは起動ごとに空きポートを自動割当）。
2. **Scoped Harness Sandbox**: 通常の編集は `hc_core::sandbox::is_allowed_path` を経由します。MCP Sync はプロジェクトの `.codex/config.toml` と `.gemini/settings.json` への不足分の追加と復元も許可します。ローカルのスナップショットは変更前のファイル全体を保存するため、共有しないでください。アプリ本体コード（`src/**` 等）、`.git/**`、`.env*`、`CLAUDE.local.md`、秘密鍵（`*.pem`, `*.key`, `id_rsa*`, `id_ed25519*`）、およびシンボリックリンクによるリポジトリ外脱出を完全に遮断します。ハーネス関連ファイル以外で書き込めるのは仕様書（`*.meta` と rubicon 規約の Markdown 仕様書 `spec.md` / `*.spec.md` / `*.feature(.md)` / `specs/**/*.md`）だけで、コードのファイルには書き込みません。
3. **書き込み前バリデーション**: `.json` は構文・スキーマ検証（`.claude/settings.json` は `hooks` と `permissions` のみ構造化マージして未知キーを保持）、`.sh` は `sh -n` 構文検査を通過したもののみ書き込みます。
4. **AI サブプロセスの厳格な読み取り専用隔離**: `claude -p` は空の一時ディレクトリ上で `--restricted --strict-mcp-config --tools Read,Grep,Glob --permission-mode dontAsk --no-session-persistence` と `LOCKDOWN_SETTINGS`（`.env*`, `.ssh`, `.aws`, 鍵ファイル, `CLAUDE.local.md` 遮断）を付けて実行し、`Write` / `Edit` / `Bash` は一切許可しません。
5. **テレメトリなし**: 利用状況の送信やバックグラウンド通信は一切行いません。通信するのは、手元の CLI を使う次の機能だけです。PR レビュー診断は、画面を開いたときのログイン確認と、調査を始めたときの PR 取得に `gh` を使います。AI 機能は、実行したときに `claude` を使います。PR レビュー診断の AI 機能では、レビューの指摘も Anthropic に送られます。Studio から PR を作る場合は `git` と `gh` を使います。

## 🛠 開発

<a href="PLAN.md">設計仕様書</a>

<img src="https://img.shields.io/badge/Rust-Edition_2024-154BFF?logo=rust&logoColor=white" alt="Rust">
<img src="https://img.shields.io/badge/React-19-154BFF?logo=react&logoColor=white" alt="React 19">
<img src="https://img.shields.io/badge/XYFlow-v12-154BFF" alt="XYFlow v12">

### 技術スタック

- **コア＆ランタイム**: Rust（Edition 2024）, `tokio`, `ignore`, `globset`, `similar`, `serde_yaml`
- **デスクトップ＆サーバ**: `axum` 0.8（REST + WebSocket）, `notify` 8, `rust-embed`, `tao` + `wry`（WKWebView）, `rfd`
- **フロントエンド**: React 19 + TypeScript + Vite 6 + Tailwind CSS v4 + `@xyflow/react` v12 + `@dagrejs/dagre` + CodeMirror 6 + `lucide-react`

### ディレクトリ構成

```
cc-harness-studio/
├── crates/
│   ├── hc-mcp/                # MCP Sync CLI
│   ├── hc-core/               # Unified Harness IR・スキャナ・シミュレータ・Soft-to-Hard・コンパイラ・Lint・Sandbox
│   ├── hc-runtime/            # フックテストベンチ・ループ検証ランナー・読み取り専用 claude -p ストリーム実行器
│   ├── hc-spec/               # meta-lang Spec Studio エンジン（解析・証明ビュー・ゲート・エクスポート・テンプレート）
│   ├── hc-prose/              # rubicon Prose Studio エンジン（Markdown 解析・判定表／状態機械の分析・互換性・ゲート・出力）
│   ├── hc-doctor/             # harness-doctor IDE エンジン（43ルール診断・ベースライン差分・証拠インスペクタ・Quick Fix・CLI）
│   └── hc-studio/             # ハイブリッド CLI・Axum REST/WS サーバ・ファイル監視・tao/wry ネイティブウィンドウ
├── ui/
│   ├── public/                # アプリアイコン・ファビコン
│   └── src/
│       ├── views/             # ConsoleView / TopologyView / DoctorView / LoopsView / ContextWorkbenchView / McpView / GuardrailsView / ExecutionLabView / SpecStudioView / ProseStudioView
│       ├── workbench/         # ハーネスエディタ・AI パネル・下のパネル・ステータスバー
│       ├── doctor/            # Harness Doctor API・行ハイライト付き CodeMirror 6 エディタ・SARIF/Prompt/CI 出力モーダル
│       ├── spec/              # meta-lang の CodeMirror 言語定義・決定表モデル・証明／状態機械／決定表／ゲート／出力パネル
│       ├── prose/             # Markdown 仕様書向け CodeMirror 拡張・Quick Fix・診断／要件／モデル／ゲート／互換性パネル
│       └── components/        # CodeEditor (CM6) / DraftEditor / NodeInspector / CommandPalette
├── examples/pocket-ledger/    # 実践サンプル（階層ルール・同梱スクリプト・PreToolUse フック・自律ループ）
└── scripts/                   # bundle.sh（.app パッケージング）、gen_icon.py（アイコン生成）
```

### コマンド

```bash
# Rust の単体・結合テストを全実行
cargo test --workspace

# フロントエンド型検査＆本番ビルド
cd ui && npm run build

# フロントエンド HMR 開発モード（2 つのターミナルで起動）
cargo run -p cc-harness-studio -- studio examples/pocket-ledger --port 4173
cd ui && npm run dev

# アプリアイコン（PNG / ICNS / favicon）を再生成
python3 scripts/gen_icon.py

# GitHub Pages のデザインから README バナーを生成（要 Chrome）
python3 scripts/gen_eyecatch.py --only readme

# macOS .app バンドルを生成（SIGN_IDENTITY 未指定ならアドホック署名）
scripts/bundle.sh

# 署名・公証済みのリリース成果物を target/dist に生成
SIGN_IDENTITY="Developer ID Application: ..." NOTARY_PROFILE=<notarytool のプロファイル名> scripts/release.sh
```

## 🤝 コントリビュート

Issue と Pull Request を歓迎します。PR を出す前に `cargo test --workspace` と `cd ui && npm run build` が通ることを確認してください。

特に助かること:
- 🐛 不具合の報告・エッジケースのハーネスフィクスチャ追加
- 🧭 組み込み自律ループテンプレート・静的診断ルールの拡充
- 🌐 他エージェント標準（Codex / Cursor / Windsurf / Copilot 等）へのさらなる対応
- 🐧 Linux / 🪟 Windows 向けネイティブパッケージング

## 📄 ライセンス

MIT License です。詳しくは [LICENSE](LICENSE) を見てください。

## 🙏 謝辞

- AI 実行基盤である Anthropic の [Claude Code](https://claude.com/claude-code)
- Spec Studio の仕様言語と検証器である [meta-lang](https://github.com/karamage/meta-lang)
- Prose Studio の Markdown 仕様書リンターである [rubicon](https://github.com/karamage/rubicon)
- Harness Doctor IDE の 7 領域 43 ルール静的診断エンジンである [harness-doctor](https://github.com/karamage/harness-doctor)
- グラフキャンバスとエディタを支える [React Flow / XYFlow](https://reactflow.dev) と [CodeMirror 6](https://codemirror.net)
- 軽量ネイティブアプリと高速バックエンドを支える [wry](https://github.com/tauri-apps/wry)・[tao](https://github.com/tauri-apps/tao)・[Axum](https://github.com/tokio-rs/axum)
- README の構成の参考にした [cc-auto-review](https://github.com/karamage/cc-auto-review) と [opcode](https://github.com/winfunc/opcode)

---

<div align="center">
  <p>気に入ったら、GitHub でスターを付けていただけると励みになります。先行公開のお知らせは X の <a href="https://x.com/kara_mage">@kara_mage</a> でご案内します。</p>
  <a href="https://github.com/karamage/cc-harness-studio/issues">不具合を報告</a>
  ·
  <a href="https://github.com/karamage/cc-harness-studio/issues">機能を提案</a>
</div>
