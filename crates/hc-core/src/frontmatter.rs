//! YAML フロントマターのロスレス解析・更新ユーティリティ。

use std::collections::BTreeMap;

/// パース済みフロントマターと本文。
#[derive(Debug, Clone, Default)]
pub struct ParsedDoc {
    pub raw_frontmatter: Option<String>,
    pub fields: BTreeMap<String, serde_yaml::Value>,
    pub body: String,
}

impl ParsedDoc {
    pub fn get_str(&self, key: &str) -> Option<String> {
        self.fields.get(key).and_then(|v| match v {
            serde_yaml::Value::String(s) => Some(s.clone()),
            serde_yaml::Value::Number(n) => Some(n.to_string()),
            serde_yaml::Value::Bool(b) => Some(b.to_string()),
            _ => None,
        })
    }

    pub fn get_string_list(&self, key: &str) -> Vec<String> {
        match self.fields.get(key) {
            Some(serde_yaml::Value::Sequence(seq)) => seq
                .iter()
                .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                .filter(|s| !s.is_empty())
                .collect(),
            Some(serde_yaml::Value::String(s)) => split_comma_respecting_braces(s),
            _ => Vec::new(),
        }
    }
}

/// `{ts,tsx}` のようなブレース内のカンマを壊さずにカンマ区切りリストを分割する。
fn split_comma_respecting_braces(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    for ch in input.chars() {
        match ch {
            '{' => {
                depth += 1;
                cur.push(ch);
            }
            '}' => {
                depth = depth.saturating_sub(1);
                cur.push(ch);
            }
            ',' if depth == 0 => {
                let trimmed = cur.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_string());
                }
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let trimmed = cur.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    out
}

/// Markdown 文字列から YAML フロントマターと本文を分離して解析する。
pub fn parse_frontmatter(input: &str) -> ParsedDoc {
    let normalized = input.replace("\r\n", "\n");
    if !normalized.starts_with("---\n") {
        return ParsedDoc {
            raw_frontmatter: None,
            fields: BTreeMap::new(),
            body: normalized,
        };
    }

    let rest = &normalized[4..];
    if let Some(end_idx) = find_closing_fence(rest) {
        let fm_raw = &rest[..end_idx];
        let after = &rest[end_idx..];
        let body = after
            .strip_prefix("\n---\n")
            .or_else(|| after.strip_prefix("\n---"))
            .or_else(|| after.strip_prefix("---\n"))
            .or_else(|| after.strip_prefix("---"))
            .unwrap_or("")
            .trim_start_matches('\n')
            .to_string();

        let fields = parse_yaml_map(fm_raw);
        ParsedDoc {
            raw_frontmatter: Some(fm_raw.to_string()),
            fields,
            body,
        }
    } else {
        ParsedDoc {
            raw_frontmatter: None,
            fields: BTreeMap::new(),
            body: normalized,
        }
    }
}

fn find_closing_fence(rest: &str) -> Option<usize> {
    if rest.starts_with("---\n") || rest == "---" {
        return Some(0);
    }
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches('\n').trim_end_matches('\r');
        if trimmed == "---" {
            return Some(offset.saturating_sub(1));
        }
        offset += line.len();
    }
    None
}

fn parse_yaml_map(fm_raw: &str) -> BTreeMap<String, serde_yaml::Value> {
    if let Ok(serde_yaml::Value::Mapping(map)) = serde_yaml::from_str::<serde_yaml::Value>(fm_raw) {
        let mut out = BTreeMap::new();
        for (k, v) in map {
            if let Some(key) = k.as_str() {
                out.insert(key.to_string(), v);
            }
        }
        return out;
    }

    // YAML 構文が一部厳密でない（コロンを含む説明文など）場合のフォールバック行パーサ
    let mut out = BTreeMap::new();
    for line in fm_raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim();
            let val = v.trim().trim_matches('"').trim_matches('\'');
            if !key.is_empty() {
                out.insert(
                    key.to_string(),
                    serde_yaml::Value::String(val.to_string()),
                );
            }
        }
    }
    out
}

/// フロントマターと本文を結合して Markdown 文字列へ直列化する。
pub fn render_frontmatter(fields: &BTreeMap<String, serde_yaml::Value>, body: &str) -> String {
    if fields.is_empty() {
        return body.to_string();
    }
    let mut mapping = serde_yaml::Mapping::new();
    for (k, v) in fields {
        mapping.insert(serde_yaml::Value::String(k.clone()), v.clone());
    }
    let yaml = serde_yaml::to_string(&serde_yaml::Value::Mapping(mapping)).unwrap_or_default();
    let yaml_clean = yaml.trim_start_matches("---\n").trim_end();
    format!("---\n{yaml_clean}\n---\n\n{}", body.trim_start_matches('\n'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_renders_frontmatter() {
        let doc = parse_frontmatter(
            "---\nname: reviewer\ntools: Read, Grep, Glob\n---\n\n# Reviewer\nCheck diffs.\n",
        );
        assert_eq!(doc.get_str("name").as_deref(), Some("reviewer"));
        assert_eq!(doc.get_string_list("tools"), vec!["Read", "Grep", "Glob"]);
        assert!(doc.body.starts_with("# Reviewer"));

        let rendered = render_frontmatter(&doc.fields, &doc.body);
        let reparsed = parse_frontmatter(&rendered);
        assert_eq!(reparsed.get_str("name").as_deref(), Some("reviewer"));
        assert_eq!(reparsed.body.trim(), doc.body.trim());
    }

    #[test]
    fn splits_glob_string_list_preserving_braces() {
        let doc = parse_frontmatter(
            "---\napplyTo: \"**/*.{ts,tsx}, src/i18n/**/*.json\"\n---\n\n# Rules\n",
        );
        assert_eq!(
            doc.get_string_list("applyTo"),
            vec!["**/*.{ts,tsx}", "src/i18n/**/*.json"]
        );
    }
}
