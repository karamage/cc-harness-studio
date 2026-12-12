//! # hc-spec
//!
//! [meta-lang](https://github.com/karamage/meta-lang) 仕様形式言語を CC Harness Studio に組み込むための
//! エディタ向け解析エンジン。meta-lang のコンパイラ・形式検証器・フォーマッタ・Gate エンジンを
//! プロセス内で直接呼び出し、エディタが必要とする構造化ビューを生成する。

pub mod analyze;
pub mod gate;
pub mod offsets;
pub mod outline;
pub mod workspace;

pub use analyze::{SpecAnalysis, analyze, format};

/// 同梱している meta-lang のバージョン。
pub const META_LANG_VERSION: &str = "0.1.2";
