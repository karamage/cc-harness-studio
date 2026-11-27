<div align="center">
  <img src="crates/app/assets/AppIcon.png" alt="CC Harness Code のロゴ" width="120" height="120">

  <h1>CC Harness Code</h1>

  <p><strong>AGENTS.md、スキル、ワークフロー。散らばった AI ハーネスを、ひとつの画面で。</strong></p>

  <p>
    AI エージェントを自律的に動かすためのハーネス（文脈、スキル、サブエージェント、コマンド、ワークフロー、フック）を<br>
    全体図で見渡し、フロー図で編集し、手元の <code>claude -p</code> に評価と改善を繰り返させる macOS アプリです。
  </p>

  <p>
    <img src="https://img.shields.io/badge/macOS-13%2B-000000?logo=apple&logoColor=white" alt="macOS 13 以降">
    <img src="https://img.shields.io/badge/Rust-stable-B7410E?logo=rust&logoColor=white" alt="Rust stable">
    <img src="https://img.shields.io/badge/UI-gpui-6E56CF" alt="gpui">
    <img src="https://img.shields.io/badge/.app-7MB-2ea44f" alt=".app 7MB">
    <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-yellow.svg" alt="MIT License"></a>
  </p>

  <p><a href="README.md">English README</a></p>
</div>

<p align="center">
  <img src="docs/images/atlas.png" alt="ハーネスの全体図。文脈、エージェントとコマンド、スキル、ワークフロー、フックと MCP を列に並べ、参照を線で結んでいる" width="880">
</p>

> [!NOTE]
> Anthropic とは関係のない個人のプロジェクトです。Claude は Anthropic, PBC の商標です。

## なぜ作ったか

AI を自律的に動かすには、AGENTS.md / CLAUDE.md、スキル、サブエージェント、スラッシュコマンド、ワークフロー、フックを組み合わせる必要があります。しかし実際には、これらは Markdown とスクリプトとして各所に散らばり、どれがどれを呼ぶのか、常に何トークン読み込まれているのか、どこが弱いのかが見えません。リポジトリが大きいほど、管理は手作業になります。

CC Harness Code は、ハーネスを「ファイルの束」ではなく「つながった仕組み」として扱います。

## 機能

### 全体図

リポジトリを走査し（`.gitignore` に従い、AI は使いません）、ハーネスの要素を種類ごとの列に並べます。`@path` の取り込み、Markdown のリンク、スキル名への言及、ワークフローからの呼び出し、入れ子の文脈ファイルを線で結びます。要素にホバーすると、つながっている線だけが残ります。

| 種類 | 見つけるもの |
|---|---|
| 文脈 | `AGENTS.md`、`CLAUDE.md`（任意の階層）、`GEMINI.md`、`.claude/rules/`、`.github/copilot-instructions.md`、`.cursor/rules/` |
| エージェント | `.claude/agents/*.md` |
| コマンド | `.claude/commands/*.md` |
| スキル | `SKILL.md` |
| ワークフロー | `.harness/workflows/`、`workflows/` などにある、mermaid の flowchart を含む Markdown |
| フック / MCP | `.claude/settings.json` の `hooks`、`.mcp.json` の `mcpServers` |

### フロー図エディタ

<img src="docs/images/flow.png" alt="ワークフローのフロー図。ノードを選ぶと右のインスペクタでラベル、種類、指示を編集できる" width="880">

ワークフローの正本は **Markdown の中の mermaid `flowchart`** です。GitHub でもそのまま図になり、AI もそのまま読めるので、専用の形式は作りません。

- ノードの形がハーネスでの役割を表します: `([開始/終了])`、`[ステップ]`、`{判定}`、`[[skill: 名前]]`、`((エージェント))`、`[(文脈)]`、`{{ループ}}`、`>人の確認]`
- ドラッグで動かし、ノードの下の点を引いてつなぎ、ツールバーから追加します。自動整列と縦横の切り替えもあります
- 手で置いた位置は `%% @layout` コメントに、ノードごとの指示は `## id · ラベル` の節に書き戻します。図の外の文章は残します
- 判定から戻る辺（自律的な修正ループ）は破線で区別します。存在しないスキルを呼ぶノードは赤く示します

### Markdown エディタ

<img src="docs/images/editor.png" alt="AGENTS.md を編集し、右にプレビューを並べた画面" width="880">

自前のエディタで、折り返し、見出しの段階的な文字サイズ、frontmatter の色分け、`@path` の強調、日本語の IME、Undo/Redo、リストの継続、行の入れ替えに対応します。編集・分割・プレビュー・フロー図を切り替えられ、プレビューの中の mermaid も図として描きます。インスペクタには、トークン数、目次、そのファイルへの指摘、参照している/されている要素が出ます。

### インサイト

<img src="docs/images/insights.png" alt="総合点、5 つの観点のレーダー、観点ごとの内訳、Claude によるリポジトリの読み取り" width="880">

静的な検査（すぐに出て、毎回同じ結果）と、Claude による評価を並べます。

