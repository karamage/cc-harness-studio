//! Markdown のエディタ。折り返し、見出しの大きさ、IME、選択、行番号に対応する。
//! 文字列の操作は `buffer`、描画はこのファイルの `EditorElement` が受け持つ。
pub mod buffer;

use crate::theme;
use buffer::Buffer;
use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId, ElementInputHandler,
    Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable, Font, FontStyle, FontWeight,
    GlobalElementId, Hsla, KeyBinding, LayoutId, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, ScrollWheelEvent, ShapedLine, SharedString, Style, TextAlign,
    TextRun, UTF16Selection, UnderlineStyle, Window, WrappedLine, actions, div, fill, font, point,
    prelude::*, px, relative, size,
};
use hc_core::markdown::{Tok, highlight_lines};
use std::ops::Range;

actions!(
    editor,
    [
        Backspace,
        Delete,
        DeleteWordLeft,
        DeleteToLineStart,
        Left,
        Right,
        Up,
        Down,
        SelectLeft,
        SelectRight,
        SelectUp,
        SelectDown,
        WordLeft,
        WordRight,
        SelectWordLeft,
        SelectWordRight,
        LineStart,
        LineEnd,
        SelectLineStart,
        SelectLineEnd,
        DocStart,
        DocEnd,
        SelectDocStart,
        SelectDocEnd,
        PageUp,
        PageDown,
        SelectAll,
        Newline,
        Indent,
        Outdent,
        Undo,
        Redo,
        Copy,
        Cut,
        Paste,
        Bold,
        Italic,
        InlineCode,
        MoveLineUp,
        MoveLineDown,
        SelectLine,
        ShowCharacterPalette,
    ]
);

pub fn bind_keys(cx: &mut App) {
    let c = Some("Editor");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, c),
        KeyBinding::new("shift-backspace", Backspace, c),
        KeyBinding::new("delete", Delete, c),
        KeyBinding::new("alt-backspace", DeleteWordLeft, c),
        KeyBinding::new("cmd-backspace", DeleteToLineStart, c),
        KeyBinding::new("left", Left, c),
        KeyBinding::new("right", Right, c),
        KeyBinding::new("up", Up, c),
        KeyBinding::new("down", Down, c),
        KeyBinding::new("ctrl-b", Left, c),
        KeyBinding::new("ctrl-f", Right, c),
        KeyBinding::new("ctrl-p", Up, c),
        KeyBinding::new("ctrl-n", Down, c),
        KeyBinding::new("shift-left", SelectLeft, c),
        KeyBinding::new("shift-right", SelectRight, c),
        KeyBinding::new("shift-up", SelectUp, c),
        KeyBinding::new("shift-down", SelectDown, c),
        KeyBinding::new("alt-left", WordLeft, c),
        KeyBinding::new("alt-right", WordRight, c),
        KeyBinding::new("alt-shift-left", SelectWordLeft, c),
        KeyBinding::new("alt-shift-right", SelectWordRight, c),
        KeyBinding::new("cmd-left", LineStart, c),
        KeyBinding::new("home", LineStart, c),
        KeyBinding::new("ctrl-a", LineStart, c),
        KeyBinding::new("cmd-right", LineEnd, c),
        KeyBinding::new("end", LineEnd, c),
        KeyBinding::new("ctrl-e", LineEnd, c),
        KeyBinding::new("cmd-shift-left", SelectLineStart, c),
        KeyBinding::new("cmd-shift-right", SelectLineEnd, c),
        KeyBinding::new("cmd-up", DocStart, c),
        KeyBinding::new("cmd-down", DocEnd, c),
        KeyBinding::new("cmd-shift-up", SelectDocStart, c),
        KeyBinding::new("cmd-shift-down", SelectDocEnd, c),
        KeyBinding::new("pageup", PageUp, c),
        KeyBinding::new("pagedown", PageDown, c),
        KeyBinding::new("cmd-a", SelectAll, c),
        KeyBinding::new("enter", Newline, c),
        KeyBinding::new("shift-enter", Newline, c),
        KeyBinding::new("tab", Indent, c),
        KeyBinding::new("shift-tab", Outdent, c),
        KeyBinding::new("cmd-]", Indent, c),
        KeyBinding::new("cmd-[", Outdent, c),
        KeyBinding::new("cmd-z", Undo, c),
        KeyBinding::new("cmd-shift-z", Redo, c),
        KeyBinding::new("cmd-c", Copy, c),
        KeyBinding::new("cmd-x", Cut, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("cmd-b", Bold, c),
        KeyBinding::new("cmd-i", Italic, c),
        KeyBinding::new("cmd-e", InlineCode, c),
        KeyBinding::new("alt-up", MoveLineUp, c),
        KeyBinding::new("alt-down", MoveLineDown, c),
        KeyBinding::new("cmd-shift-l", SelectLine, c),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, c),
    ]);
}

