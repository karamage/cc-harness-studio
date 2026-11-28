//! トークン数推定器（英語・日本語混在のハーネス文書向け）。

/// テキストの実効トークン数を推定する。
/// ASCII は約4文字=1トークン、日本語（ひらがな・カタカナ・漢字・全角記号）は約1.3文字=1トークンとして算出する。
pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut ascii_chars = 0usize;
    let mut non_ascii_chars = 0usize;
    for ch in text.chars() {
        if ch.is_ascii() {
            ascii_chars += 1;
        } else {
            non_ascii_chars += 1;
        }
    }
    let ascii_tokens = ascii_chars.div_ceil(4);
    let non_ascii_tokens = (non_ascii_chars * 10).div_ceil(13);
    (ascii_tokens + non_ascii_tokens).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn estimates_english_and_japanese() {
        assert_eq!(estimate_tokens(""), 0);
        assert!(estimate_tokens("hello world") >= 3);
        assert!(estimate_tokens("日本語のハーネス設計仕様書") >= 8);
    }
}
