//! 多言語対応（i18n）基盤モジュール。
//!
//! スレッドローカルのロケールコンテキストと `Locale` 列挙型を提供し、
//! HTTP リクエストの `Accept-Language` ヘッダー等に応じて診断・トレース・差分プランの文言を切り替える。

use std::cell::Cell;

/// サポート対象の言語ロケール。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    Ja,
    En,
}

impl Locale {
    /// 言語タグ文字列（例: `"en"`, `"en-US"`, `"ja-JP"`）から `Locale` を判定する。
    pub fn from_tag(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.starts_with("en") {
            Locale::En
        } else if lower.starts_with("ja") {
            Locale::Ja
        } else {
            Locale::En
        }
    }

    /// HTTP の `Accept-Language` ヘッダー値から優先ロケールを解決する。
    /// ヘッダーが無い場合はデフォルト（`Ja`）を返す。
    pub fn from_accept_language(header: Option<&str>) -> Self {
        let Some(raw) = header else {
            return Locale::default();
        };
        for part in raw.split(',') {
            let tag = part.split(';').next().unwrap_or("").trim();
            if tag.is_empty() {
                continue;
            }
            let lower = tag.to_ascii_lowercase();
            if lower.starts_with("ja") {
                return Locale::Ja;
            }
            if lower.starts_with("en") {
                return Locale::En;
            }
        }
        Locale::default()
    }

    /// BCP-47 言語コードを返す。
    pub fn as_str(self) -> &'static str {
        match self {
            Locale::Ja => "ja",
            Locale::En => "en",
        }
    }

    /// 英語ロケールかどうかを返す。
    pub fn is_en(self) -> bool {
        self == Locale::En
    }
}

thread_local! {
    static CURRENT_LOCALE: Cell<Locale> = const { Cell::new(Locale::Ja) };
}

/// 現在のスレッドに設定されているロケールを取得する。
pub fn current_locale() -> Locale {
    CURRENT_LOCALE.with(|c| c.get())
}

/// 指定したロケールのスコープ内でクロージャを実行し、終了時に元のロケールへ復元する。
pub fn with_locale<F, R>(locale: Locale, f: F) -> R
where
    F: FnOnce() -> R,
{
    struct Guard(Locale);
    impl Drop for Guard {
        fn drop(&mut self) {
            CURRENT_LOCALE.with(|c| c.set(self.0));
        }
    }
    let prev = CURRENT_LOCALE.with(|c| c.replace(locale));
    let _guard = Guard(prev);
    f()
}

/// 現在のスレッドロケールに応じて日本語／英語の文字列を選択する。
pub fn tr<'a>(ja: &'a str, en: &'a str) -> &'a str {
    tr_loc(current_locale(), ja, en)
}

/// 明示指定されたロケールに応じて日本語／英語の文字列を選択する。
pub fn tr_loc<'a>(locale: Locale, ja: &'a str, en: &'a str) -> &'a str {
    match locale {
        Locale::Ja => ja,
        Locale::En => en,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_accept_language_header() {
        assert_eq!(Locale::from_accept_language(Some("en-US,en;q=0.9,ja;q=0.8")), Locale::En);
        assert_eq!(Locale::from_accept_language(Some("ja,en-US;q=0.9")), Locale::Ja);
        assert_eq!(Locale::from_accept_language(None), Locale::Ja);
    }

    #[test]
    fn scoped_locale_restores_previous() {
        assert_eq!(current_locale(), Locale::Ja);
        let res = with_locale(Locale::En, || {
            assert_eq!(current_locale(), Locale::En);
            tr("日本語", "English")
        });
        assert_eq!(res, "English");
        assert_eq!(current_locale(), Locale::Ja);
    }
}
