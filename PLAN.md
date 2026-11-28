# CC Harness Studio — ゼロベース再構築計画書

> [!IMPORTANT]
> 本計画は、現行の `cc-harness-code`（v0.1.0）を延命改修するものではなく、既存のUIとドメインモデルを全面破棄し、**「AIを自律的に動かすための統合ハーネス設計・配線・検証スタジオ」**としてゼロから作り直すための設計仕様書である。

---

## 1. なぜゼロから作り直すのか（現状コードの根本的失敗）

現行のコードベース（約1.3万行の Rust + `gpui 0.2.2`）を調査した結果、ユーザーの指摘通り**「ハーネス構築ツール」の名を借りた「使い勝手の悪い自作Markdownエディタ」**に堕していることを確認した。部分的なUI手直しでは解決できない6つの構造的欠陥が存在する。

### 1.1 現行実装（v0.1.0）の6つの致命的欠陥

| # | 領域 | 現行コードの実態と問題点 |
|---|---|---|
| 1 | **プロダクト構造の矮小化** | 左サイドバーにファイルを並べ、クリックするとテキストエディタが開くだけのファイルビューア構造になっている。UIコード（`crates/app` 約7,800行）のうち約2,500行が自前のテキストバッファ・1行入力・禁則折り返し処理の車輪の再発明に費やされ、ハーネスを構造的に設計・組み立てるGUIが存在しない。 |
| 2 | **スクリプトと設定ファイルの分断・拒絶** | 自律ハーネスの要であるシェルスクリプト・Pythonスクリプト・Hooks設定・MCP定義が完全に分断されている。特に `crates/core/src/apply.rs` が **`.md` 以外のファイル書き込みを全面拒否**しているため、`.claude/settings.json`（Hooks / Permissions）、`.mcp.json`、スキル同梱の `scripts/*.sh`、フックスクリプトを作成・編集・適用することすらできない。 |
| 3 | **ワークフローとループが「死んだ絵」** | `.harness/workflows/*.md` 内の Mermaid 図を編集するだけで、実際のエージェント実行機構（スラッシュコマンド、サブエージェント委任、`Stop` 検証フック、ループランナー）に一切接続されていない。最大反復回数・終了条件・失敗時の差し戻し出力・進捗引き継ぎ（Progress Ledger）といった**自律ループの制御セマンティクス**も欠落している。 |
| 4 | **コンテキスト合成の不可視性** | ルート `AGENTS.md` / `CLAUDE.md`、サブディレクトリの階層コンテキスト、glob条件付きの `.claude/rules/*.md`、`@path` による再帰インポート、スキル発動時の段階的読込（Progressive Disclosure）がバラバラのファイルとして扱われている。`@path` のトークン加算やリンク切れ展開すら行われず、「ある作業時に結局どんなコンテキストが何トークン注入されるのか」が見えない。 |
| 5 | **自然言語ルールと決定論的制御の乖離** | `AGENTS.md` に「生成SQLを手で触るな」「完了前に必ずテストを通せ」と自然言語で書いても、長文コンテキスト下のLLMは頻繁に無視する。これを決定論的な `PreToolUse` ブロッカーや `Stop` 検証フック＋スクリプトへ落とし込む設計導線が皆無である。 |
| 6 | **UI/UXと情報設計の崩壊** | ① 上部セグメントナビとブラウザ風タブバーが同じ画面（全体図・インサイト）を二重管理しており操作体系が破綻している。<br>② `atlas.rs`（全体図）は画面上半分が空白で、カード名は20文字前後で切れ、Hooks/MCPは誰とも繋がらず右端に浮いている（追加・配線も不可）。<br>③ `insights.rs` / `evolve.rs` は巨大な点数リングとレーダーチャートが画面の半分を占領し、肝心の問題指摘や改善内容が画面下端で途切れる。<br>④ `claude -p` 実行中（数分間）の挙動が11pxのフッター1行しか見えず、完全なブラックボックスになっている。 |

---

## 2. 再定義するプロダクトビジョン：「CC Harness Studio」

