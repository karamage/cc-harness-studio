//! `CLAUDE.md` を `@AGENTS.md` 参照へ統合するときに、CLAUDE.md だけにある記述を取り出す。

use std::collections::HashSet;

/// Markdown を、残すか取り除くかを決める単位に分けたもの。
struct Block<'a> {
    /// 見出しなら 1〜6、それ以外は `None`
    heading: Option<usize>,
    lines: Vec<&'a str>,
    /// 直前に空行があったか
    blank_before: bool,
}

impl Block<'_> {
    fn text(&self) -> String {
        let lines: Vec<&str> = self.lines.iter().map(|l| l.trim_end()).collect();
        lines.join("\n")
    }
}

/// 統合後の `CLAUDE.md` を作る。CLAUDE.md だけの記述がなければ、代わりに `empty_note` を添える。
pub fn consolidated_claude_md(agents: &str, claude: &str, empty_note: &str) -> String {
    // front matter はファイルの先頭にないと効かないので、参照より前に残す
    let front_len = claude
        .strip_prefix("---\n")
        .and_then(|rest| rest.find("\n---\n"))
        .map_or(0, |end| end + "---\n".len() + "\n---\n".len());
    let (front, body) = claude.split_at(front_len);
    let own = claude_only_content(agents, body);
    let own = if own.is_empty() { empty_note } else { &own };
    format!("{front}@AGENTS.md\n\n{own}")
}