- 静的な検査: ルートの文脈ファイルの有無と長さ、参照切れ、AGENTS.md と CLAUDE.md の重複、スキルの description（無い・短い・発動条件が無い）、名前の不一致、ワークフローの参照切れ・孤立したノード・終了点の欠如、検証コマンドや禁止事項の記載、フックの有無など
- Claude の評価: README、パッケージ定義、CI、ソースの配置とハーネスを読み、5 つの観点（文脈、スキル、ワークフロー、検証ループ、安全境界）で採点し、指摘と改善案を返します。改善案は差分で確認してから適用します

### 自律改善ループ

<img src="docs/images/evolve.png" alt="3 周の自律改善で点数が 58 から 72 に伸びた記録" width="880">

評価 → 提案 → 適用 → 再評価を、目標点に届くか予定の周回を終えるまで繰り返します。2 周目以降は前の周の記録を渡すので、Claude は変更の効果を確かめてから、まだ手を付けていない弱点に進みます。

- **自動で適用** と **1 周ずつ承認** を選べます
- 周ごとの変更はバックアップされ、「この周を元に戻す」でまとめて戻せます
- サンプルのリポジトリでは、3 周で 58 点 → 70 点 → 72 点になりました

### そのほか

- **ワークフローの生成**: やりたいことを一文で書くと、既存のスキルとエージェントを組み合わせた流れを Claude が設計します
- **ファイルの改善**: 開いているファイルを Claude がリポジトリの実態に照らして書き直し、差分を確認してからエディタに反映します
- **コマンドパレット**: ⌘K でファイル、スキル、コマンド、操作を検索します
- **サンプル**: 「サンプルで試す」で、良い点と問題の両方を含むハーネスを展開して試せます

## 安全性

AI の機能はすべて手元の `claude -p` を使います。API キーは要りません。

- Claude は **読み取り専用** で動きます（`--restricted`、`--tools Read,Grep,Glob`、`--permission-mode dontAsk`、作業ディレクトリ外の読み書きの遮断、`.env` や鍵ファイルの読み取り禁止）。変更は JSON の提案として返すだけです
- ファイルを書くのは常にアプリで、書けるのはハーネスの Markdown（`AGENTS.md` / `CLAUDE.md`、`SKILL.md`、`.claude/{skills,agents,commands,rules,workflows}/`、`.harness/`）だけです。`..`、絶対パス、リポジトリの外を指すシンボリックリンク、`settings.json`、`CLAUDE.local.md` には書きません
- 書く前に元のファイルをバックアップします

## インストール

```bash
git clone https://github.com/karamage/cc-harness-code.git
cd cc-harness-code
scripts/bundle.sh          # target/CC Harness Code.app（アドホック署名）
```

Rust（stable）と Xcode のコマンドラインツールが必要です。AI の機能を使うには [Claude Code](https://claude.com/claude-code) をインストールしてください。無くても、全体図、エディタ、フロー図、静的な検査は使えます。

## 使い方

1. 「リポジトリを登録」でクローン済みのフォルダーを選ぶ（ドロップでも可）
2. 全体図で要素とつながりを確かめ、サイドバーやパレットからファイルを開く
3. インサイトで「Claude で解析」を押し、指摘と改善案を見る
4. 自律改善で目標点と周回を決めて「自律改善を始める」

| キー | 操作 |
|---|---|
| ⌘K / ⌘P | コマンドパレット |
| ⌘1 / ⌘2 / ⌘3 | 全体図 / インサイト / 自律改善 |
| ⌘S | 保存 |
| ⌘\ | 編集 → 分割 → プレビュー → フロー図 |
| ⌘N | 新しいワークフロー |
| ⇧⌘I | このファイルを Claude で改善 |
| ⇧⌘↩ | Claude で解析 |
| フロー図: ⌫ / ⌘0 / ⌘= / ⌘- / ⇧⌘A | 削除 / 全体 / 拡大 / 縮小 / 整列 |

## 開発

```bash
cargo test --workspace                  # core / ai / app のテスト
cargo run -p cc-harness-code -- <repo>  # リポジトリを開いて起動
scripts/capture.sh <出力先>              # 各画面を撮影（target/demo-data を使う）
```

画面を出さずに AI の処理だけを動かす入口もあります。

```bash
cargo run -p cc-harness-code -- --audit <repo>                 # 監査して保存
HC_ROUNDS=3 cargo run -p cc-harness-code -- --audit <repo>     # 自動適用で 3 周の改善ループ
cargo run -p cc-harness-code -- --generate <repo> "目的"        # ワークフローを生成して標準出力へ
```

| クレート | 役割 |
|---|---|
| `crates/core` | 走査、分類、参照の抽出、ワークフローの形式（mermaid の読み書き）、自動配置、静的検査、差分、安全な書き込み、保存 |
| `crates/ai` | `claude -p` の実行、プロンプト、JSON Schema と出力の検証 |
| `crates/app` | gpui の画面（ホーム、全体図、エディタ、フロー図、インサイト、自律改善） |

設定と解析結果は `~/.config/cc-harness-code/` に保存します（`CC_HARNESS_HOME` で変更できます）。

## ライセンス

MIT。同梱の JetBrains Mono は SIL Open Font License、1 行入力は gpui の例（Apache-2.0、`LICENSES/`）を元にしています。