自律的に動くAIシステムを構築するとは、個別の `.md` ファイルを執筆することではない。**「文脈（Context）」「能力バンドル（Skill + Script + MCP）」「役割分担（Subagents）」「状態遷移と反復ループ（Workflows & Loops）」「決定論的ガードレール（Hooks & Permissions）」という5つの歯車を噛み合わせ、暴走せずゴールまで自走する制御系（Harness）を組むこと**である。

新しく作る **CC Harness Studio** は、リポジトリ内に散在するMarkdown・JSON・スクリプト群を単一の**「統合ハーネスグラフ（Harness IR）」**として読み解き、**視覚的なシステム設計・構造化フォーム編集・コンテキスト/フックのシミュレーション・実行可能資産へのコンパイル・自律ループのライブ実行検証**を一つのスタジオ画面で完結させる。

```mermaid
flowchart LR
  subgraph Repo["リポジトリ内の分散ファイル群 (Git管理される正本)"]
    MD["Context群 (AGENTS.md / CLAUDE.md / rules/*.md)"]
    SK["Skill Bundles (SKILL.md + scripts/* + references/*)"]
    AG["Subagents & Commands (.claude/agents, commands)"]
    HK["Hooks & Permissions (.claude/settings.json + hooks/*.sh)"]
    MCP["MCP Servers (.mcp.json)"]
    WF["Executable Workflows (.harness/loops/*.yaml, *.md)"]
  end

  subgraph Engine["Rust Core Engine (hc-engine)"]
    IR["Unified Harness Graph IR (双方向同期・静的検証)"]
    SIM["Context & Hook Simulator (合成トークン・発火予測)"]
    COMP["Harness Compiler (LoopからCommand/Hook/Scriptを生成)"]
    RUN["Autonomous Loop & Verification Runner"]
  end

  subgraph Studio["CC Harness Studio UI"]
    V1["1. Topology Canvas (全体配線図)"]
    V2["2. Loop & Graph Builder (自律ループ設計)"]
    V3["3. Context & Bundle Workbench (階層文脈・スキル+スクリプト統合編集)"]
    V4["4. Guardrail Pipeline (Hook・権限・Soft-to-Hard変換)"]
    V5["5. Execution Lab (ドライラン・ライブ実行トレース・Diff適用)"]
  end

  Repo <--> IR
  IR <--> SIM
  IR <--> COMP
  COMP --> Repo
  IR <--> RUN
  IR <--> Studio
  SIM --> V3
  SIM --> V4
  RUN <--> V5
```

---

## 3. コア設計原則（全体方針）

1. **File-First から System-Graph-First へ転換する**
   ユーザーに「どのパスのどのファイルを開くか」を意識させない。まずシステム全体の配線図（Topology）と自律ループ（Workflow Graph）があり、ノードを選択すると構造化インスペクタで設定・プロンプト・同梱スクリプト・権限を一括編集でき、裏側で適切なファイル群へクリーンに書き戻す。
2. **Markdown とスクリプト（Shell / Python / TypeScript）を不可分のバンドルとして扱う**
   スキルは `SKILL.md` 単体ではなく、`SKILL.md` ＋ `scripts/` ＋ `references/` ＋ 必要ツール権限の**「Capability Bundle」**として管理する。フックも JSON 設定と実行スクリプトを一体で作成・構文検査・テスト実行できるようにする。
3. **「描いたグラフ」を「実際にAIを動かす仕組み」へコンパイルする**
   キャンバスで設計したワークフローやループを単なるドキュメントで終わらせない。Claude Code や Codex 等がそのまま実行できるスラッシュコマンド（`.claude/commands/`）、サブエージェント定義（`.claude/agents/`）、終了判定フック（`Stop` / `PostToolUse`）、および自律反復ランナースクリプトへ**双方向コンパイル**する。さらにスタジオ内でも直接ライブ実行・トレースできる。
4. **プロンプトの「お願い」を決定論的ガードレールへ昇華させる**
   「〜するな」「必ずテストを実行せよ」という自然言語の指示（Soft Rule）と、ツール実行前後に強制発火する `PreToolUse` / `PostToolUse` / `Stop` フックおよび `allow/deny` 権限設定（Hard Guardrail）を対比表示し、ワンクリックで決定論的フックへ変換できるようにする。