/// `claude` のうち `agents` にない記述を、元の順序と書式のまま返す（なければ空文字列）。
///
/// 箇条書きは項目ごと、段落・番号付きリスト・表・コードブロックはまとまりごとに比べる。
/// 一部だけが同じまとまりは、手順や文が欠けないように全体を残す。
/// 見出しは、その下に残る記述がある場合だけ残す。
fn claude_only_content(agents: &str, claude: &str) -> String {
    let shared: HashSet<String> = split_blocks(agents)
        .iter()
        .filter(|b| b.heading.is_none())
        .map(Block::text)
        .collect();
    let blocks = split_blocks(claude);
    let mut keep: Vec<bool> = blocks
        .iter()
        .map(|b| {
            let text = b.text();
            b.heading.is_none() && text.trim() != "@AGENTS.md" && !shared.contains(&text)
        })
        .collect();
    // 残る記述から上へたどり、それを含む見出しを残す
    for i in 0..blocks.len() {
        if blocks[i].heading.is_some() || !keep[i] {
            continue;
        }
        let mut level = usize::MAX;
        for j in (0..i).rev() {
            if let Some(h) = blocks[j].heading.filter(|h| *h < level) {
                keep[j] = true;
                level = h;
            }
        }
    }

    let mut out = String::new();
    let mut blank = false;
    for (block, keep) in blocks.iter().zip(keep) {
        blank |= block.blank_before;
        if !keep {
            continue;
        }
        if blank && !out.is_empty() {
            out.push('\n');
        }
        blank = false;
        for line in &block.lines {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

fn split_blocks(text: &str) -> Vec<Block<'_>> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks = Vec::new();
    let mut i = 0;
    let mut blank_before = false;
    while i < lines.len() {
        if lines[i].trim().is_empty() {
            blank_before = true;
            i += 1;
            continue;
        }
        let start = i;
        let heading = heading_level(lines[i]);
        if heading.is_some() {
            i += 1;
        } else if let Some(fence) = fence_marker(lines[i]) {
            i = fence_end(&lines, i, fence);
        } else {
            i = text_block_end(&lines, i);
        }
        blocks.push(Block {
            heading,
            lines: lines[start..i].to_vec(),
            blank_before,
        });
        blank_before = false;
    }
    blocks
}

/// 段落・表・リスト項目の終わり（次のまとまりの先頭）の行番号を返す。
fn text_block_end(lines: &[&str], start: usize) -> usize {
    let bullet = is_bullet(lines[start]);
    let ordered = is_ordered(lines[start]);
    let base = indent(lines[start]);
    let mut i = start + 1;
    while i < lines.len() {
        let line = lines[i];
        if line.trim().is_empty() {
            // リストは、空行を挟んだ続きの段落や次の番号までを 1 つのまとまりにする
            let next = lines[i..].iter().position(|l| !l.trim().is_empty()).map(|n| i + n);
            match next {
                Some(n)
                    if (bullet || ordered) && indent(lines[n]) > base
                        || ordered && is_ordered(lines[n]) =>
                {
                    i = n;
                    continue;
                }
                _ => return i,
            }
        }
        let nested = (bullet || ordered) && indent(line) > base;
        if let Some(fence) = fence_marker(line) {
            if !nested {
                return i;
            }
            i = fence_end(lines, i, fence);
            continue;
        }
        if !nested && (heading_level(line).is_some() || is_bullet(line)) {
            return i;
        }
        i += 1;
    }
    i
}

fn indent(line: &str) -> usize {
    line.chars().take_while(|c| c.is_whitespace()).count()
}

fn heading_level(line: &str) -> Option<usize> {
    let level = line.chars().take_while(|c| *c == '#').count();
    ((1..=6).contains(&level) && line[level..].starts_with([' ', '\t'])).then_some(level)
}

fn is_bullet(line: &str) -> bool {
    line.trim_start().strip_prefix(['-', '*', '+']).is_some_and(|r| r.starts_with([' ', '\t']))
}

fn is_ordered(line: &str) -> bool {
    let t = line.trim_start();
    let rest = t.trim_start_matches(|c: char| c.is_ascii_digit());
    rest.len() < t.len()
        && rest.strip_prefix(['.', ')']).is_some_and(|r| r.starts_with([' ', '\t']))
}

/// コードブロックを開く記号（``` や ~~~）を返す。
fn fence_marker(line: &str) -> Option<&str> {
    let t = line.trim_start();
    let ch = t.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let len = t.chars().take_while(|c| *c == ch).count();
    (len >= 3).then(|| &t[..len])
}

/// 閉じ記号の次の行番号を返す。閉じていなければ文書の末尾まで。
fn fence_end(lines: &[&str], start: usize, fence: &str) -> usize {
    lines[start + 1..]
        .iter()
        .position(|l| {
            let t = l.trim();
            t.starts_with(fence) && t.trim_start_matches(&fence[..1]).is_empty()
        })
        .map_or(lines.len(), |n| start + n + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_order_short_lines_and_code_blocks() {
        let agents = "# Guide\n\n- Common rule one\n- Common rule two\n\n```sh\nmake test\n```\n";
        let claude = "# Guide\n\n- Common rule one\n- No IE\n- Common rule two\n\n\
            ```sh\nmake test\n```\n\n\
            ## Release\n\nZip it first.\n\n1. Build\n2. Ask\n\n   Wait for approval.\n\n3. Ship\n\n\
            ```sh\n# not a heading\n\nmake a\n```\n\n## Common only\n\n- Common rule two\n";
        assert_eq!(
            claude_only_content(agents, claude),
            "# Guide\n\n- No IE\n\n\
            ## Release\n\nZip it first.\n\n1. Build\n2. Ask\n\n   Wait for approval.\n\n3. Ship\n\n\
            ```sh\n# not a heading\n\nmake a\n```\n"
        );
    }

    #[test]
    fn front_matter_stays_at_the_top() {
        assert_eq!(
            consolidated_claude_md("# A\n", "---\nowner: a\n---\n# A\n\n- Own\n", ""),
            "---\nowner: a\n---\n@AGENTS.md\n\n# A\n\n- Own\n"
        );
        assert_eq!(consolidated_claude_md("# A\n", "# A\n", "note\n"), "@AGENTS.md\n\nnote\n");
    }

    #[test]
    fn partly_shared_blocks_are_kept_whole() {
        let agents = "1. Build\n2. Test\n\n- Parent\n  - shared child\n";
        for claude in ["1. Build\n2. Deploy\n", "- Parent\n  - shared child\n  - own child\n"] {
            assert_eq!(claude_only_content(agents, claude), claude);
        }
    }

    #[test]
    fn identical_or_already_imported_content_leaves_nothing() {
        let text = "# A\n\n- One rule\n\n| a | b |\n| - | - |\n";
        assert_eq!(claude_only_content(text, text), "");
        assert_eq!(claude_only_content(text, &format!("@AGENTS.md\n\n{text}")), "");
        assert_eq!(claude_only_content(text, &text.replace('\n', "\r\n")), "");
    }
}
