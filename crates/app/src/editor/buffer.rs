//! エディタの文字列と選択範囲。画面に依存しないので単体で試せる。
use std::ops::Range;
use std::time::{Duration, Instant};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Typing,
    Delete,
    Other,
}

#[derive(Clone)]
struct Snapshot {
    text: String,
    sel: Range<usize>,
}

pub struct Buffer {
    text: String,
    starts: Vec<usize>,
    pub sel: Range<usize>,
    pub reversed: bool,
    pub marked: Option<Range<usize>>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    last: Option<(Instant, EditKind)>,
    /// 編集のたびに増える。色分けや配置の作り直しの判定に使う
    pub version: u64,
}

const UNDO_LIMIT: usize = 300;
const COALESCE: Duration = Duration::from_millis(900);

impl Buffer {
    pub fn new(text: &str) -> Buffer {
        let mut b = Buffer {
            text: String::new(),
            starts: vec![0],
            sel: 0..0,
            reversed: false,
            marked: None,
            undo: Vec::new(),
            redo: Vec::new(),
            last: None,
            version: 0,
        };
        b.set_raw(text.replace("\r\n", "\n"));
        b
    }

    fn set_raw(&mut self, text: String) {
        self.text = text;
        self.starts = std::iter::once(0).chain(self.text.match_indices('\n').map(|(i, _)| i + 1)).collect();
        self.version += 1;
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn line_count(&self) -> usize {
        self.starts.len()
    }

    /// 行の範囲（改行は含まない）。
    pub fn line_range(&self, line: usize) -> Range<usize> {
        let start = self.starts[line.min(self.starts.len() - 1)];
        let end = self.starts.get(line + 1).map_or(self.text.len(), |s| s - 1);
        start..end
    }

    pub fn line(&self, line: usize) -> &str {
        &self.text[self.line_range(line)]
    }

    pub fn line_of(&self, offset: usize) -> usize {
        match self.starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }

    pub fn cursor(&self) -> usize {
        if self.reversed { self.sel.start } else { self.sel.end }
    }

    pub fn anchor(&self) -> usize {
        if self.reversed { self.sel.end } else { self.sel.start }
    }

    pub fn selected_text(&self) -> &str {
        &self.text[self.sel.clone()]
    }

    fn clamp(&self, o: usize) -> usize {
        let mut o = o.min(self.text.len());
        while !self.text.is_char_boundary(o) {
            o -= 1;
        }
        o
    }

    pub fn move_to(&mut self, o: usize) {
        let o = self.clamp(o);
        self.sel = o..o;
        self.reversed = false;
        self.last = None;
    }

    pub fn select_to(&mut self, o: usize) {
        let o = self.clamp(o);
        let anchor = self.anchor();
        if o < anchor {
            self.sel = o..anchor;
            self.reversed = true;
        } else {
            self.sel = anchor..o;
            self.reversed = false;
        }
        self.last = None;
    }

    pub fn select_all(&mut self) {
        self.sel = 0..self.text.len();
        self.reversed = false;
    }

    pub fn prev_boundary(&self, o: usize) -> usize {
        self.text[..o].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    pub fn next_boundary(&self, o: usize) -> usize {
        self.text[o..].graphemes(true).next().map_or(self.text.len(), |g| o + g.len())
    }

    fn class(c: char) -> u8 {
        if c.is_whitespace() {
            0
        } else if c.is_alphanumeric() || c == '_' {
            if c.is_ascii() { 1 } else { 3 }
        } else {
            2
        }
    }

    pub fn word_left(&self, o: usize) -> usize {
        let mut it = self.text[..o].char_indices().rev().peekable();
        while let Some(&(_, c)) = it.peek() {
            if c.is_whitespace() && c != '\n' {
                it.next();
            } else {
                break;
            }
        }
        let Some(&(i, c)) = it.peek() else { return 0 };
        if c == '\n' {
            return i;
        }
        let cls = Self::class(c);
        let mut pos = i;
        for (j, ch) in it {
            if Self::class(ch) != cls || ch == '\n' {
                break;
            }
            pos = j;
        }
        pos
    }

    pub fn word_right(&self, o: usize) -> usize {
        let mut it = self.text[o..].char_indices().peekable();
        while let Some(&(_, c)) = it.peek() {
            if c.is_whitespace() && c != '\n' {
                it.next();
            } else {
                break;
            }
        }
        let Some(&(i, c)) = it.peek() else { return self.text.len() };
        if c == '\n' {
            return o + i + 1;
        }
        let cls = Self::class(c);
        let mut end = o + i;
        for (j, ch) in it {
            if Self::class(ch) != cls || ch == '\n' {
                return o + j;
            }
            end = o + j + ch.len_utf8();
        }
        end
    }

    pub fn line_start(&self, o: usize) -> usize {
        self.line_range(self.line_of(o)).start
    }

    pub fn line_end(&self, o: usize) -> usize {
        self.line_range(self.line_of(o)).end
    }

    /// 行頭の空白の後ろ。すでにそこにいれば本当の行頭。
    pub fn smart_home(&self, o: usize) -> usize {
        let r = self.line_range(self.line_of(o));
        let line = &self.text[r.clone()];
        let first = r.start + (line.len() - line.trim_start().len());
        if o == first { r.start } else { first }
    }

    fn checkpoint(&mut self, kind: EditKind) {
        let now = Instant::now();
        let coalesce = matches!(self.last, Some((t, k)) if k == kind && kind != EditKind::Other && now - t < COALESCE);
        if !coalesce {
            self.undo.push(Snapshot { text: self.text.clone(), sel: self.sel.clone() });
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
        }
        self.redo.clear();
        self.last = Some((now, kind));
    }

    /// 範囲を置き換え、カーソルを挿入した文字の後ろへ置く。
    pub fn replace(&mut self, range: Range<usize>, new: &str, kind: EditKind) {
        let range = self.clamp(range.start)..self.clamp(range.end);
        self.checkpoint(kind);
        let mut t = String::with_capacity(self.text.len() + new.len());
        t.push_str(&self.text[..range.start]);
        t.push_str(new);
        t.push_str(&self.text[range.end..]);
        self.set_raw(t);
        let c = range.start + new.len();
        self.sel = c..c;
        self.reversed = false;
        // 句読点や改行で区切ると、元に戻す単位が自然になる
        if new.contains(['\n', ' ', '。', '、']) {
            self.last = None;
        }
    }

    pub fn insert(&mut self, s: &str) {
        let kind = if s.chars().count() == 1 { EditKind::Typing } else { EditKind::Other };
        self.replace(self.sel.clone(), s, kind);
    }

    /// 全体を差し替える（外部での変更や図の編集）。元に戻せる。
    pub fn set_text(&mut self, text: &str) {
        if text == self.text {
            return;
        }
        self.checkpoint(EditKind::Other);
        let cursor = self.cursor().min(text.len());
        self.set_raw(text.to_string());
        let c = self.clamp(cursor);
        self.sel = c..c;
        self.marked = None;
        self.last = None;
    }

    pub fn backspace(&mut self) {
        if self.sel.is_empty() {
            let c = self.cursor();
            if c == 0 {
                return;
            }
            // 行頭の字下げは 2 文字ずつ消す
            let ls = self.line_start(c);
            let before = &self.text[ls..c];
            let start = if !before.is_empty() && before.chars().all(|ch| ch == ' ') && before.len() >= 2 {
                c - if before.len() % 2 == 0 { 2 } else { 1 }
            } else {
                self.prev_boundary(c)
            };
            self.replace(start..c, "", EditKind::Delete);
        } else {
            self.replace(self.sel.clone(), "", EditKind::Delete);
        }
    }

    pub fn delete_forward(&mut self) {
        if self.sel.is_empty() {
            let c = self.cursor();
            let end = self.next_boundary(c);
            self.replace(c..end, "", EditKind::Delete);
        } else {
            self.replace(self.sel.clone(), "", EditKind::Delete);
        }
    }

    pub fn delete_word_left(&mut self) {
        if self.sel.is_empty() {
            let c = self.cursor();
            self.replace(self.word_left(c)..c, "", EditKind::Other);
        } else {
            self.backspace();
        }
    }

    pub fn delete_to_line_start(&mut self) {
        let c = self.cursor();
        let ls = self.line_start(c);
        let start = if ls == c { self.prev_boundary(c) } else { ls };
        self.replace(start..c, "", EditKind::Other);
    }

    pub fn undo(&mut self) -> bool {
        let Some(s) = self.undo.pop() else { return false };
        self.redo.push(Snapshot { text: self.text.clone(), sel: self.sel.clone() });
        self.set_raw(s.text);
        self.sel = s.sel;
        self.reversed = false;
        self.last = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(s) = self.redo.pop() else { return false };
        self.undo.push(Snapshot { text: self.text.clone(), sel: self.sel.clone() });
        self.set_raw(s.text);
        self.sel = s.sel;
        self.reversed = false;
        self.last = None;
        true
    }

    /// 改行。リスト、引用、字下げを引き継ぐ。中身の無いリストの項目ならリストを終える。
    pub fn newline(&mut self) {
        let c = self.cursor();
        let line_no = self.line_of(c);
        let r = self.line_range(line_no);
        let line = self.text[r.start..c.max(r.start)].to_string();
        let indent: String = line.chars().take_while(|ch| *ch == ' ' || *ch == '\t').collect();
        let rest = &line[indent.len()..];
        let marker = list_continuation(rest);
        if let Some((m, content_empty)) = marker {
            if content_empty && self.sel.is_empty() && c == r.end {
                // 空の項目で改行したらマーカーを消す
                self.replace(r.start..r.end, &indent, EditKind::Other);
                return;
            }
            self.replace(self.sel.clone(), &format!("\n{indent}{m}"), EditKind::Other);
        } else {
            self.replace(self.sel.clone(), &format!("\n{indent}"), EditKind::Other);
        }
    }

    fn selected_lines(&self) -> Range<usize> {
        let a = self.line_of(self.sel.start);
        let mut b = self.line_of(self.sel.end);
        if b > a && self.sel.end == self.line_range(b).start {
            b -= 1;
        }
        a..b + 1
    }

    pub fn indent(&mut self) {
        if self.sel.is_empty() {
            self.insert("  ");
            return;
        }
        let lines = self.selected_lines();
        let start = self.line_range(lines.start).start;
        let end = self.line_range(lines.end - 1).end;
        let new: String = self.text[start..end].split('\n').map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n");
        let len = new.len();
        self.replace(start..end, &new, EditKind::Other);
        self.sel = start..start + len;
    }

    pub fn outdent(&mut self) {
        let lines = self.selected_lines();
        let start = self.line_range(lines.start).start;
        let end = self.line_range(lines.end - 1).end;
        let new: String = self.text[start..end]
            .split('\n')
            .map(|l| l.strip_prefix("  ").or_else(|| l.strip_prefix(' ')).or_else(|| l.strip_prefix('\t')).unwrap_or(l).to_string())
            .collect::<Vec<_>>()
            .join("\n");
        let len = new.len();
        let had_sel = !self.sel.is_empty();
        self.replace(start..end, &new, EditKind::Other);
        if had_sel {
            self.sel = start..start + len;
        }
    }

    /// `**` や `` ` `` で選択を囲む。囲まれていれば外す。
    pub fn toggle_wrap(&mut self, mark: &str) {
        let r = self.sel.clone();
        let m = mark.len();
        if r.start >= m && self.text[..r.start].ends_with(mark) && self.text[r.end..].starts_with(mark) {
            let inner = self.text[r.clone()].to_string();
            self.replace(r.start - m..r.end + m, &inner, EditKind::Other);
            self.sel = r.start - m..r.end - m;
            return;
        }
        let inner = self.text[r.clone()].to_string();
        self.replace(r.clone(), &format!("{mark}{inner}{mark}"), EditKind::Other);
        self.sel = r.start + m..r.end + m;
    }

    /// 行を上下に入れ替える。
    pub fn move_lines(&mut self, down: bool) {
        let lines = self.selected_lines();
        if (!down && lines.start == 0) || (down && lines.end >= self.line_count()) {
            return;
        }
        let (a, b) = if down { (lines.start, lines.end + 1) } else { (lines.start - 1, lines.end) };
        let start = self.line_range(a).start;
        let end = self.line_range(b - 1).end;
        let mut ls: Vec<String> = self.text[start..end].split('\n').map(String::from).collect();
        if down {
            let last = ls.pop().unwrap();
            ls.insert(0, last);
        } else {
            let first = ls.remove(0);
            ls.push(first);
        }
        let sel = self.sel.clone();
        let shift = if down { self.line(lines.end).len() + 1 } else { self.line(lines.start - 1).len() + 1 };
        self.replace(start..end, &ls.join("\n"), EditKind::Other);
        self.sel = if down { sel.start + shift..sel.end + shift } else { sel.start - shift..sel.end - shift };
    }

    pub fn select_line(&mut self) {
        let lines = self.selected_lines();
        let start = self.line_range(lines.start).start;
        let end = (self.line_range(lines.end - 1).end + 1).min(self.text.len());
        self.sel = start..end;
        self.reversed = false;
    }

    /// ダブルクリックの単語選択。
    pub fn word_range(&self, o: usize) -> Range<usize> {
        let o = self.clamp(o);
        let c = self.text[o..].chars().next().or_else(|| self.text[..o].chars().next_back());
        let Some(c) = c else { return o..o };
        let cls = Self::class(c);
        let mut start = o;
        for (i, ch) in self.text[..o].char_indices().rev() {
            if Self::class(ch) != cls || ch == '\n' {
                break;
            }
            start = i;
        }
        let mut end = o;
        for (i, ch) in self.text[o..].char_indices() {
            if Self::class(ch) != cls || ch == '\n' {
                break;
            }
            end = o + i + ch.len_utf8();
        }
        start..end
    }

    // UTF-16 との変換（IME とのやり取り）
    pub fn to_utf16(&self, o: usize) -> usize {
        self.text[..self.clamp(o)].encode_utf16().count()
    }

    pub fn from_utf16(&self, o16: usize) -> usize {
        let mut n = 0;
        for (i, ch) in self.text.char_indices() {
            if n >= o16 {
                return i;
            }
            n += ch.len_utf16();
        }
        self.text.len()
    }
}

/// リストの続きのマーカー。2 つ目は項目の中身が空かどうか。
fn list_continuation(rest: &str) -> Option<(String, bool)> {
    for m in ["- [ ] ", "- [x] ", "* [ ] "] {
        if let Some(r) = rest.strip_prefix(m) {
            return Some((m.replace("[x]", "[ ]"), r.trim().is_empty()));
        }
    }
    for m in ["- ", "* ", "+ ", "> "] {
        if let Some(r) = rest.strip_prefix(m) {
            return Some((m.to_string(), r.trim().is_empty()));
        }
    }
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if !digits.is_empty() {
        let after = &rest[digits.len()..];
        if let Some(r) = after.strip_prefix(". ") {
            let n: u64 = digits.parse().unwrap_or(1);
            return Some((format!("{}. ", n + 1), r.trim().is_empty()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_and_offsets() {
        let b = Buffer::new("ab\ncd\n");
        assert_eq!(b.line_count(), 3);
        assert_eq!(b.line(1), "cd");
        assert_eq!(b.line(2), "");
        assert_eq!(b.line_of(3), 1);
        assert_eq!(b.line_of(6), 2);
        let b = Buffer::new("x\r\ny");
        assert_eq!(b.text(), "x\ny");
    }

    #[test]
    fn typing_coalesces_and_undo_redo_restore() {
        let mut b = Buffer::new("");
        b.insert("a");
        b.insert("b");
        b.insert("c");
        assert_eq!(b.text(), "abc");
        assert!(b.undo());
        assert_eq!(b.text(), "");
        assert!(b.redo());
        assert_eq!(b.text(), "abc");
        b.insert(" ");
        b.insert("d");
        b.undo();
        assert_eq!(b.text(), "abc ");
    }

    #[test]
    fn word_motion_handles_ascii_and_japanese() {
        let b = Buffer::new("foo bar_baz 日本語 x");
        assert_eq!(b.word_right(0), 3);
        assert_eq!(b.word_right(3), 11);
        assert_eq!(b.word_left(11), 4);
        let jp = b.text().find('日').unwrap();
        assert_eq!(b.word_right(11), jp + "日本語".len());
        assert_eq!(b.word_range(5), 4..11);
    }

    #[test]
    fn newline_continues_and_ends_lists() {
        let mut b = Buffer::new("- item");
        b.move_to(6);
        b.newline();
        assert_eq!(b.text(), "- item\n- ");
        b.newline();
        assert_eq!(b.text(), "- item\n");
        let mut b = Buffer::new("  3. x");
        b.move_to(6);
        b.newline();
        assert_eq!(b.text(), "  3. x\n  4. ");
        let mut b = Buffer::new("- [x] done");
        b.move_to(10);
        b.newline();
        assert!(b.text().ends_with("\n- [ ] "));
    }

    #[test]
    fn indent_outdent_wrap_and_move_lines() {
        let mut b = Buffer::new("a\nb\nc");
        b.select_all();
        b.indent();
        assert_eq!(b.text(), "  a\n  b\n  c");
        b.outdent();
        assert_eq!(b.text(), "a\nb\nc");
        b.move_to(0);
        b.select_to(1);
        b.toggle_wrap("**");
        assert_eq!(b.text(), "**a**\nb\nc");
        assert_eq!(b.selected_text(), "a");
        b.toggle_wrap("**");
        assert_eq!(b.text(), "a\nb\nc");
        b.move_to(0);
        b.move_lines(true);
        assert_eq!(b.text(), "b\na\nc");
        assert_eq!(b.cursor(), 2);
        b.move_lines(false);
        assert_eq!(b.text(), "a\nb\nc");
    }

    #[test]
    fn backspace_removes_indent_pairs_and_graphemes() {
        let mut b = Buffer::new("    x");
        b.move_to(4);
        b.backspace();
        assert_eq!(b.text(), "  x");
        let mut b = Buffer::new("a👍🏽");
        b.move_to(b.len());
        b.backspace();
        assert_eq!(b.text(), "a");
    }

    #[test]
    fn utf16_round_trip() {
        let b = Buffer::new("a日😀b");
        let o = b.text().find('b').unwrap();
        assert_eq!(b.to_utf16(o), 4);
        assert_eq!(b.from_utf16(4), o);
        assert_eq!(b.smart_home(0), 0);
    }
}