5. **ロックインゼロの Git-Native 保存形式を守る**
   専用データベースに閉じ込めず、すべての設計結果はリポジトリ内の標準ファイル（`AGENTS.md`, `CLAUDE.md`, `.claude/**`, `.mcp.json`, `.harness/**`）として人間にもAIにも読みやすい形で出力する。

---

## 4. 新ドメインモデル：Unified Harness Graph IR

現行の貧弱な `Item` / `Link` モデルを廃止し、自律AIの動作原理に即した6種のファーストクラス要素と型付きエッジを持つ中間表現（IR）を定義する。

### 4.1 6つのコアエンティティ

1. **`ContextLayer`（コンテキスト層）**
   - スコープ種別：`GlobalRoot`（ルート `AGENTS.md` / `CLAUDE.md`）、`DirectoryScoped`（`packages/api/AGENTS.md` 等）、`GlobRule`（`.claude/rules/*.md` の `paths` / `globs` 指定）、`ImportedDoc`（`@docs/architecture.md` 等の参照文書）。
   - 属性：実効トークン数（単体＋再帰 `@import` 合算）、適用パスパターン、抽出されたコマンド一覧、抽出された禁止・必須ルール一覧。
2. **`CapabilityBundle`（スキル・スクリプト・MCPバンドル）**
   - `SkillBundle`：フロントマター契約（`name`, 発火条件 `description`, `allowed-tools`）、手順本文（`SKILL.md`）、同梱スクリプト群（`scripts/*` のパス・言語・実行権限・引数仕様）、参照知識群（`references/*`, `examples/*`）。
   - `McpServer`：起動コマンド/URL、環境変数キー（値は秘匿）、公開ツール群、トークンオーバーヘッド推定値。
3. **`AgentRole`（サブエージェント・アクター）**
   - 役割名、委任トリガー条件、使用モデル（Opus / Sonnet / Haiku / 継承）、**ツール権限マトリクス**（`Read`, `Grep`, `Glob`, `Edit`, `Write`, `Bash(スコープ指定)`, 特定MCPツール）、注入コンテキスト参照、出力フォーマット契約（Handoff Schema）。
4. **`GuardrailHook`（決定論的ライフサイクルフック＆権限ポリシー）**
   - イベント段階：`SessionStart` / `UserPromptSubmit` / `PreToolUse` / `PostToolUse` / `SubagentStop` / `Stop`。
   - マッチャー条件（対象ツール正規表現・対象ファイルパターン）、実行アクション（インラインコマンド、`.harness/hooks/*.sh` スクリプト、検証プロンプト）、終了コード別の挙動（`0`: 通過、`2`: ブロック＆AIへのフィードバック注入）、および `settings.json` の `permissions.allow` / `deny` ルール。
5. **`LoopGraph`（自律ワークフロー・反復ループグラフ）**
   - 単なるフロー図ではなく実行セマンティクスを持つ有向グラフ（DAG＋明示的フィードバックループ）。
   - ノード型：
     - `Trigger`（手動 `/command` 起動、タスク種別、入力引数）
     - `ContextPrime`（読み込むべき `ContextLayer` / 設計書）
     - `ActionStep`（プロンプト指示ステップ）
     - `SkillInvoke`（`CapabilityBundle` 呼び出し）
     - `AgentDelegate`（`AgentRole` サブエージェント実行）
     - `ScriptGate`（テスト・型検査・Lint等の決定論的コマンド実行と終了コード分岐）
     - `CriticGate`（読み取り専用レビュアーによる品質・要件判定分岐）
     - `LoopSubgraph / RetryEdge`（`max_iterations`、停滞打ち切り条件、周回間の状態ファイル `progress.md` 更新ルール）
     - `HumanGate`（PR作成・本番反映・上限到達時の人間承認ポイント）
