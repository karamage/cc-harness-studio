//! YAML frontmatter の読み取り。スキルやエージェントで使う平らな key: value だけを扱う。
//! 完全な YAML は要らず、依存を増やさないために自前で読む。
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frontmatter {
    pub fields: BTreeMap<String, String>,
    /// frontmatter の後ろの本文が始まるバイト位置
    pub body_start: usize,
    /// frontmatter が終わる行（0 始まり、閉じの `---` の行）
    pub end_line: usize,
    pub present: bool,
}

pub fn parse(text: &str) -> Frontmatter {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next() else { return Frontmatter::default() };
    if first.trim_end() != "---" {
        return Frontmatter::default();
    }
    let mut offset = first.len();
    let mut raw: Vec<&str> = Vec::new();
    let mut closed = false;
    let mut line_no = 0;
    for line in lines {
        line_no += 1;
        offset += line.len();
        if line.trim_end() == "---" {
            closed = true;
            break;
        }
        raw.push(line.trim_end_matches(['\n', '\r']));
    }
    if !closed {
        return Frontmatter::default();
    }
    Frontmatter { fields: parse_fields(&raw), body_start: offset, end_line: line_no, present: true }
}

fn parse_fields(lines: &[&str]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        i += 1;
        if line.starts_with([' ', '\t', '#']) || line.trim().is_empty() {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let key = key.trim().to_string();
        let value = value.trim();
        // 複数行の値（`|`、`>`、または字下げした続きや `- ` の並び）
        let mut continued: Vec<String> = Vec::new();
        while i < lines.len() && (lines[i].starts_with([' ', '\t']) || lines[i].trim().is_empty()) {
            let l = lines[i].trim();
            if !l.is_empty() {
                continued.push(l.trim_start_matches("- ").to_string());
            }
            i += 1;
        }
        let joined = if matches!(value, "|" | ">" | "|-" | ">-" | "") && !continued.is_empty() {
            let sep = if value.starts_with('|') { "\n" } else if value.is_empty() { ", " } else { " " };
            continued.join(sep)
        } else {
            unquote(value)
        };
        out.insert(key, joined);
    }
    out
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    if v.len() >= 2 && ((v.starts_with('"') && v.ends_with('"')) || (v.starts_with('\'') && v.ends_with('\''))) {
        v[1..v.len() - 1].replace("\\\"", "\"").to_string()
    } else {
        v.to_string()
    }
}

/// 値を frontmatter に書くときの形。`:` や `#` を含むなら引用する。
pub fn quote_if_needed(v: &str) -> String {
    let needs = v.contains(": ")
        || v.contains(" #")
        || v.starts_with(['"', '\'', '[', '{', '>', '|', '*', '&', '!', '%', '@', '`', '-'])
        || v.trim() != v;
    if needs { format!("\"{}\"", v.replace('"', "\\\"")) } else { v.to_string() }
}

/// 最初の見出しの文字列。
pub fn first_heading(body: &str) -> Option<String> {
    body.lines().find_map(|l| l.strip_prefix("# ").map(|h| h.trim().to_string()))
}

/// 見出しや空行を飛ばした、最初の段落の 1 行目。
pub fn first_paragraph(body: &str) -> Option<String> {
    let mut in_fence = false;
    for l in body.lines() {
        let t = l.trim();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence || t.is_empty() || t.starts_with('#') || t.starts_with("<!--") || t.starts_with('|') {
            continue;
        }
        let t = t.trim_start_matches(['-', '*', '>', ' ']);
        if !t.is_empty() {
            return Some(t.chars().take(160).collect());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flat_fields_and_body_offset() {
        let t = "---\nname: pr-review\ndescription: \"Use when: reviewing\"\ntools: Read, Grep\n---\n# Title\nbody";
        let f = parse(t);
        assert!(f.present);
        assert_eq!(f.fields["name"], "pr-review");
        assert_eq!(f.fields["description"], "Use when: reviewing");
        assert_eq!(f.fields["tools"], "Read, Grep");
        assert_eq!(&t[f.body_start..], "# Title\nbody");
        assert_eq!(f.end_line, 4);
    }

    #[test]
    fn handles_block_scalars_and_lists() {
        let t = "---\ndescription: |\n  line one\n  line two\ntools:\n  - Read\n  - Bash\n---\n";
        let f = parse(t);
        assert_eq!(f.fields["description"], "line one\nline two");
        assert_eq!(f.fields["tools"], "Read, Bash");
    }

    #[test]
    fn missing_or_unclosed_frontmatter_is_absent() {
        assert!(!parse("# hi").present);
        assert!(!parse("---\nname: x\n").present);
        assert!(!parse("").present);
    }

    #[test]
    fn finds_heading_and_paragraph() {
        let b = "# Title\n\n```\ncode\n```\n- First real line\n";
        assert_eq!(first_heading(b).as_deref(), Some("Title"));
        assert_eq!(first_paragraph(b).as_deref(), Some("First real line"));
        assert_eq!(quote_if_needed("a: b"), "\"a: b\"");
        assert_eq!(quote_if_needed("plain"), "plain");
    }
}
