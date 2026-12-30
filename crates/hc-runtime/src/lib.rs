//! CC Harness Studio ランタイム＆実行エンジン（`hc-runtime`）。
//!
//! - `hook_test`: 模擬ペイロードによるフックスクリプトのドライラン検証器
//! - `harness_test`: 保存したハーネステスト（`.harness/tests`）の実行と合否の判定
//! - `loop_runner`: 自律ループグラフのステップ実行・決定論的ゲート検証ランナー
//! - `ai_runner`: `claude -p --output-format stream-json` の読み取り専用隔離ストリーム実行器
//! - `skill_trial`: 依頼文ごとに AI がどの Skill を選ぶかの評価（ツールは渡さない）
//! - `claude_cli`: `claude` CLI の探索と必要バージョンの確認

pub mod ai_runner;
pub mod claude_cli;
pub mod composer;
pub mod harness_test;
pub mod hook_test;
pub mod loop_runner;
pub mod skill_trial;