6. **`ExecutionRun`（実行トレース・検証セッション）**
   - ワークフロー実行、フックスクリプトのドライラン、またはハーネス改善ループの各ステップログ、所要時間、消費トークン、標準出力/標準エラー、生成ファイル差分、スナップショットID。

---

## 5. UI/UX 全面刷新設計：5つのスタジオワークスペース

迷いを生んでいた「上部ナビ＋重複タブバー＋ファイルツリー＋自作Markdownエディタ」の画面構成を完全に廃止する。
代わりに **左端のスリムなアクティビティレール（5モード切替）＋ モード別のメインキャンバス/ワークベンチ ＋ 右側の文脈連動構造化インスペクタ ＋ 下部の折りたたみ式ライブトレース＆Diffドロワー** というプロフェッショナルIDE（Linear / LangGraph Studio / Figma 系）の一貫した空間構造を採用する。

```mermaid
flowchart TD
  TopBar["統合ヘッダー: リポジトリ切替 | ブランチ | 常時コンテキスト予算ゲージ | 検索・アクションパレット (Cmd+K) | クイック検証実行"]
  Rail["左レール: 1.Topology / 2.Loops / 3.Context & Bundles / 4.Guardrails / 5.Lab"]
  Main["中央メイン領域: 選択モード専用のビジュアルキャンバス / 積層シミュレータ / パイプライン設計器"]
  Inspector["右インスペクタ: 選択ノードの構造化GUIフォーム + 内蔵コードエディタ (MD / Bash / Python / JSON切替)"]
  Drawer["下部ドロワー: ライブ実行トレース・ストリームログ / 複数ファイル横断 Hunk Diff レビュー & 1クリックロールバック"]

  TopBar --> Rail
  TopBar --> Main
  TopBar --> Inspector
  Main --> Drawer
```

### 5.1 View 1: System Topology Canvas（システム全体配線キャンバス）

現行の「見るだけで文字が切れる全体図（Atlas）」を、**リポジトリ全体のハーネスを俯瞰・直接構築できるインタラクティブ設計キャンバス**へ作り変える。

- **スイムレーン＆クラスタ構造**：`Context Hierarchy` → `Entrypoints (Commands & Triggers)` → `Agents & Workflows` → `Skill & Script Bundles` → `Hooks & MCP Guardrails` の論理レイヤーで自動整列しつつ、自由なパン・ズーム・ノード配置・サブグループ折りたたみに対応する。
- **ダイレクト・ワイヤリング（直接配線）**：
  - `Agent` ノードから `Skill` や `MCP` ノードへ線を引くと、エージェントの許可ツール/スキル参照が自動追加される。
  - `Context` ノードから別の文書ノードへ線を引くと、`@path` インポートが挿入される。
  - `Hook` ノードにスクリプトを接続すると、`.claude/settings.json` とスクリプトパスが自動結線される。
- **リアルタイム診断オーバーレイ**：リンク切れ参照、どこからも呼ばれない孤立スキル、全ツール無制限継承の危険なエージェント、トークン肥大化ノードをキャンバス上のバッジとエッジ色で即座に識別できる。
- **クイック作成パレット**：キャンバス上のダブルクリックまたは `+` から、テンプレート付きで新規 Agent / Skill Bundle（スクリプト雛形込み） / Workflow Loop / Hook Guardrail をその場で生成する。

### 5.2 View 2: Autonomous Loop & Workflow Studio（自律ループ設計＆コンパイラ）

「AIを自律的に走らせるループとグラフの構築」の中核となるビジュアルスタジオである。

- **コンポーネントパレットからのドラッグ＆ドロップ構築**：リポジトリ内の既存スキル・サブエージェント・検証スクリプト（`package.json` の scripts や `Cargo.toml` のテストコマンドも自動検出して候補提示）をキャンバスへ直接ドロップして組める。
- **ファーストクラスの「自律ループ枠（Loop Frame）」**：
  - 「実装 → テスト実行（`ScriptGate`） → レビュアー監査（`CriticGate`） → NGなら修正へ戻る」というサイクルを視覚的なループブロックとして定義する。
  - インスペクタで **最大反復回数（例：5回）**、**終了条件（テスト終了コード0 ＋ Critical指摘0件）**、**コンテキスト汚染防止策（周回ごとにサブエージェントを起動するか、`progress.md` に要約を書き出すか）**、**上限到達時のエスカレーション先（HumanGate停止）** をフォームで設定できる。
