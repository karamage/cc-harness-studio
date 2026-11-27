//! 提案の差分。行単位で、前後の文脈を少し残して畳む。
use similar::{ChangeTag, TextDiff};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    Same,
    Added,
    Removed,
    /// 畳んだ変更の無い行
    Fold,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiffLine {
    pub kind: LineKind,
    pub text: String,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diff {
    pub lines: Vec<DiffLine>,
    pub added: usize,
    pub removed: usize,
}

pub fn diff(old: &str, new: &str, context: usize) -> Diff {
    let d = TextDiff::from_lines(old, new);
    let mut all: Vec<DiffLine> = Vec::new();
    let (mut added, mut removed) = (0, 0);
    for change in d.iter_all_changes() {
        let kind = match change.tag() {
            ChangeTag::Equal => LineKind::Same,
            ChangeTag::Insert => {
                added += 1;
                LineKind::Added
            }
            ChangeTag::Delete => {
                removed += 1;
                LineKind::Removed
            }
        };
        all.push(DiffLine {
            kind,
            text: change.value().trim_end_matches('\n').to_string(),
            old_no: change.old_index().map(|i| i + 1),
            new_no: change.new_index().map(|i| i + 1),
        });
    }
    // 変更から離れた同じ行を畳む
    let near: Vec<bool> = (0..all.len())
        .map(|i| {
            let lo = i.saturating_sub(context);
            let hi = (i + context + 1).min(all.len());
            all[lo..hi].iter().any(|l| l.kind != LineKind::Same)
        })
        .collect();
    let mut lines = Vec::new();
    let mut folded = 0usize;
    for (i, l) in all.into_iter().enumerate() {
        if near[i] {
            if folded > 0 {
                lines.push(DiffLine { kind: LineKind::Fold, text: format!("{folded} 行"), old_no: None, new_no: None });
                folded = 0;
            }
            lines.push(l);
        } else {
            folded += 1;
        }
    }
    if folded > 0 {
        lines.push(DiffLine { kind: LineKind::Fold, text: format!("{folded} 行"), old_no: None, new_no: None });
    }
    Diff { lines, added, removed }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_folds() {
        let old = (1..=20).map(|i| format!("l{i}\n")).collect::<String>();
        let new = old.replace("l10\n", "ten\n");
        let d = diff(&old, &new, 2);
        assert_eq!((d.added, d.removed), (1, 1));
        assert_eq!(d.lines.first().unwrap().kind, LineKind::Fold);
        assert_eq!(d.lines.last().unwrap().kind, LineKind::Fold);
        assert!(d.lines.iter().any(|l| l.kind == LineKind::Added && l.text == "ten"));
        let d = diff("", "a\nb\n", 3);
        assert_eq!(d.added, 2);
    }
}
