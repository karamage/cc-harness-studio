//! ユニファイド Diff 生成ユーティリティ。

use similar::{ChangeTag, TextDiff};

/// 旧内容と新内容から可読なユニファイド Diff を生成する。
pub fn unified_diff(rel_path: &str, old: Option<&str>, new: &str) -> String {
    let old_text = old.unwrap_or("");
    let diff = TextDiff::from_lines(old_text, new);
    let mut out = String::new();
    let old_header = if old.is_some() {
        format!("a/{rel_path}")
    } else {
        "/dev/null".to_string()
    };
    out.push_str(&format!("--- {old_header}\n+++ b/{rel_path}\n"));

    let mut has_hunks = false;
    for group in diff.grouped_ops(3) {
        has_hunks = true;
        let first = &group[0];
        let last = &group[group.len() - 1];
        let old_start = first.old_range().start + 1;
        let old_len = last.old_range().end - first.old_range().start;
        let new_start = first.new_range().start + 1;
        let new_len = last.new_range().end - first.new_range().start;
        out.push_str(&format!(
            "@@ -{old_start},{old_len} +{new_start},{new_len} @@\n"
        ));
        for op in group {
            for change in diff.iter_changes(&op) {
                let sign = match change.tag() {
                    ChangeTag::Delete => '-',
                    ChangeTag::Insert => '+',
                    ChangeTag::Equal => ' ',
                };
                out.push(sign);
                out.push_str(change.value());
                if !change.value().ends_with('\n') {
                    out.push('\n');
                }
            }
        }
    }
    if !has_hunks {
        out.push_str(crate::i18n::tr("@@ 変更なし @@\n", "@@ No changes @@\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_unified_diff() {
        let d = unified_diff("AGENTS.md", Some("line1\nline2\n"), "line1\nline2-edited\n");
        assert!(d.contains("--- a/AGENTS.md"));
        assert!(d.contains("-line2"));
        assert!(d.contains("+line2-edited"));
    }
}