- **ワンクリック・ハーネスコンパイル**：
  - 設計したループグラフを保存すると、正本（`.harness/workflows/<name>.md` の拡張Mermaid＋構造化メタデータ）だけでなく、**実際に Claude Code 等で `/run-<name>` として呼び出せるスラッシュコマンド定義や、ループ強制用の検証スクリプトへコンパイル出力**できる（出力前に必ずDiffプレビューを表示）。
- **組み込みループテンプレート**：
  - `Feature TDD Loop`（計画 → 小ステップ実装 → テスト検証 → 読み取り専用レビュー → PR準備）
  - `CI Failure Auto-Repair Loop`（ログ取得 → 再現テスト → 修正 → 回帰検証ループ）
  - `Safe DB / Schema Migration Loop`（スキーマ編集 → 生成スクリプト実行 → マイグレーション検証 → 手編集禁止チェック）
  - `Multi-Agent Spec-to-PR Pipeline`（Architect → Worker × Verifier Loop → Security/Code Critic → Human Approval）

### 5.3 View 3: Context & Bundle Workbench（コンテキスト階層＆バンドル統合編集）

バラバラの `.md` やスクリプトを個別に開く苦痛をなくし、**「動的コンテキスト積層シミュレータ」**と**「バンドル単位の構造化エディタ」**を提供する。

- **Context Stack Simulator（コンテキスト積層シミュレータ）**：
  - リポジトリ内の任意のディレクトリ／ファイル（例：`packages/api/src/index.ts`）と想定タスクを入力すると、AIのコンテキストウィンドウに実際に読み込まれる順序でレイヤーを積み上げ表示する。
  - **Token Budget Waterfall**：常時読込（ルート `CLAUDE.md` / `AGENTS.md` ＋ 全スキル `description`）→ パス連動読込（下層 `AGENTS.md` / `.claude/rules/`）→ `@import` 展開先 → トリガーされた `SKILL.md` 本文のトークン内訳をバーで可視化する。
  - **重複・矛盾ディテクタ**：`AGENTS.md` と `CLAUDE.md` の重複率や食い違うコマンド記述をハイライトし、「`CLAUDE.md` を `@AGENTS.md` 参照＋差分のみに統合する」リファクタリングをワンクリックで提案・適用する。
- **Capability Bundle Editor（スキル＋スクリプト一体型エディタ）**：
  - スキルを選ぶと、`SKILL.md` だけでなく同梱の `scripts/*.sh`、`scripts/*.py`、`references/*.md` が1つのバンドルビューとして開く。
  - 上部に構造化フォーム（スキル名、発火条件 `description` の品質チェッカー、許可ツール選択）、下部にファイルタブ付きの本格コードエディタ（CodeMirror 6 による Markdown / Bash / Python / JSON ハイライト、完璧な日本語IME）を備える。
- **Subagent Role Matrix（サブエージェント権限・役割エディタ）**：
  - 全サブエージェントを一覧比較できるマトリクスビューを備え、モデル割当・Read/Write/Bash権限・MCPアクセス権の過剰付与を一目で是正できる。

### 5.4 View 4: Guardrails & Hook Pipeline（決定論的フック・安全境界ビルダー）

生JSON（`.claude/settings.json`）を手書きさせず、**エージェントの行動フェーズに沿った決定論的制御パイプライン**を視覚的に構築する。

- **ライフサイクル・パイプラインビュー**：
  `SessionStart` ➔ `UserPromptSubmit` ➔ `PreToolUse` ➔ `PostToolUse` ➔ `SubagentStop` ➔ `Stop` の6ステージを横軸に並べ、各ステージにぶら下がるフックとスクリプトをカード表示する。
