# CLAUDE.md

AI ハーネス（AGENTS.md / CLAUDE.md、スキル、エージェント、コマンド、ワークフロー、フック）のための macOS アプリ。Rust + gpui 0.2.2。AI はローカルの `claude -p` を読み取り専用で使う。

## コマンド

```bash
cargo test --workspace                       # 変更の前後で必ず通す
cargo build -p cc-harness-code
scripts/capture.sh <出力先> [状態...]         # 画面の撮影。見た目を変えたら撮って確かめる
scripts/bundle.sh                            # .app を作る
scripts/gen_sample.sh                        # examples/pocket-ledger を変えたら実行する
```

## 構成

- `crates/core` — 画面と AI に依存しない処理。`scan`（分類と参照）、`workflow`（mermaid の読み書き。往復で文章を失わないこと）、`layout`、`lint`、`apply`（書き込みの安全境界）、`store`。
- `crates/ai` — `command.rs` の引数が読み取り専用の境界。`Write` / `Edit` / `Bash` を決して足さない。AI の出力は `schema.rs` で検証してから使う。
- `crates/app` — gpui の画面。`workspace.rs` がタブ、AI の仕事、改善ループをまとめ、`insights.rs` と `evolve.rs` は `impl Workspace` の描画。エディタは `editor/`（文字列操作は `buffer.rs` でテストする）。

## 規則

- ファイルを書くのはアプリだけで、`hc_core::apply::write_file` を通す。書けるパスを広げるときは `apply::allowed` のテストも足す。
- 書体はシステム書体（`theme::UI_FONT`）と `theme::MONO` だけ。装飾的な書体や斜体の見出しは使わない。
- 色・書体・時間は `theme.rs` にだけ書く。
- 常に動くアニメーションを足さない。待機中の CPU は 1% 未満に保つ（ホバーや選択中だけ動かす）。
- 日本語の長い文章は `ja_text::ja` で描く（禁則処理）。
- コメントは日本語で書く。
