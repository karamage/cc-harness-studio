//! 禁則処理をする段落。gpui の折り返しは句読点の前でも改行するので、日本語の文章には自前で行を分ける。
//! 幅は measured layout で受け取るので、可変幅の箱の中でも使える。
use gpui::{
    App, AvailableSpace, Bounds, Element, ElementId, FontWeight, GlobalElementId, Hsla, LayoutId,
    Pixels, SharedString, Size, Style, TextRun, Window, font, point, px, size,
};
use std::cell::RefCell;
use std::rc::Rc;

/// 行頭に置けない文字
fn no_start(c: char) -> bool {
    "、。，．,.)）]］｝}」』】〕〉》〙〗ー・：；:;？！?!ゃゅょっぁぃぅぇぉゎャュョッァィゥェォヮヵヶ々〻゛゜’”%％".contains(c)
}

/// 行末に置けない文字
fn no_end(c: char) -> bool {
    "(（[［{｛「『【〔〈《〘〖‘“".contains(c)
}

fn is_wide(c: char) -> bool {
    !c.is_ascii() && !matches!(c, '\u{00C0}'..='\u{024F}')
}

/// 文字の幅を受け取り、行に分ける。分けた行は先頭と末尾の空白を落とす。
pub fn break_lines(text: &str, width: f32, advance: &dyn Fn(char) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let chars: Vec<char> = para.chars().collect();
        let mut start = 0;
        while start < chars.len() {
            let mut w = 0.0;
            let mut i = start;
            let mut last_break: Option<usize> = None;
            while i < chars.len() {
                let c = chars[i];
                w += advance(c);
                if w > width && i > start {
                    break;
                }
                // i の後ろで改行できるか
                if let Some(&n) = chars.get(i + 1) {
                    let boundary = c == ' ' || n == ' ' || is_wide(c) || is_wide(n);
                    if boundary && !no_start(n) && !no_end(c) {
                        last_break = Some(i + 1);
                    }
                }
                i += 1;
            }
            if i >= chars.len() {
                out.push(chars[start..].iter().collect::<String>().trim().to_string());
                break;
            }
            // 溢れた文字が行頭禁則なら、ぶら下げて前の行に含める
            let end = if no_start(chars[i]) && chars.get(i + 1).is_none_or(|n| !no_start(*n)) {
                i + 1
            } else {
                last_break.filter(|b| *b > start).unwrap_or(i)
            };
            out.push(chars[start..end].iter().collect::<String>().trim().to_string());
            start = end;
            while start < chars.len() && chars[start] == ' ' {
                start += 1;
            }
        }
        if chars.is_empty() {
            out.push(String::new());
        }
    }
    out
}

pub struct JaText {
    text: SharedString,
    size: f32,
    line_height: f32,
    color: Hsla,
    weight: FontWeight,
    family: SharedString,
    lines: Rc<RefCell<Vec<String>>>,
}

pub fn ja(text: impl Into<SharedString>, size: f32, line_height: f32, color: impl Into<Hsla>) -> JaText {
    JaText {
        text: text.into(),
        size,
        line_height,
        color: color.into(),
        weight: FontWeight::NORMAL,
        family: crate::theme::UI_FONT.into(),
        lines: Default::default(),
    }
}

impl JaText {
    pub fn weight(mut self, w: FontWeight) -> Self {
        self.weight = w;
        self
    }
}

impl gpui::IntoElement for JaText {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for JaText {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, window: &mut Window, _: &mut App) -> (LayoutId, ()) {
        let text = self.text.clone();
        let (sz, lh) = (self.size, self.line_height);
        let mut f = font(self.family.clone());
        f.weight = self.weight;
        let lines = self.lines.clone();
        let mut style = Style::default();
        style.size.width = gpui::relative(1.).into();
        style.min_size.width = px(0.).into();
        style.flex_shrink = 1.0;
        let id = window.request_measured_layout(style, move |known: Size<Option<Pixels>>, avail: Size<AvailableSpace>, window, _| {
            let system = window.text_system().clone();
            let font_id = system.resolve_font(&f);
            let advance = |c: char| system.advance(font_id, px(sz), c).map_or(sz, |a| f32::from(a.width));
            // 幅が決まらない問い合わせには小さな幅を返し、親の flex に縮めさせる
            let width = known.width.map(f32::from).unwrap_or(match avail.width {
                AvailableSpace::Definite(w) => f32::from(w),
                AvailableSpace::MinContent => sz * 6.0,
                AvailableSpace::MaxContent => text.lines().map(|l| l.chars().map(&advance).sum::<f32>()).fold(0.0, f32::max).min(sz * 40.0),
            });
            let broken = break_lines(&text, width.max(sz * 2.0), &advance);
            let n = broken.len();
            *lines.borrow_mut() = broken;
            size(px(width), px(n as f32 * lh))
        });
        (id, ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut Window, _: &mut App) {}

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&gpui::InspectorElementId>, bounds: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        let mut f = font(self.family.clone());
        f.weight = self.weight;
        // 寸法を探る段階の幅で分けた行が残っていることがあるので、実際の幅で分け直す
        let system = window.text_system().clone();
        let font_id = system.resolve_font(&f);
        let sz = self.size;
        let advance = |c: char| system.advance(font_id, px(sz), c).map_or(sz, |a| f32::from(a.width));
        let lines = break_lines(&self.text, f32::from(bounds.size.width).max(sz * 2.0), &advance);
        for (i, line) in lines.iter().enumerate() {
            if line.is_empty() {
                continue;
            }
            let s: SharedString = line.clone().into();
            let run = TextRun { len: s.len(), font: f.clone(), color: self.color, background_color: None, underline: None, strikethrough: None };
            let shaped = window.text_system().shape_line(s, px(self.size), &[run], None);
            let _ = shaped.paint(point(bounds.left(), bounds.top() + px(i as f32 * self.line_height)), px(self.line_height), window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_punctuation_off_line_starts() {
        let adv = |c: char| if c.is_ascii() { 0.5 } else { 1.0 };
        let lines = break_lines("あいうえお。かきくけこ", 5.0, &adv);
        assert_eq!(lines[0], "あいうえお。");
        assert!(lines.iter().all(|l| !l.starts_with('。') && !l.starts_with('、')));
        let lines = break_lines("あいう「かぎ」です", 4.0, &adv);
        assert!(lines.iter().all(|l| !l.ends_with('「')));
        // 英単語の途中では切らない
        let lines = break_lines("hello world", 3.0, &adv);
        assert_eq!(lines, vec!["hello", "world"]);
        assert_eq!(break_lines("a\n\nb", 10.0, &adv), vec!["a", "", "b"]);
    }
}