- **フック・テストベンチ**：
  模擬イベントペイロード（例：`Edit` ツールで `packages/api/drizzle/0001.sql` を書き換えようとしたJSON入力）を与えてフックスクリプトをその場でサンドボックス実行し、期待通りブロック（終了コード2）されるか、環境変数参照ミス（例：現行サンプルにある `$CLAUDE_FILE_PATHS` の誤記など）がないかを即座に検証できる。
- **Soft-to-Hard Rule Compiler（自然言語ルールの決定論的フック化）**：
  `AGENTS.md` 内の禁止事項（「`drizzle/` 配下を手編集しない」「`.env` を読まない」「完了前に `pnpm test` を通す」等）を解析し、まだフックや `permissions.deny` で保護されていないルールを検出して、対応する `PreToolUse` / `Stop` フックスクリプトと `settings.json` エントリを自動生成する。

### 5.5 View 5: Execution Lab & Diagnostics（実行検証ラボ・改善ループ）

現行の「点数とレーダーチャートだけのインサイト／自律改善」を廃止し、**エンジニアリングとして意味のある静的検査・ライブ実行トレース・AI共同設計ラボ**へ刷新する。

- **Actionable Harness Diagnostics（実行可能な診断リスト）**：
  曖昧な「61点」ではなく、重要度（Blocker / Warning / Optimization）別に具体的な構造欠陥を列挙し、すべての項目に「該当ノードをキャンバスで開く」「Quick Fix差分を生成する」直結アクションを持たせる。
- **Live Execution & Stream Trace（リアルタイム実行観測）**：
  - AIによるハーネス監査・ワークフロー自動設計・自律改善ループ、およびワークフローのドライラン実行中、`claude` や検証スクリプトが**今どのファイルを読み、どのツールを呼び、どの検証ゲートを通過/失敗したか**をリアルタイムのタイムラインとして可視化する。
- **Multi-File Transaction & Hunk Diff Reviewer**：
  変更案は必ずファイル横断のサイドバイサイド／ユニファイドDiffで確認でき、ファイル単位の採否選択と、適用前の自動スナップショット保存・世代別ワンクリック巻き戻しを保証する。

---

## 6. 技術スタックとシステムアーキテクチャの選定

「遠慮するな。最高の物を作れ」という方針に基づき、現行の `gpui 0.2.2` によるUI実装は全面廃棄する。

### 6.1 なぜ `gpui 0.2.2` を捨てるのか
現行版が「ただのマークダウンエディタ」かつ「UI/UXが劣悪」になった最大の技術的要因は、高水準ウィジェットもグラフキャンバスも持たない初期段階の `gpui` 上で、テキスト入力・日本語折り返し・ノード配線・スクロール制御をすべて低レベルプリミティブから手書きしようとしたことにある。その結果、開発工数の大半が基本UIの維持に吸い取られ、文字切れ・レイアウト崩れ・フォームUIの欠如を招いた。

### 6.2 採用アーキテクチャ：Rust Native Engine + Tauri v2 / React 19 + XYFlow + CodeMirror 6

バックエンドの高速性・安全性・CLI実行能力は **Rust** で極限まで高め、フロントエンドのグラフ操作とスタジオUXには世界最高峰のノードグラフ＆エディタ技術（**React 19 + TypeScript + `@xyflow/react` + CodeMirror 6 + Tailwind CSS**）を採用し、**macOS ネイティブアプリ（`.app` / Tauri v2 WKWebView）としても、ローカルデーモン＋ブラウザ（`hc studio`）としても、ヘッドレスCLI（`hc check` / `hc compile` / `hc run`）としても動作するハイブリッド構成**でゼロから構築する。

