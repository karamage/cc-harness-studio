//! rubicon の「1 始まりの行・文字単位の列」を、エディタ（CodeMirror / JavaScript 文字列）が使う
//! UTF-16 コード単位のオフセットへ変換する。

use serde::Serialize;

/// エディタ上の範囲（UTF-16 オフセット + 表示用の行・列）。
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
pub struct Range {
    pub from: usize,
    pub to: usize,
    /// 1 始まりの開始行
    pub line: usize,
    /// 1 始まりの開始列（文字単位）
    pub col: usize,
}

/// 行頭の UTF-16 オフセット表。
pub struct LineMap<'a> {
    text: &'a str,
    /// 各行の開始バイト位置
    starts: Vec<usize>,
    /// 各行の開始 UTF-16 オフセット
    starts16: Vec<usize>,
}

impl<'a> LineMap<'a> {
    /// `text` は改行が LF に正規化済みであること（rubicon の `SourceFile` と同じ前提）。
    pub fn new(text: &'a str) -> Self {
        let mut starts = vec![0];
        let mut starts16 = vec![0];
        let mut u16 = 0usize;
        for (i, ch) in text.char_indices() {
            u16 += ch.len_utf16();
            if ch == '\n' {
                starts.push(i + 1);
                starts16.push(u16);
            }
        }
        LineMap { text, starts, starts16 }
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// 1 始まりの行のテキスト（改行を含まない）。範囲外は空文字列。
    pub fn line_text(&self, line: usize) -> &'a str {
        if line == 0 || line > self.starts.len() {
            return "";
        }
        let s = self.starts[line - 1];
        let e = self.starts.get(line).map(|e| e - 1).unwrap_or(self.text.len());
        &self.text[s..e.max(s)]
    }

    /// 行頭の UTF-16 オフセット。
    pub fn line_start16(&self, line: usize) -> usize {
        let l = line.clamp(1, self.starts16.len());
        self.starts16[l - 1]
    }

    /// 行末（改行の直前）の UTF-16 オフセット。
    pub fn line_end16(&self, line: usize) -> usize {
        let t = self.line_text(line);
        self.line_start16(line) + t.encode_utf16().count()
    }

    /// 1 始まりの文字列 `col` を UTF-16 オフセットへ変換する（行末を超える列は行末に丸める）。
    pub fn offset16(&self, line: usize, col: usize) -> usize {
        let t = self.line_text(line);
        let width: usize = t.chars().take(col.saturating_sub(1)).map(char::len_utf16).sum();
        self.line_start16(line) + width
    }

    /// 行内のバイト位置を UTF-16 オフセットへ変換する。
    pub fn byte_in_line16(&self, line: usize, byte: usize) -> usize {
        let t = self.line_text(line);
        let b = byte.min(t.len());
        // 文字境界でない位置は直前の境界へ丸める
        let mut b = b;
        while b > 0 && !t.is_char_boundary(b) {
            b -= 1;
        }
        self.line_start16(line) + t[..b].encode_utf16().count()
    }

    /// 診断の位置（`col == 0` は行全体）を範囲に変換する。行全体のときは前後の空白を除く。
    pub fn range(&self, line: usize, col: usize, end_col: usize) -> Range {
        let line = line.clamp(1, self.line_count());
        if col == 0 {
            let t = self.line_text(line);
            let lead = t.len() - t.trim_start().len();
            let from = self.byte_in_line16(line, lead);
            let to = self.byte_in_line16(line, t.trim_end().len()).max(from);
            let col = t[..lead].chars().count() + 1;
            return Range { from, to, line, col };
        }
        let from = self.offset16(line, col);
        let to = if end_col > col { self.offset16(line, end_col) } else { self.line_end16(line) };
        Range { from, to: to.max(from), line, col }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn 日本語と絵文字を含む行の列を_utf16_へ変換できる() {
        let text = "ab\n  あい😀う  \nxyz";
        let m = LineMap::new(text);
        assert_eq!(m.line_count(), 3);
        assert_eq!(m.line_text(2), "  あい😀う  ");
        assert_eq!(m.line_start16(2), 3);
        // 「う」は 6 文字目（😀 は UTF-16 で 2 単位）
        assert_eq!(m.offset16(2, 6), 3 + 2 + 2 + 2);
        let whole = m.range(2, 0, 0);
        assert_eq!(whole.from, 5);
        assert_eq!(whole.to, 5 + 5);
        assert_eq!(whole.col, 3);
        let span = m.range(1, 2, 3);
        assert_eq!((span.from, span.to), (1, 2));
        // 範囲外の行は最終行に丸める
        assert_eq!(m.range(99, 1, 0).line, 3);
    }
}
