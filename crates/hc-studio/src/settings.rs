//! スタジオ自身のユーザー設定（表示言語・`claude -p` 機能ごとのモデル）の読み書き。
//!
//! 保存先は `<config_dir>/CC Harness Studio/settings.json`（macOS: `~/Library/Application Support/...`）。
//! デスクトップ版は起動のたびにポートが変わり localStorage が引き継がれないため、サーバー側で保存する。
//! 対象リポジトリの外にあるアプリ設定なので `hc_core::sandbox` は通さない（`recent.json` と同じ扱い）。

use anyhow::{Context, Result};
use hc_core::i18n::Locale;
use hc_core::ir::ModelChoice;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const SETTINGS_VERSION: u32 = 1;

/// 保存する表示言語。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingsLocale {
    Ja,
    En,
}

impl SettingsLocale {
    pub fn to_locale(self) -> Locale {
        match self {
            SettingsLocale::Ja => Locale::Ja,
            SettingsLocale::En => Locale::En,
        }
    }
}

/// `claude -p` を使う機能ごとの既定モデル。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelSettings {
    /// Execution Lab の AI タスク（実行ごとのセレクトの初期値）
    pub exec_lab: ModelChoice,
    /// PR 調査の AI モードと、診断前の AI 環境チェック
    #[serde(default = "default_sonnet")]
    pub pr_review_scan: ModelChoice,
    /// PR レビューの AI 深掘り分析
    pub pr_review_deep: ModelChoice,
    /// PR レビューの改善案生成
    pub pr_review_plan: ModelChoice,
    /// Harness Doctor の指摘に対する AI 修正案生成
    #[serde(default = "default_sonnet")]
    pub doctor_fix: ModelChoice,
    /// AI パネルの会話と、エディタの選択範囲の書き換え
    #[serde(default)]
    pub composer: ModelChoice,
    /// Skill の選択の評価（実行ごとのセレクトの初期値）
    #[serde(default)]
    pub skill_lab: ModelChoice,
}

fn default_sonnet() -> ModelChoice {
    ModelChoice::Sonnet
}

impl Default for ModelSettings {
    fn default() -> Self {
        // 既存の挙動（Execution Lab は default、PR レビュー / Doctor は sonnet 既定）に合わせる
        Self {
            exec_lab: ModelChoice::Default,
            pr_review_scan: ModelChoice::Sonnet,
            pr_review_deep: ModelChoice::Sonnet,
            pr_review_plan: ModelChoice::Sonnet,
            doctor_fix: ModelChoice::Sonnet,
            composer: ModelChoice::Default,
            skill_lab: ModelChoice::Default,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StudioSettings {
    pub version: u32,
    /// 未保存（`None`）のときは UI・メニューとも OS／ブラウザの言語に従う
    pub locale: Option<SettingsLocale>,
    pub models: ModelSettings,
}

impl Default for StudioSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            locale: None,
            models: ModelSettings::default(),
        }
    }
}

/// 既定の保存先。テストや一時利用では `HC_STUDIO_CONFIG_DIR` で上書きできる。
pub fn store_path() -> Option<PathBuf> {
    let base = match std::env::var_os("HC_STUDIO_CONFIG_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => dirs::config_dir()?.join("CC Harness Studio"),
    };
    Some(base.join("settings.json"))
}

/// 設定を読み込む。ファイルが無い・壊れている・一部の項目が不正な場合は、その部分だけ既定値で補う。
pub fn load_from(path: &Path) -> StudioSettings {
    let Ok(raw) = std::fs::read_to_string(path) else {
        return StudioSettings::default();
    };
    match serde_json::from_str::<Value>(&raw) {
        Ok(value) => from_value_lenient(&value),
        Err(e) => {
            tracing::warn!("設定ファイルを読み込めないため既定値を使います: {e}");
            StudioSettings::default()
        }
    }
}

/// 項目単位で解釈する（1 項目の不正で全設定を失わないようにする）。
fn from_value_lenient(value: &Value) -> StudioSettings {
    let mut out = StudioSettings::default();
    if let Some(loc) = value.get("locale") {
        out.locale = serde_json::from_value(loc.clone()).unwrap_or(None);
    }
    if let Some(models) = value.get("models") {
        let pick = |key: &str, fallback: ModelChoice| {
            models
                .get(key)
                .and_then(|v| serde_json::from_value::<ModelChoice>(v.clone()).ok())
                .unwrap_or(fallback)
        };
        let d = ModelSettings::default();
        out.models = ModelSettings {
            exec_lab: pick("exec_lab", d.exec_lab),
            pr_review_scan: pick("pr_review_scan", d.pr_review_scan),
            pr_review_deep: pick("pr_review_deep", d.pr_review_deep),
            pr_review_plan: pick("pr_review_plan", d.pr_review_plan),
            doctor_fix: pick("doctor_fix", d.doctor_fix),
            composer: pick("composer", d.composer),
            skill_lab: pick("skill_lab", d.skill_lab),
        };
    }
    out
}

/// 一時ファイルへ書いてから rename し、書き込み途中のファイルが残らないようにする。
pub fn save_to(path: &Path, settings: &StudioSettings) -> Result<()> {
    let parent = path.parent().context("設定ファイルの保存先が不正です")?;
    std::fs::create_dir_all(parent)?;
    let json = serde_json::to_string_pretty(settings)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let s = load_from(&dir.path().join("settings.json"));
        assert_eq!(s, StudioSettings::default());
        assert_eq!(s.models.exec_lab, ModelChoice::Default);
        assert_eq!(s.models.pr_review_deep, ModelChoice::Sonnet);
        assert_eq!(s.models.pr_review_plan, ModelChoice::Sonnet);
        assert_eq!(s.models.doctor_fix, ModelChoice::Sonnet);
        assert_eq!(s.locale, None);
    }

    #[test]
    fn round_trip_preserves_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("settings.json");
        let s = StudioSettings {
            version: SETTINGS_VERSION,
            locale: Some(SettingsLocale::En),
            models: ModelSettings {
                exec_lab: ModelChoice::Opus,
                pr_review_scan: ModelChoice::Haiku,
                pr_review_deep: ModelChoice::Custom("claude-opus-5-5".into()),
                pr_review_plan: ModelChoice::Haiku,
                doctor_fix: ModelChoice::Opus,
                composer: ModelChoice::Haiku,
                skill_lab: ModelChoice::Sonnet,
            },
        };
        save_to(&path, &s).unwrap();
        assert_eq!(load_from(&path), s);
        assert!(!path.with_extension("json.tmp").exists());
    }

    #[test]
    fn broken_json_yields_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(load_from(&path), StudioSettings::default());
    }

    #[test]
    fn invalid_field_falls_back_individually() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(
            &path,
            r#"{"version":1,"locale":"ja","models":{"exec_lab":"opus","pr_review_deep":"--evil","pr_review_plan":"claude-haiku-5-5"}}"#,
        )
        .unwrap();
        let s = load_from(&path);
        assert_eq!(s.locale, Some(SettingsLocale::Ja));
        assert_eq!(s.models.exec_lab, ModelChoice::Opus);
        assert_eq!(s.models.pr_review_deep, ModelChoice::Sonnet);
        assert_eq!(s.models.pr_review_plan, ModelChoice::Custom("claude-haiku-5-5".into()));
    }

    #[test]
    fn unknown_locale_is_treated_as_unset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        std::fs::write(&path, r#"{"locale":"fr"}"#).unwrap();
        assert_eq!(load_from(&path).locale, None);
    }
}