| レイヤー | 採用技術 | 選定理由と役割 |
|---|---|---|
| **Core & Graph Engine (`crates/hc-core`)** | Rust (stable) | `.gitignore` 準拠の超高速リポジトリ走査（数ms）、Unified Harness IR、コンテキスト階層＆トークン合成計算、静的構造検査（Lint）、Mermaid/YAML/JSON/Frontmatter のロスレス双方向パーサ、ハーネスコンパイラ、アトミックバックアップ付き安全書き込み境界。 |
| **Runtime & AI Engine (`crates/hc-runtime`)** | Rust (`tokio` / 非同期プロセス制御) | フックスクリプトのドライラン検証実行、決定論的ゲート実行、`claude -p --output-format stream-json` 等のリアルタイムストリーム解析とセキュリティ隔離（読み取り専用境界・秘密ファイル遮断）、自律改善ループ制御。 |
| **Desktop & Local Host (`crates/hc-app`)** | Rust (`tauri v2` / `axum` IPC & WebSocket) | macOS ネイティブ `.app` バンドル生成、ネイティブファイルダイアログ、ファイルシステム変更監視（外部エディタやGit操作とのリアルタイム同期）、フロントエンドへのリアルタイムイベント配信。軽量ローカルサーバーモードも兼ねるためテスト・検証も容易。 |
| **Studio Frontend (`ui/`)** | React 19 + TypeScript + Vite + Tailwind CSS + Lucide | 情報密度が高く視認性に優れたダークスタジオUI、キーボードファースト操作（`Cmd+K` パレット、ショートカット完備）、レスポンシブな3ペイン＋ドロワー空間。 |
| **Node Graph Engine** | `@xyflow/react` (React Flow v12) + `dagre` / `elkjs` 自動レイアウト | LangGraph Studio や Dify 等で実証済みの最高峰グラフUI。カスタムリッチノード、複数入出力ポート、ループバックエッジ描画、サブグラフ（Loop Frame）、ミニマップ、ズーム連動LOD（詳細度切替）を実現。 |
| **Code & Diff Editor** | CodeMirror 6 | 完璧なmacOS日本語IME対応、Markdown / Shell / Python / JSON / YAML シンタックスハイライト、サイドバイサイドDiffビューア。 |

---

## 7. 安全境界（Security & Write Boundary）の再設計

旧版の「`.md` 以外一切書き込み不可」という過剰制約を解消しつつ、リポジトリのアプリケーション本体コードや秘密情報を絶対に破壊・漏洩させない**「Scoped Harness Sandbox」**を Rust コア層に実装する。

1. **書き込み許可スコープ（Allowlist）の適正化**
   - 文脈・ルール：`AGENTS.md`, `CLAUDE.md`, `GEMINI.md`（任意階層）, `.claude/rules/**/*.md`, `.cursor/rules/**/*`, `.github/copilot-instructions.md`
   - エージェント・コマンド・スキル：`.claude/agents/**/*.md`, `.claude/commands/**/*.md`, `**/SKILL.md` および各スキルディレクトリ直下の `scripts/**`, `references/**`, `examples/**`
   - ワークフロー・ハーネス専用資産：`.harness/**`（ワークフロー定義、コンパイル済みループスクリプト、フックスクリプト、進捗台帳テンプレート）
   - ハーネス設定JSON：`.claude/settings.json`（`hooks` と `permissions` セクションの構造化マージ更新のみ許可し、未知のキーを破壊しない）、`.mcp.json`
2. **多層バリデーションとロールバック保証**
   - シンボリックリンク脱出・パストラバーサル（`..`）・`CLAUDE.local.md`・`.env*`・鍵ファイルへのアクセスを完全遮断する。
   - `.json` 書き込み時は構文およびスキーマ検証を通過したもののみ書き込み、`.sh` スクリプト書き込み時は `sh -n` による構文チェックを自動実行する。
   - すべての書き込み・コンパイル・AI適用操作は**トランザクション単位で自動スナップショット**を作成し、1クリックで変更前の状態へ完全に復元できるようにする。
3. **AI サブプロセスの厳格隔離**
   - スタジオが裏で呼び出す `claude -p` には引き続き直接のファイル書き込み権限（`Write`/`Edit`/`Bash`）を与えず、秘密情報（`.env`, `.ssh`, `.aws`, 鍵類）の読み取りを `LOCKDOWN_SETTINGS` で遮断した上で、構造化JSON提案のみを受け取り Rust 側の安全境界を通して適用する。

---

## 8. ゼロベース構築フェーズ（実装ステップ）

承認後、既存コードをクリーンに整理・置換し、以下の5フェーズで一気通貫に実装・検証を行う。