pub enum EditorEvent {
    Changed,
    /// フォーカスが外れたなど、確定の合図
    Blur,
}

#[derive(Clone)]
pub struct EditorOptions {
    pub gutter: bool,
    pub font_size: f32,
    pub line_height: f32,
    pub pad_x: f32,
    pub pad_y: f32,
    /// 見出しを大きく表示する
    pub rich: bool,
    pub placeholder: SharedString,
    pub mono: bool,
}

impl Default for EditorOptions {
    fn default() -> Self {
        EditorOptions {
            gutter: true,
            font_size: 13.5,
            line_height: 23.0,
            pad_x: 28.0,
            pad_y: 22.0,
            rich: true,
            placeholder: "".into(),
            mono: true,
        }
    }
}

impl EditorOptions {
    /// 入力欄のような小さなエディタ（ノードの指示など）
    pub fn compact(placeholder: &str) -> Self {
        EditorOptions {
            gutter: false,
            font_size: 12.5,
            line_height: 20.0,
            pad_x: 10.0,
            pad_y: 8.0,
            rich: false,
            placeholder: placeholder.to_string().into(),
            mono: false,
        }
    }
}

/// 最後の描画での配置。マウスの位置と文字の位置の変換に使う。
struct Layout {
    bounds: Bounds<Pixels>,
    text_x: Pixels,
    /// 各行の上端（スクロール前の内容の座標）
    tops: Vec<f32>,
    heights: Vec<f32>,
    line_heights: Vec<f32>,
    lines: Vec<WrappedLine>,
    content_height: f32,
}

pub struct Editor {
    pub buffer: Buffer,
    focus: FocusHandle,
    pub opts: EditorOptions,
    scroll_y: f32,
    layout: Option<Layout>,
    highlights: (u64, Vec<Vec<(Range<usize>, Tok)>>),
    selecting: bool,
    autoscroll: bool,
    goal_x: Option<Pixels>,
    /// 行へ飛ぶ要求（目次から）
    pending_line: Option<usize>,
    was_focused: bool,
}

impl EventEmitter<EditorEvent> for Editor {}

impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Editor {
    pub fn new(text: &str, opts: EditorOptions, cx: &mut Context<Self>) -> Editor {
        Editor {
            buffer: Buffer::new(text),
            focus: cx.focus_handle(),
            opts,
            scroll_y: 0.0,
            layout: None,
            highlights: (u64::MAX, Vec::new()),
            selecting: false,
            autoscroll: false,
            goal_x: None,
            pending_line: None,
            was_focused: false,
        }
    }

    pub fn text(&self) -> &str {
        self.buffer.text()
    }

    pub fn set_text(&mut self, text: &str, cx: &mut Context<Self>) {
        if text != self.buffer.text() {
            self.buffer.set_text(text);
            cx.notify();
        }
    }

    /// 元に戻せない差し替え（ファイルを開き直したとき）
    pub fn reset(&mut self, text: &str, cx: &mut Context<Self>) {
        self.buffer = Buffer::new(text);
        self.scroll_y = 0.0;
        cx.notify();
    }

    pub fn go_to_line(&mut self, line: usize, cx: &mut Context<Self>) {
        let line = line.min(self.buffer.line_count().saturating_sub(1));
        let o = self.buffer.line_range(line).start;
        self.buffer.move_to(o);
        self.pending_line = Some(line);
        cx.notify();
    }

    pub fn cursor_line(&self) -> usize {
        self.buffer.line_of(self.buffer.cursor())
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.autoscroll = true;
        self.goal_x = None;
        cx.emit(EditorEvent::Changed);
        cx.notify();
    }

    fn moved(&mut self, cx: &mut Context<Self>) {
        self.autoscroll = true;
        cx.notify();
    }

    fn highlights(&mut self) -> &Vec<Vec<(Range<usize>, Tok)>> {
        if self.highlights.0 != self.buffer.version {
            let lines: Vec<&str> = (0..self.buffer.line_count()).map(|i| self.buffer.line(i)).collect();
            let h = highlight_lines(&lines);
            self.highlights = (self.buffer.version, h);
        }
        &self.highlights.1
    }

    // ---------- 位置の変換 ----------

    fn index_for_point(&self, p: Point<Pixels>) -> usize {
        let Some(l) = &self.layout else { return self.buffer.cursor() };
        let y = f32::from(p.y - l.bounds.top()) + self.scroll_y;
        if l.tops.is_empty() {
            return 0;
        }
        let line = match l.tops.binary_search_by(|t| t.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Less)) {
            Ok(i) => i,
            Err(0) => return 0,
            Err(i) => i - 1,
        };
        let line = line.min(l.lines.len() - 1);
        let local_y = (y - l.tops[line]).clamp(0.0, l.heights[line] - 1.0);
        let local = point(p.x - l.text_x, px(local_y));
        let idx = match l.lines[line].closest_index_for_position(local, px(l.line_heights[line])) {
            Ok(i) | Err(i) => i,
        };
        let r = self.buffer.line_range(line);
        (r.start + idx).min(r.end)
    }

    /// 文字の位置の、内容の座標（スクロール前）での左上。
    fn point_for_index(&self, o: usize) -> Option<(Pixels, f32, f32)> {
        let l = self.layout.as_ref()?;
        let line = self.buffer.line_of(o);
        let wl = l.lines.get(line)?;
        let local = o - self.buffer.line_range(line).start;
        let lh = l.line_heights[line];
        let p = wl.position_for_index(local, px(lh)).unwrap_or(point(px(0.), px(0.)));
        Some((l.text_x + p.x, l.tops[line] + f32::from(p.y), lh))
    }

    fn vertical(&mut self, dir: f32, select: bool, cx: &mut Context<Self>) {
        let c = self.buffer.cursor();
        let Some((x, y, lh)) = self.point_for_index(c) else { return };
        let Some(l) = &self.layout else { return };
        let goal = *self.goal_x.get_or_insert(x);
        let target_y = y + lh / 2.0 + dir * lh;
        let o = if target_y < 0.0 {
            0
        } else if target_y > l.content_height {
            self.buffer.len()
        } else {
            let screen = point(goal, l.bounds.top() + px(target_y - self.scroll_y));
            self.index_for_point(screen)
        };
        if select {
            self.buffer.select_to(o);
        } else {
            self.buffer.move_to(o);
        }
        self.goal_x = Some(goal);
        self.autoscroll = true;
        cx.notify();
    }

    // ---------- 操作 ----------

    fn backspace(&mut self, _: &Backspace, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.backspace();
        self.changed(cx);
    }
    fn delete(&mut self, _: &Delete, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.delete_forward();
        self.changed(cx);
    }
    fn delete_word_left(&mut self, _: &DeleteWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.delete_word_left();
        self.changed(cx);
    }
    fn delete_to_line_start(&mut self, _: &DeleteToLineStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.delete_to_line_start();
        self.changed(cx);
    }
    fn left(&mut self, _: &Left, _: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.buffer;
        let o = if b.sel.is_empty() { b.prev_boundary(b.cursor()) } else { b.sel.start };
        b.move_to(o);
        self.goal_x = None;
        self.moved(cx);
    }
    fn right(&mut self, _: &Right, _: &mut Window, cx: &mut Context<Self>) {
        let b = &mut self.buffer;
        let o = if b.sel.is_empty() { b.next_boundary(b.cursor()) } else { b.sel.end };
        b.move_to(o);
        self.goal_x = None;
        self.moved(cx);
    }
    fn up(&mut self, _: &Up, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1.0, false, cx);
    }
    fn down(&mut self, _: &Down, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1.0, false, cx);
    }
    fn select_left(&mut self, _: &SelectLeft, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.prev_boundary(self.buffer.cursor());
        self.buffer.select_to(o);
        self.goal_x = None;
        self.moved(cx);
    }
    fn select_right(&mut self, _: &SelectRight, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.next_boundary(self.buffer.cursor());
        self.buffer.select_to(o);
        self.goal_x = None;
        self.moved(cx);
    }
    fn select_up(&mut self, _: &SelectUp, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(-1.0, true, cx);
    }
    fn select_down(&mut self, _: &SelectDown, _: &mut Window, cx: &mut Context<Self>) {
        self.vertical(1.0, true, cx);
    }
    fn word_left(&mut self, _: &WordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.word_left(self.buffer.cursor());
        self.buffer.move_to(o);
        self.moved(cx);
    }
    fn word_right(&mut self, _: &WordRight, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.word_right(self.buffer.cursor());
        self.buffer.move_to(o);
        self.moved(cx);
    }
    fn select_word_left(&mut self, _: &SelectWordLeft, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.word_left(self.buffer.cursor());
        self.buffer.select_to(o);
        self.moved(cx);
    }
    fn select_word_right(&mut self, _: &SelectWordRight, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.word_right(self.buffer.cursor());
        self.buffer.select_to(o);
        self.moved(cx);
    }
    fn line_start(&mut self, _: &LineStart, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.smart_home(self.buffer.cursor());
        self.buffer.move_to(o);
        self.moved(cx);
    }
    fn line_end(&mut self, _: &LineEnd, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.line_end(self.buffer.cursor());
        self.buffer.move_to(o);
        self.moved(cx);
    }
    fn select_line_start(&mut self, _: &SelectLineStart, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.smart_home(self.buffer.cursor());
        self.buffer.select_to(o);
        self.moved(cx);
    }
    fn select_line_end(&mut self, _: &SelectLineEnd, _: &mut Window, cx: &mut Context<Self>) {
        let o = self.buffer.line_end(self.buffer.cursor());
        self.buffer.select_to(o);
        self.moved(cx);
    }
    fn doc_start(&mut self, _: &DocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_to(0);
        self.moved(cx);
    }
    fn doc_end(&mut self, _: &DocEnd, _: &mut Window, cx: &mut Context<Self>) {
        let n = self.buffer.len();
        self.buffer.move_to(n);
        self.moved(cx);
    }
    fn select_doc_start(&mut self, _: &SelectDocStart, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_to(0);
        self.moved(cx);
    }
    fn select_doc_end(&mut self, _: &SelectDocEnd, _: &mut Window, cx: &mut Context<Self>) {
        let n = self.buffer.len();
        self.buffer.select_to(n);
        self.moved(cx);
    }
    fn page(&mut self, dir: f32, cx: &mut Context<Self>) {
        let h = self.layout.as_ref().map_or(400.0, |l| f32::from(l.bounds.size.height));
        let lines = (h / self.opts.line_height).floor().max(1.0);
        for _ in 0..lines as usize {
            self.vertical(dir, false, cx);
        }
    }
    fn page_up(&mut self, _: &PageUp, _: &mut Window, cx: &mut Context<Self>) {
        self.page(-1.0, cx);
    }
    fn page_down(&mut self, _: &PageDown, _: &mut Window, cx: &mut Context<Self>) {
        self.page(1.0, cx);
    }
    fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_all();
        cx.notify();
    }
    fn newline(&mut self, _: &Newline, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.newline();
        self.changed(cx);
    }
    fn indent(&mut self, _: &Indent, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.indent();
        self.changed(cx);
    }
    fn outdent(&mut self, _: &Outdent, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.outdent();
        self.changed(cx);
    }
    fn undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.undo() {
            self.changed(cx);
        }
    }
    fn redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.redo() {
            self.changed(cx);
        }
    }
    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        let text = if self.buffer.sel.is_empty() {
            // 選択が無ければ行ごと
            let l = self.buffer.line_of(self.buffer.cursor());
            format!("{}\n", self.buffer.line(l))
        } else {
            self.buffer.selected_text().to_string()
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
    fn cut(&mut self, _: &Cut, _: &mut Window, cx: &mut Context<Self>) {
        if self.buffer.sel.is_empty() {
            self.buffer.select_line();
        }
        cx.write_to_clipboard(ClipboardItem::new_string(self.buffer.selected_text().to_string()));
        self.buffer.insert("");
        self.changed(cx);
    }
    fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|i| i.text()) {
            self.buffer.insert(&text.replace("\r\n", "\n"));
            self.changed(cx);
        }
    }
    fn bold(&mut self, _: &Bold, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.toggle_wrap("**");
        self.changed(cx);
    }
    fn italic(&mut self, _: &Italic, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.toggle_wrap("*");
        self.changed(cx);
    }
    fn inline_code(&mut self, _: &InlineCode, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.toggle_wrap("`");
        self.changed(cx);
    }
    fn move_line_up(&mut self, _: &MoveLineUp, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_lines(false);
        self.changed(cx);
    }
    fn move_line_down(&mut self, _: &MoveLineDown, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.move_lines(true);
        self.changed(cx);
    }
    fn select_line(&mut self, _: &SelectLine, _: &mut Window, cx: &mut Context<Self>) {
        self.buffer.select_line();
        cx.notify();
    }
    fn show_character_palette(&mut self, _: &ShowCharacterPalette, window: &mut Window, _: &mut Context<Self>) {
        window.show_character_palette();
    }

    fn on_mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus);
        let o = self.index_for_point(e.position);
        match e.click_count {
            2 => {
                let r = self.buffer.word_range(o);
                self.buffer.move_to(r.start);
                self.buffer.select_to(r.end);
            }
            n if n >= 3 => {
                self.buffer.move_to(o);
                self.buffer.select_line();
            }
            _ if e.modifiers.shift => self.buffer.select_to(o),
            _ => self.buffer.move_to(o),
        }
        self.selecting = true;
        self.goal_x = None;
        cx.notify();
    }

    fn on_mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting && e.pressed_button == Some(MouseButton::Left) {
            let o = self.index_for_point(e.position);
            self.buffer.select_to(o);
            self.autoscroll = true;
            cx.notify();
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
    }

    fn on_scroll(&mut self, e: &ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(self.opts.line_height));
        self.scroll_y -= f32::from(d.y);
        self.clamp_scroll();
        cx.stop_propagation();
        cx.notify();
    }

    fn clamp_scroll(&mut self) {
        if let Some(l) = &self.layout {
            let max = (l.content_height - f32::from(l.bounds.size.height) * 0.5).max(0.0);
            self.scroll_y = self.scroll_y.clamp(0.0, max);
        } else {
            self.scroll_y = self.scroll_y.max(0.0);
        }
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(&mut self, r: Range<usize>, actual: &mut Option<Range<usize>>, _: &mut Window, _: &mut Context<Self>) -> Option<String> {
        let range = self.buffer.from_utf16(r.start)..self.buffer.from_utf16(r.end);
        actual.replace(self.buffer.to_utf16(range.start)..self.buffer.to_utf16(range.end));
        Some(self.buffer.text()[range].to_string())
    }

    fn selected_text_range(&mut self, _: bool, _: &mut Window, _: &mut Context<Self>) -> Option<UTF16Selection> {
        let s = &self.buffer.sel;
        Some(UTF16Selection { range: self.buffer.to_utf16(s.start)..self.buffer.to_utf16(s.end), reversed: self.buffer.reversed })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.buffer.marked.as_ref().map(|r| self.buffer.to_utf16(r.start)..self.buffer.to_utf16(r.end))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.buffer.marked = None;
    }

    fn replace_text_in_range(&mut self, r: Option<Range<usize>>, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        let range = r
            .map(|r| self.buffer.from_utf16(r.start)..self.buffer.from_utf16(r.end))
            .or(self.buffer.marked.clone())
            .unwrap_or(self.buffer.sel.clone());
        self.buffer.marked = None;
        let kind = if text.chars().count() == 1 { buffer::EditKind::Typing } else { buffer::EditKind::Other };
        self.buffer.replace(range, text, kind);
        self.changed(cx);
    }

    fn replace_and_mark_text_in_range(&mut self, r: Option<Range<usize>>, text: &str, new_sel: Option<Range<usize>>, _: &mut Window, cx: &mut Context<Self>) {
        let range = r
            .map(|r| self.buffer.from_utf16(r.start)..self.buffer.from_utf16(r.end))
            .or(self.buffer.marked.clone())
            .unwrap_or(self.buffer.sel.clone());
        self.buffer.replace(range.clone(), text, buffer::EditKind::Typing);
        self.buffer.marked = (!text.is_empty()).then(|| range.start..range.start + text.len());
        if let Some(s) = new_sel {
            // new_sel は挿入した文字列の中の UTF-16 の位置
            let to8 = |u: usize| text.char_indices().scan(0usize, |n, (i, c)| {
                let r = (*n, i);
                *n += c.len_utf16();
                Some(r)
            }).find(|(n, _)| *n >= u).map_or(text.len(), |(_, i)| i);
            self.buffer.sel = range.start + to8(s.start)..range.start + to8(s.end);
        }
        self.autoscroll = true;
        cx.notify();
    }

    fn bounds_for_range(&mut self, r: Range<usize>, bounds: Bounds<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<Bounds<Pixels>> {
        let start = self.buffer.from_utf16(r.start);
        let end = self.buffer.from_utf16(r.end);
        let (x0, y0, lh) = self.point_for_index(start)?;
        let (x1, _, _) = self.point_for_index(end)?;
        let top = bounds.top() + px(y0 - self.scroll_y);
        Some(Bounds::from_corners(point(bounds.left() + (x0 - self.layout.as_ref()?.bounds.left()), top), point(bounds.left() + (x1 - self.layout.as_ref()?.bounds.left()).max(x0 - self.layout.as_ref()?.bounds.left() + px(2.)), top + px(lh))))
    }

    fn character_index_for_point(&mut self, p: Point<Pixels>, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        let o = self.index_for_point(p);
        Some(self.buffer.to_utf16(o))
    }
}

impl Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus.is_focused(window);
        if self.was_focused && !focused {
            cx.emit(EditorEvent::Blur);
        }
        self.was_focused = focused;
        div()
            .id("editor")
            .key_context("Editor")
            .track_focus(&self.focus)
            .size_full()
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::delete_word_left))
            .on_action(cx.listener(Self::delete_to_line_start))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_up))
            .on_action(cx.listener(Self::select_down))
            .on_action(cx.listener(Self::word_left))
            .on_action(cx.listener(Self::word_right))
            .on_action(cx.listener(Self::select_word_left))
            .on_action(cx.listener(Self::select_word_right))
            .on_action(cx.listener(Self::line_start))
            .on_action(cx.listener(Self::line_end))
            .on_action(cx.listener(Self::select_line_start))
            .on_action(cx.listener(Self::select_line_end))
            .on_action(cx.listener(Self::doc_start))
            .on_action(cx.listener(Self::doc_end))
            .on_action(cx.listener(Self::select_doc_start))
            .on_action(cx.listener(Self::select_doc_end))
            .on_action(cx.listener(Self::page_up))
            .on_action(cx.listener(Self::page_down))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::newline))
            .on_action(cx.listener(Self::indent))
            .on_action(cx.listener(Self::outdent))
            .on_action(cx.listener(Self::undo))
            .on_action(cx.listener(Self::redo))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::bold))
            .on_action(cx.listener(Self::italic))
            .on_action(cx.listener(Self::inline_code))
            .on_action(cx.listener(Self::move_line_up))
            .on_action(cx.listener(Self::move_line_down))
            .on_action(cx.listener(Self::select_line))
            .on_action(cx.listener(Self::show_character_palette))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .child(EditorElement { editor: cx.entity() })
    }
}

