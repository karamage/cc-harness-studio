//! バイトオフセット（meta-lang の Span）を、エディタ（CodeMirror）が扱う UTF-16 オフセットと
//! 1 始まりの行・列へ変換するユーティリティ。

use meta_lang::diag::Span;
use serde::Serialize;

/// エディタ上の範囲。`from` / `to` は UTF-16 コード単位、`line` / `col` は 1 始まり。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Default)]
pub struct Range {
    pub from: usize,
    pub to: usize,
    pub line: usize,
    pub col: usize,
    pub end_line: usize,
    pub end_col: usize,
}

/// テキスト 1 つ分の変換テーブル。
pub struct OffsetMap {
    /// バイト位置 → UTF-16 位置（長さ = バイト数 + 1）
    utf16: Vec<u32>,
    /// 各行の先頭バイト位置
    line_starts: Vec<usize>,
    len: usize,
}

impl OffsetMap {
    pub fn new(text: &str) -> Self {
        let mut utf16 = Vec::with_capacity(text.len() + 1);
        let mut acc: u32 = 0;
        for ch in text.chars() {
            let n = ch.len_utf8();
            for _ in 0..n {
                utf16.push(acc);
            }
            acc += ch.len_utf16() as u32;
        }
        utf16.push(acc);
        let mut line_starts = vec![0];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push(i + 1);
            }
        }
        OffsetMap { utf16, line_starts, len: text.len() }
    }

    /// バイト位置を UTF-16 位置に変換する（範囲外は末尾へ丸める）。
    pub fn to_utf16(&self, byte: usize) -> usize {
        self.utf16[byte.min(self.len)] as usize
    }

    /// UTF-16 位置をバイト位置に変換する（ホバー位置の逆引き用）。
    pub fn to_byte(&self, utf16: usize) -> usize {
        match self.utf16.binary_search(&(utf16 as u32)) {
            Ok(mut i) => {
                // 同じ UTF-16 値を持つマルチバイト文字の先頭バイトへ寄せる
                while i > 0 && self.utf16[i - 1] == utf16 as u32 {
                    i -= 1;
                }
                i
            }
            Err(i) => i.min(self.len),
        }
    }

    /// バイト位置が属する行（0 始まり）。
    pub fn line_index(&self, byte: usize) -> usize {
        match self.line_starts.binary_search(&byte.min(self.len)) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    /// 行（0 始まり）の先頭バイト位置。
    pub fn line_start(&self, line: usize) -> usize {
        self.line_starts.get(line).copied().unwrap_or(self.len)
    }

    /// 行（0 始まり）の末尾（改行の直前）のバイト位置。
    pub fn line_end(&self, line: usize) -> usize {
        match self.line_starts.get(line + 1) {
            Some(next) => next.saturating_sub(1),
            None => self.len,
        }
    }

    /// 1 始まりの (行, 列)。列は UTF-16 単位で数える。
    pub fn line_col(&self, byte: usize) -> (usize, usize) {
        let li = self.line_index(byte);
        let col = self.to_utf16(byte) - self.to_utf16(self.line_starts[li]);
        (li + 1, col + 1)
    }

    pub fn range(&self, span: Span) -> Range {
        let start = span.start.min(self.len);
        let end = span.end.max(span.start).min(self.len);
        let (line, col) = self.line_col(start);
        let (end_line, end_col) = self.line_col(end);
        Range { from: self.to_utf16(start), to: self.to_utf16(end), line, col, end_line, end_col }
    }

    pub fn byte_range(&self, start: usize, end: usize) -> Range {
        self.range(Span::new(start, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn マルチバイト文字を含むテキストで正しく変換できる() {
        let text = "a日本\n😀b";
        let m = OffsetMap::new(text);
        // 'a' = 1 byte, '日' '本' = 3 bytes 各, '\n' = 1, '😀' = 4 bytes (UTF-16 で 2)
        assert_eq!(m.to_utf16(0), 0);
        assert_eq!(m.to_utf16(1), 1);
        assert_eq!(m.to_utf16(4), 2);
        assert_eq!(m.to_utf16(7), 3);
        assert_eq!(m.to_utf16(8), 4);
        assert_eq!(m.to_utf16(12), 6);
        assert_eq!(m.to_byte(6), 12);
        assert_eq!(m.to_byte(2), 4);
        assert_eq!(m.line_col(8), (2, 1));
        assert_eq!(m.line_col(12), (2, 3));
        assert_eq!(m.line_end(0), 7);
    }
}
