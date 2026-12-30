//! CC Harness Studio コアエンジン（`hc-core`）。
//!
//! リポジトリ内に散在する Markdown・JSON・スクリプト群を単一の
//! 「Unified Harness Graph IR」として解析・検証・シミュレート・コンパイルし、
//! Scoped Harness Sandbox 経由で安全に書き戻す。

pub mod behavior;
pub mod compiler;
pub mod consolidate;
pub mod diff;
pub mod files;
pub mod frontmatter;
pub mod harness_test;
pub mod i18n;
pub mod ir;
pub mod lint;
pub mod mcp;
pub mod refactor;
mod repo_copy;
pub mod rules;
pub mod sandbox;
pub mod scan;
mod shell;
pub mod simulator;
pub mod skill_trigger;
pub mod tokens;
pub mod wiring;
pub mod workflow;
