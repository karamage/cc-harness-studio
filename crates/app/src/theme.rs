//! デザイントークン。色、書体、時間の値はここだけに書く。
//!
//! 夜の墨（ink）の上に、骨の白（bone）の文字と、ただ 1 色の信号色（signal）。
//! ハーネスの要素の種類ごとに、彩度と明るさを揃えた色を割り当て、糸の色にする。
#![allow(dead_code)]
use gpui::{Hsla, Rgba, rgb};
use hc_core::model::{Axis, Kind, Severity};
use hc_core::workflow::NodeKind;

// 面
pub fn ink() -> Rgba { rgb(0x09090c) }
pub fn ink2() -> Rgba { rgb(0x0e0e13) }
pub fn ink3() -> Rgba { rgb(0x14141b) }
pub fn ink4() -> Rgba { rgb(0x1b1b24) }
pub fn ink5() -> Rgba { rgb(0x23232e) }
pub fn hairline() -> Rgba { rgb(0x1f1f29) }
pub fn hairline_strong() -> Rgba { rgb(0x2f2f3c) }

// 文字
pub fn bone() -> Rgba { rgb(0xede9e0) }
/// ink の上で 4.5:1 以上
pub fn ash() -> Rgba { rgb(0xa3a0ab) }
/// 飾りの文字。読ませたい内容には使わない
pub fn smoke() -> Rgba { rgb(0x6f6c79) }

/// ただ 1 つの強調色。主要な操作、選択、到達した点数に使う
pub fn signal() -> Rgba { rgb(0xd4ff4f) }
pub fn signal_deep() -> Rgba { rgb(0x9cc21c) }
pub fn danger() -> Rgba { rgb(0xff7a6e) }
pub fn warn() -> Rgba { rgb(0xf5c26b) }
pub fn info() -> Rgba { rgb(0x8fb5ff) }

pub fn kind_color(kind: Kind) -> Rgba {
    match kind {
        Kind::Context => rgb(0xf5b971),
        Kind::Agent => rgb(0xb9a3ff),
        Kind::Command => rgb(0x7fd8e8),
        Kind::Skill => rgb(0x8ee6a8),
        Kind::Workflow => rgb(0xff8a65),
        Kind::Hook => rgb(0xf59acb),
        Kind::Mcp => rgb(0x84a9ff),
    }
}

pub fn node_color(kind: NodeKind) -> Rgba {
    match kind {
        NodeKind::Terminal => signal(),
        NodeKind::Step => rgb(0xcfccd8),
        NodeKind::Decision => rgb(0xff8a65),
        NodeKind::Skill => kind_color(Kind::Skill),
        NodeKind::Agent => kind_color(Kind::Agent),
        NodeKind::Context => kind_color(Kind::Context),
        NodeKind::Loop => kind_color(Kind::Command),
        NodeKind::Human => kind_color(Kind::Hook),
    }
}

pub fn severity_color(s: Severity) -> Rgba {
    match s {
        Severity::Error => danger(),
        Severity::Warn => warn(),
        Severity::Info => info(),
    }
}

pub fn axis_color(a: Axis) -> Rgba {
    match a {
        Axis::Context => kind_color(Kind::Context),
        Axis::Skills => kind_color(Kind::Skill),
        Axis::Workflows => kind_color(Kind::Workflow),
        Axis::Feedback => kind_color(Kind::Command),
        Axis::Safety => kind_color(Kind::Agent),
    }
}

/// 点数の色。低いと珊瑚、中くらいは琥珀、高いと信号色
pub fn score_color(score: u32) -> Rgba {
    if score >= 80 {
        signal()
    } else if score >= 60 {
        warn()
    } else {
        danger()
    }
}

pub fn alpha(color: Rgba, a: f32) -> Hsla {
    let mut h: Hsla = color.into();
    h.a = a;
    h
}

pub fn mix(a: Rgba, b: Rgba, t: f32) -> Rgba {
    Rgba { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: a.a + (b.a - a.a) * t }
}

// 書体
pub const UI_FONT: &str = ".SystemUIFont";
pub const MONO: &str = "JetBrains Mono";

// エディタのトークン色
pub fn md_heading() -> Rgba { bone() }
pub fn md_mark() -> Rgba { smoke() }
pub fn md_strong() -> Rgba { rgb(0xfff6e0) }
pub fn md_emph() -> Rgba { rgb(0xe6d3b8) }
pub fn md_code() -> Rgba { rgb(0x9fe3c0) }
pub fn md_codeblock() -> Rgba { rgb(0xb8c4d6) }
pub fn md_link() -> Rgba { rgb(0x9db8ff) }
pub fn md_url() -> Rgba { rgb(0x6b7aa8) }
pub fn md_list() -> Rgba { kind_color(Kind::Context) }
pub fn md_quote() -> Rgba { rgb(0xb3aec0) }
pub fn md_meta_key() -> Rgba { kind_color(Kind::Agent) }
pub fn md_meta_value() -> Rgba { rgb(0xd9d2f5) }
pub fn md_comment() -> Rgba { rgb(0x5d5a68) }
pub fn md_import() -> Rgba { kind_color(Kind::Context) }
pub fn md_mermaid() -> Rgba { rgb(0xffb59c) }
pub fn md_plain() -> Rgba { rgb(0xd6d2cb) }

// 時間
pub const TRANSITION_MS: u64 = 380;
pub const INTRO_MS: u64 = 1600;
