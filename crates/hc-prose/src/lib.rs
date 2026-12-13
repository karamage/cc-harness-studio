//! # hc-prose
//!
//! [rubicon](https://github.com/karamage/rubicon) を CC Harness Studio に組み込み、
//! **自然言語で書いた Markdown 仕様書の論理構造** をエディタ上で検査するための解析エンジン。
//!
//! rubicon のパイプライン（Markdown → 構造化 IR → meta-lang による判定表・状態機械の証明 → lint）を
//! プロセス内で直接呼び出し、エディタが必要とするビューを生成する。
//!
//! - [`analyze`]: 診断（UTF-16 範囲付き）・IR・アウトライン・規範語トークン
//! - [`insight`][]: 判定表の欠落区間の全列挙と挿入用の行、状態機械の到達性
//! - [`scenes`]: Quality Gate / Gherkin / テストベクトル / トレーサビリティ等の出力
//! - [`compat`]: 保存済み版・git リビジョンとの後方互換性比較
//! - [`gate`][]: 生成ゲートの静的実行（外部コマンドは常に除外）
//! - [`workspace`]: 仕様書の列挙・読み込み・テンプレート・Claude Code フック

pub mod analyze;
pub mod compat;
pub mod gate;
pub mod insight;
pub mod offsets;
pub mod scenes;
pub mod workspace;

pub use analyze::{ProseAnalysis, ProseOptions, RUBICON_VERSION, analyze};

/// rubicon のルールカタログ（UI のルール一覧・説明パネル用）。
#[derive(Debug, serde::Serialize)]
pub struct RuleInfo {
    pub code: &'static str,
    pub severity: &'static str,
    pub title_en: &'static str,
    pub title_ja: &'static str,
    pub why_en: &'static str,
    pub why_ja: &'static str,
    pub bad: &'static str,
    pub good: &'static str,
}

pub fn rules() -> Vec<RuleInfo> {
    rubicon::rules::RULES
        .iter()
        .map(|r| RuleInfo {
            code: r.code,
            severity: r.severity.label(),
            title_en: r.title.0,
            title_ja: r.title.1,
            why_en: r.why.0,
            why_ja: r.why.1,
            bad: r.bad,
            good: r.good,
        })
        .collect()
}