### Phase 1: 旧コード撤去と Rust Core / Runtime v2 の構築
- 既存の `crates/app`（GPUI実装）および旧 `crates/core`・`crates/ai` を再編し、`crates/hc-core`（Unified Harness IR、スキャナ、再帰 `@import` ＆トークン計算、コンテキスト積層シミュレータ、拡張Lint、Soft-to-Hardルール抽出、ハーネスコンパイラ、Scoped Harness Sandbox書き込み層）と `crates/hc-runtime`（フックテスト実行器、ストリームAIランナー、自律ループランナー）を実装する。
- 単体テスト・結合テストを整備し、すべてのデータ変換・双方向同期・安全境界を検証する。

### Phase 2: Studio UI 基盤と System Topology Canvas（全体配線図）の実装
- React 19 + TypeScript + Vite + Tailwind CSS + `@xyflow/react` + CodeMirror 6 によるフロントエンド基盤と、Rust ホスト（ネイティブデスクトップ起動＋ローカルスタジオサーバー＋リアルタイムファイル監視）を構築する。
- 5モードのアクティビティレール、統合ヘッダー、`Cmd+K` コマンドパレット、および **View 1: System Topology Canvas**（レイヤー整列、ノード追加、ドラッグ配線による `@import` / Skill付与 / Hook結線、孤立・エラー診断バッジ）を完成させる。

### Phase 3: Autonomous Loop & Workflow Studio ＋ ハーネスコンパイラの実装
- **View 2: Loop & Workflow Studio** を実装する。`Loop Frame`（反復上限・終了条件・進捗台帳設定）、`ScriptGate`、`CriticGate`、`HumanGate` 等の専用カスタムノードと、構造化インスペクタ、組み込みループテンプレート4種を構築する。
- ループグラフと Markdown（拡張Mermaid）のロスレス双方向変換に加え、スラッシュコマンド／検証スクリプトへの**ハーネスコンパイル機能**を実装する。

### Phase 4: Context Workbench・Bundle Builder・Guardrail Pipeline の実装
- **View 3: Context & Bundle Workbench**（対象パス別のコンテキスト積層シミュレータ、Token Waterfall、重複統合リファクタ、Skill＋`scripts/` 一体型エディタ、Subagent権限マトリクス）を実装する。
- **View 4: Guardrails & Hook Pipeline**（6段階ライフサイクルビュー、`.claude/settings.json` 双方向GUI編集、模擬イベントによるフック・テストベンチ、`AGENTS.md` の自然言語禁止事項からフックスクリプトを生成する Soft-to-Hard Compiler）を実装する。

### Phase 5: Execution Lab・サンプル刷新・E2E検証・macOS `.app` パッケージング
- **View 5: Execution Lab**（アクション直結型診断リスト、リアルタイムAI実行ストリームトレース、ワークフロードライラン実行、複数ファイル横断 Hunk Diff レビュー＆スナップショット復元）を実装する。
- サンプルプロジェクト（`examples/pocket-ledger`）もスクリプト・フック・階層コンテキスト・複数自律ループを含む実践的構成へアップグレードし、ビルド・全自動テスト・実画面レンダリング検証・`.app` バンドル生成まで完遂する。

---

## 9. 実装開始前の確認事項

全体方針と大枠の指示に基づき、技術選定からUI設計まで最適解で設計した。このまま **Phase 1 からゼロベースでの全面再構築**に着手してよいか確認したい。特に指定がなければ、以下の推奨構成で進める。

1. **アプリ基盤**：Rust バックエンド（`hc-core` / `hc-runtime` / `hc-host`）＋ Tauri v2 ネイティブ `.app` ＆ ローカルWebスタジオ両対応（React 19 + `@xyflow/react` + CodeMirror 6）
2. **対象ハーネス互換性**：Claude Code（`CLAUDE.md`, `.claude/{skills,agents,commands,rules,settings.json}`, `.mcp.json`）および汎用エージェント標準（`AGENTS.md`, `SKILL.md`, `.harness/`）の双方をネイティブサポート