struct EditorElement {
    editor: Entity<Editor>,
}

impl IntoElement for EditorElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

struct Prepaint {
    visible: Range<usize>,
    gutter: Vec<(ShapedLine, Point<Pixels>, bool)>,
    selections: Vec<Bounds<Pixels>>,
    marked: Vec<Bounds<Pixels>>,
    cursor: Option<Bounds<Pixels>>,
    current_line: Option<Bounds<Pixels>>,
    placeholder: Option<ShapedLine>,
    scroll: f32,
    lines: Vec<WrappedLine>,
    tops: Vec<f32>,
    line_heights: Vec<f32>,
    text_x: Pixels,
    scrollbar: Option<Bounds<Pixels>>,
}

fn tok_style(t: Tok, rich: bool, base: f32) -> (Hsla, FontWeight, FontStyle, f32) {
    let c = |r: gpui::Rgba| -> Hsla { r.into() };
    match t {
        Tok::Plain => (c(theme::md_plain()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::HeadingMark => (c(theme::md_mark()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::Heading(l) => {
            let size = if rich {
                match l {
                    1 => base * 1.55,
                    2 => base * 1.3,
                    3 => base * 1.12,
                    _ => base,
                }
            } else {
                base
            };
            (c(theme::md_heading()), FontWeight::BOLD, FontStyle::Normal, size)
        }
        Tok::Strong => (c(theme::md_strong()), FontWeight::BOLD, FontStyle::Normal, base),
        Tok::Emphasis => (c(theme::md_emph()), FontWeight::NORMAL, FontStyle::Italic, base),
        Tok::Code => (c(theme::md_code()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::Fence => (c(theme::md_mark()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::CodeBlock => (c(theme::md_codeblock()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::LinkText => (c(theme::md_link()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::LinkUrl => (c(theme::md_url()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::ListMark => (c(theme::md_list()), FontWeight::BOLD, FontStyle::Normal, base),
        Tok::Quote => (c(theme::md_quote()), FontWeight::NORMAL, FontStyle::Italic, base),
        Tok::MetaDelim => (c(theme::md_mark()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::MetaKey => (c(theme::md_meta_key()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::MetaValue => (c(theme::md_meta_value()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::Comment => (c(theme::md_comment()), FontWeight::NORMAL, FontStyle::Italic, base),
        Tok::Import => (c(theme::md_import()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::Rule => (c(theme::md_mark()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::TablePipe => (c(theme::md_mark()), FontWeight::NORMAL, FontStyle::Normal, base),
        Tok::Mermaid => (c(theme::md_mermaid()), FontWeight::NORMAL, FontStyle::Normal, base),
    }
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Prepaint;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = relative(1.).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) -> Prepaint {
        let focused = self.editor.read(cx).focus.is_focused(window);
        let (opts, line_count) = {
            let e = self.editor.read(cx);
            (e.opts.clone(), e.buffer.line_count())
        };
        let family: SharedString = if opts.mono { theme::MONO.into() } else { theme::UI_FONT.into() };
        let base_font = font(family.clone());
        let mono_font = font(theme::MONO);
        let digits = line_count.to_string().len().max(2) as f32;
        let gutter_w = if opts.gutter { digits * 8.0 + 34.0 } else { 0.0 };
        let text_x = bounds.left() + px(gutter_w + opts.pad_x);
        let wrap_w = (f32::from(bounds.size.width) - gutter_w - opts.pad_x * 2.0 - 8.0).max(80.0);

        // 行ごとに色分けして折り返しを計算する。gpui がフレームをまたいで結果を使い回すので軽い
        let (lines, line_heights) = self.editor.update(cx, |e, _| {
            let hl = e.highlights().clone();
            let mut lines = Vec::with_capacity(line_count);
            let mut lhs = Vec::with_capacity(line_count);
            for i in 0..line_count {
                let text = e.buffer.line(i).to_string();
                let spans = hl.get(i).cloned().unwrap_or_default();
                let mut runs: Vec<TextRun> = Vec::new();
                let mut size = opts.font_size;
                let mut covered = 0;
                for (r, t) in &spans {
                    if r.start > covered {
                        runs.push(run(r.start - covered, &base_font, theme::md_plain().into(), FontWeight::NORMAL, FontStyle::Normal));
                    }
                    let (color, weight, style, s) = tok_style(*t, opts.rich, opts.font_size);
                    size = size.max(s);
                    let f = if matches!(t, Tok::Code | Tok::CodeBlock | Tok::Fence | Tok::Mermaid) { &mono_font } else { &base_font };
                    runs.push(run(r.end - r.start, f, color, weight, style));
                    covered = r.end;
                }
                if covered < text.len() {
                    runs.push(run(text.len() - covered, &base_font, theme::md_plain().into(), FontWeight::NORMAL, FontStyle::Normal));
                }
                let lh = if size > opts.font_size { (size * 1.6).round() } else { opts.line_height };
                let shaped = window
                    .text_system()
                    .shape_text(text.into(), px(size), &runs, Some(px(wrap_w)), None)
                    .ok()
                    .and_then(|v| v.into_iter().next())
                    .unwrap_or_default();
                lines.push(shaped);
                lhs.push(lh);
            }
            (lines, lhs)
        });

        let mut tops = Vec::with_capacity(lines.len());
        let mut heights = Vec::with_capacity(lines.len());
        let mut y = opts.pad_y;
        for (i, l) in lines.iter().enumerate() {
            // 見出しの前に少し余白を足す
            let extra = if line_heights[i] > opts.line_height && i > 0 { 6.0 } else { 0.0 };
            y += extra;
            tops.push(y);
            let h = (l.wrap_boundaries().len() + 1) as f32 * line_heights[i];
            heights.push(h);
            y += h;
        }
        let content_height = y + opts.pad_y;

        // スクロールの調整
        let viewport = f32::from(bounds.size.height);
        let scroll = self.editor.update(cx, |e, _| {
            e.layout = Some(Layout { bounds, text_x, tops: tops.clone(), heights: heights.clone(), line_heights: line_heights.clone(), lines: lines.clone(), content_height });
            if let Some(line) = e.pending_line.take()
                && let Some(t) = tops.get(line)
            {
                e.scroll_y = (t - viewport * 0.25).max(0.0);
            } else if e.autoscroll {
                e.autoscroll = false;
                if let Some((_, cy, lh)) = e.point_for_index(e.buffer.cursor()) {
                    let margin = lh * 2.0;
                    if cy - margin < e.scroll_y {
                        e.scroll_y = (cy - margin).max(0.0);
                    } else if cy + lh + margin > e.scroll_y + viewport {
                        e.scroll_y = cy + lh + margin - viewport;
                    }
                }
            }
            e.clamp_scroll();
            e.scroll_y
        });

        let top_y = scroll;
        let bottom_y = scroll + viewport;
        let first = tops.partition_point(|t| *t < top_y).saturating_sub(1);
        let mut last = first;
        while last < lines.len() && tops[last] < bottom_y {
            last += 1;
        }
        let visible = first..last.max(first);

        let e = self.editor.read(cx);
        let b = &e.buffer;
        let to_screen = |y: f32| bounds.top() + px(y - scroll);

        // 行番号
        let mut gutter = Vec::new();
        let cursor_line = b.line_of(b.cursor());
        if opts.gutter {
            for i in visible.clone() {
                let label: SharedString = (i + 1).to_string().into();
                let active = i == cursor_line;
                let color: Hsla = if active { theme::ash().into() } else { theme::alpha(theme::smoke(), 0.7) };
                let shaped = window.text_system().shape_line(label.clone(), px(11.), &[run(label.len(), &mono_font, color, FontWeight::NORMAL, FontStyle::Normal)], None);
                let x = bounds.left() + px(gutter_w - 14.0) - shaped.width;
                let lh = line_heights[i];
                let y = to_screen(tops[i]) + px((lh - 16.0) / 2.0);
                gutter.push((shaped, point(x, y), active));
            }
        }

        // 選択範囲の矩形
        let row_rects = |range: &Range<usize>, out: &mut Vec<Bounds<Pixels>>| {
            if range.is_empty() {
                return;
            }
            let la = b.line_of(range.start);
            let lb = b.line_of(range.end);
            for i in la.max(visible.start)..=lb.min(visible.end.saturating_sub(1)) {
                if i >= lines.len() {
                    break;
                }
                let lr = b.line_range(i);
                let a = range.start.max(lr.start) - lr.start;
                let z = range.end.min(lr.end) - lr.start;
                let lh = line_heights[i];
                let wl = &lines[i];
                let rows = wl.wrap_boundaries().len() + 1;
                for row in 0..rows {
                    let ry = row as f32 * lh;
                    let row_start = match wl.closest_index_for_position(point(px(0.), px(ry + lh / 2.0)), px(lh)) {
                        Ok(v) | Err(v) => v,
                    };
                    let row_end = match wl.closest_index_for_position(point(px(100_000.), px(ry + lh / 2.0)), px(lh)) {
                        Ok(v) | Err(v) => v,
                    };
                    let s = a.max(row_start);
                    let t = z.min(row_end);
                    let continues = range.end > lr.end && row == rows - 1 || (z > row_end && row < rows - 1);
                    if s > t || (s == t && !continues) {
                        continue;
                    }
                    let x0 = wl.position_for_index(s, px(lh)).map_or(px(0.), |p| p.x);
                    let x1 = if continues && t == row_end {
                        wl.position_for_index(t, px(lh)).map_or(px(0.), |p| p.x) + px(7.)
                    } else {
                        wl.position_for_index(t, px(lh)).map_or(px(0.), |p| p.x)
                    };
                    let y = to_screen(tops[i] + ry);
                    out.push(Bounds::from_corners(point(text_x + x0, y), point(text_x + x1.max(x0 + px(2.)), y + px(lh))));
                }
            }
        };
        let mut selections = Vec::new();
        row_rects(&b.sel, &mut selections);
        let mut marked = Vec::new();
        if let Some(m) = &b.marked {
            row_rects(m, &mut marked);
        }

        let mut cursor = None;
        let mut current_line = None;
        if let Some((x, y, lh)) = e.point_for_index(b.cursor()) {
            if focused && b.sel.is_empty() {
                cursor = Some(Bounds::new(point(x - px(0.5), to_screen(y) + px(2.)), size(px(2.), px(lh - 4.))));
            }
            if focused && b.sel.is_empty() && cursor_line < tops.len() {
                let ly = to_screen(tops[cursor_line]);
                current_line = Some(Bounds::new(point(bounds.left(), ly), size(bounds.size.width, px(heights[cursor_line]))));
            }
        }

        let placeholder = (b.len() == 0 && !opts.placeholder.is_empty()).then(|| {
            let p = opts.placeholder.clone();
            window.text_system().shape_line(p.clone(), px(opts.font_size), &[run(p.len(), &base_font, theme::smoke().into(), FontWeight::NORMAL, FontStyle::Normal)], None)
        });

        let scrollbar = (content_height > viewport + 1.0).then(|| {
            let h = (viewport / content_height * viewport).max(28.0);
            let y = scroll / (content_height - viewport).max(1.0) * (viewport - h);
            Bounds::new(point(bounds.right() - px(6.), bounds.top() + px(y.min(viewport - h))), size(px(3.), px(h)))
        });

        Prepaint { visible, gutter, selections, marked, cursor, current_line, placeholder, scroll, lines, tops, line_heights, text_x, scrollbar }
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), p: &mut Prepaint, window: &mut Window, cx: &mut App) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);
        window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
            if let Some(b) = p.current_line {
                window.paint_quad(fill(b, theme::alpha(theme::bone(), 0.025)));
            }
            for s in &p.selections {
                window.paint_quad(fill(*s, theme::alpha(theme::signal(), 0.16)).corner_radii(px(3.)));
            }
            for m in &p.marked {
                window.paint_quad(fill(Bounds::new(point(m.left(), m.bottom() - px(2.)), size(m.size.width, px(1.5))), theme::signal()));
            }
            for i in p.visible.clone() {
                let Some(line) = p.lines.get(i) else { continue };
                let origin = point(p.text_x, bounds.top() + px(p.tops[i] - p.scroll));
                let _ = line.paint(origin, px(p.line_heights[i]), TextAlign::Left, None, window, cx);
            }
            for (shaped, at, _) in &p.gutter {
                let _ = shaped.paint(*at, px(16.), window, cx);
            }
            if let Some(ph) = &p.placeholder {
                let lh = p.line_heights.first().copied().unwrap_or(20.0);
                let _ = ph.paint(point(p.text_x, bounds.top() + px(p.tops.first().copied().unwrap_or(0.0) - p.scroll)), px(lh), window, cx);
            }
            if let Some(c) = p.cursor {
                window.paint_quad(fill(Bounds::new(point(c.left() - px(2.), c.top()), size(px(6.), c.size.height)), theme::alpha(theme::signal(), 0.12)));
                window.paint_quad(fill(c, theme::signal()));
            }
            if let Some(sb) = p.scrollbar {
                window.paint_quad(fill(sb, theme::alpha(theme::bone(), 0.12)).corner_radii(px(2.)));
            }
        });
    }
}

fn run(len: usize, f: &Font, color: Hsla, weight: FontWeight, style: FontStyle) -> TextRun {
    let mut font = f.clone();
    font.weight = weight;
    font.style = style;
    TextRun { len, font, color, background_color: None, underline: None::<UnderlineStyle>, strikethrough: None }
}
