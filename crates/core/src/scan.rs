//! リポジトリを走査して、ハーネスの要素を集める。`.gitignore` に従い、AI を使わない。
use crate::frontmatter;
use crate::model::{Inventory, Item, Kind, Link, LinkKind};
use crate::tokens;
use crate::workflow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::time::Instant;

/// 走査の結果。lint と全体図のために Markdown の本文も持つ。
#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub inventory: Inventory,
    /// ハーネスの Markdown の本文（相対パス → 本文）
    pub texts: HashMap<String, String>,
    /// リポジトリにある全ファイルの相対パス。参照切れの判定に使う
    pub files: HashSet<String>,
}

const MAX_FILE: u64 = 512 * 1024;

/// ファイルの役割を決める。ハーネスでなければ None。
pub fn classify(rel: &str, text: Option<&str>) -> Option<Kind> {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let lower = rel.to_ascii_lowercase();
    if matches!(name, "AGENTS.md" | "CLAUDE.md" | "GEMINI.md" | "CLAUDE.local.md" | ".cursorrules" | ".windsurfrules" | ".clinerules")
        || lower == ".github/copilot-instructions.md"
        || (lower.starts_with(".claude/rules/") && lower.ends_with(".md"))
        || (lower.starts_with(".cursor/rules/") && (lower.ends_with(".mdc") || lower.ends_with(".md")))
    {
        return Some(Kind::Context);
    }
    if name == "SKILL.md" {
        return Some(Kind::Skill);
    }
    if !lower.ends_with(".md") {
        return None;
    }
    let has_meta = text.is_some_and(|t| {
        let f = frontmatter::parse(t);
        f.fields.contains_key("description")
    });
    if lower.starts_with(".claude/agents/") || (lower.contains("/agents/") && has_meta && !lower.contains("docs/")) {
        return Some(Kind::Agent);
    }
    if lower.starts_with(".claude/commands/") || (lower.contains("/commands/") && has_meta && !lower.contains("docs/")) {
        return Some(Kind::Command);
    }
    let in_workflow_dir = lower.starts_with(".harness/")
        || lower.starts_with(".claude/workflows/")
        || lower.starts_with("workflows/")
        || lower.contains("/workflows/")
        || name.to_ascii_lowercase().contains("workflow");
    let declared = text.is_some_and(|t| {
        frontmatter::parse(t).fields.get("type").is_some_and(|v| v == "workflow")
    });
    if (in_workflow_dir || declared) && text.is_some_and(workflow::has_flowchart) {
        return Some(Kind::Workflow);
    }
    None
}

pub fn scan(repo: &Path) -> Scan {
    let started = Instant::now();
    let mut out = Scan::default();
    let walker = ignore::WalkBuilder::new(repo)
        .hidden(false)
        .git_ignore(true)
        .git_global(false)
        .require_git(false)
        .filter_entry(|e| {
            let n = e.file_name().to_string_lossy();
            !matches!(n.as_ref(), ".git" | "node_modules" | "target" | ".next" | "dist" | "build" | ".venv" | "vendor")
        })
        .build();
    let mut markdown = 0usize;
    for entry in walker.flatten() {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(repo) else { continue };
        let rel = rel.to_string_lossy().replace('\\', "/");
        out.files.insert(rel.clone());
        let is_md = rel.ends_with(".md") || rel.ends_with(".mdc") || matches!(rel.rsplit('/').next(), Some(".cursorrules" | ".windsurfrules" | ".clinerules"));
        if rel == ".mcp.json" || rel == ".claude/settings.json" {
            if let Ok(text) = std::fs::read_to_string(entry.path()) {
                collect_json(&rel, &text, &mut out.inventory.items);
            }
            continue;
        }
        if !is_md {
            continue;
        }
        markdown += 1;
        if entry.metadata().map_or(0, |m| m.len()) > MAX_FILE {
            continue;
        }
        let quick = classify(&rel, None);
        // 中身を見ないと決められないもの（agents/ や workflows/ の下など）だけ読む
        let needs_text = quick.is_some()
            || rel.contains("agents/")
            || rel.contains("commands/")
            || rel.contains("workflow")
            || rel.starts_with(".harness/")
            || rel.starts_with(".claude/");
        if !needs_text {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(entry.path()) else { continue };
        let Some(kind) = classify(&rel, Some(&text)) else { continue };
        out.inventory.items.push(make_item(kind, &rel, &text));
        out.texts.insert(rel, text);
    }
    out.inventory.items.sort_by(|a, b| a.kind.cmp(&b.kind).then(depth(&a.path).cmp(&depth(&b.path))).then(a.path.cmp(&b.path)));
    out.inventory.links = links(&out.inventory.items, &out.texts, &out.files);
    out.inventory.markdown_files = markdown;
    out.inventory.scanned_files = out.files.len();
    out.inventory.scan_ms = started.elapsed().as_millis() as u64;
    out
}

fn depth(p: &str) -> usize {
    p.matches('/').count()
}

pub fn make_item(kind: Kind, rel: &str, text: &str) -> Item {
    let fm = frontmatter::parse(text);
    let body = &text[fm.body_start..];
    let file_name = rel.rsplit('/').next().unwrap_or(rel);
    let name = fm.fields.get("name").cloned().unwrap_or_else(|| match kind {
        // SKILL.md はフォルダー名がスキル名
        Kind::Skill => rel.rsplit('/').nth(1).unwrap_or("skill").to_string(),
        Kind::Context => {
            if rel.contains('/') {
                rel.to_string()
            } else {
                file_name.to_string()
            }
        }
        Kind::Workflow => frontmatter::first_heading(body).unwrap_or_else(|| stem(file_name)),
        _ => stem(file_name),
    });
    let description = fm
        .fields
        .get("description")
        .cloned()
        .or_else(|| frontmatter::first_paragraph(body))
        .unwrap_or_default();
    Item {
        kind,
        path: rel.to_string(),
        name,
        description,
        bytes: text.len(),
        lines: text.lines().count(),
        tokens: tokens::estimate(text),
        meta: fm.fields,
        anchor: None,
    }
}

fn stem(file: &str) -> String {
    file.rsplit_once('.').map_or(file, |(s, _)| s).to_string()
}

fn collect_json(rel: &str, text: &str, items: &mut Vec<Item>) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return };
    if rel == ".mcp.json" {
        if let Some(servers) = v["mcpServers"].as_object() {
            for (name, cfg) in servers {
                let cmd = cfg["command"].as_str().or(cfg["url"].as_str()).unwrap_or("").to_string();
                let args = cfg["args"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" ")).unwrap_or_default();
                let snippet = serde_json::to_string_pretty(cfg).unwrap_or_default();
                items.push(Item {
                    kind: Kind::Mcp,
                    path: rel.to_string(),
                    name: name.clone(),
                    description: format!("{cmd} {args}").trim().to_string(),
                    bytes: snippet.len(),
                    lines: snippet.lines().count(),
                    tokens: tokens::estimate(&snippet),
                    meta: BTreeMap::new(),
                    anchor: Some(name.clone()),
                });
            }
        }
        return;
    }
    if let Some(hooks) = v["hooks"].as_object() {
        for (event, entries) in hooks {
            for (i, entry) in entries.as_array().into_iter().flatten().enumerate() {
                let matcher = entry["matcher"].as_str().unwrap_or("*");
                let commands: Vec<String> = entry["hooks"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|h| h["command"].as_str().or(h["prompt"].as_str()).map(String::from))
                    .collect();
                let mut meta = BTreeMap::new();
                meta.insert("event".into(), event.clone());
                meta.insert("matcher".into(), matcher.to_string());
                items.push(Item {
                    kind: Kind::Hook,
                    path: rel.to_string(),
                    name: format!("{event} · {matcher}"),
                    description: commands.join(" ; "),
                    bytes: 0,
                    lines: 0,
                    tokens: 0,
                    meta,
                    anchor: Some(format!("{event}-{i}")),
                });
            }
        }
    }
}

/// 要素の間の参照を集める。
pub fn links(items: &[Item], texts: &HashMap<String, String>, files: &HashSet<String>) -> Vec<Link> {
    let mut out: Vec<Link> = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    let mut push = |from: &str, to: &str, why: LinkKind, out: &mut Vec<Link>| {
        if from != to && seen.insert((from.to_string(), to.to_string())) {
            out.push(Link { from: from.into(), to: to.into(), why });
        }
    };
    let by_path: HashMap<&str, &Item> = items.iter().filter(|i| i.anchor.is_none()).map(|i| (i.path.as_str(), i)).collect();
    // 名前で呼ばれる要素。短すぎる名前は誤検出が多いので除く
    let named: Vec<&Item> = items
        .iter()
        .filter(|i| matches!(i.kind, Kind::Skill | Kind::Agent | Kind::Command | Kind::Workflow) && i.name.chars().count() >= 4)
        .collect();

    for item in items.iter().filter(|i| i.kind.is_markdown()) {
        let Some(text) = texts.get(&item.path) else { continue };
        let dir = item.path.rsplit_once('/').map_or("", |(d, _)| d);
        for target in references(text) {
            let resolved = resolve(dir, &target.path);
            if let Some(t) = resolved.as_ref().and_then(|p| by_path.get(p.as_str())) {
                push(&item.id(), &t.id(), target.kind, &mut out);
            } else if let Some(dir_target) = resolved.as_ref().and_then(|p| by_path.get(format!("{p}/SKILL.md").as_str())) {
                push(&item.id(), &dir_target.id(), target.kind, &mut out);
            }
        }
        if item.kind == Kind::Workflow
            && let Some(loc) = workflow::parse(text)
        {
            for node in &loc.workflow.nodes {
                if let Some(r) = node.reference()
                    && let Some(t) = named.iter().find(|n| n.name == r || n.path.contains(&format!("/{r}/")))
                {
                    push(&item.id(), &t.id(), LinkKind::Calls, &mut out);
                }
            }
        }
        for n in &named {
            if n.path == item.path {
                continue;
            }
            let quoted = format!("`{}`", n.name);
            let slash = format!("/{}", n.name);
            let mentioned = text.contains(&quoted)
                || (n.kind == Kind::Command && contains_word(text, &slash))
                || (n.name.contains('-') && contains_word(text, &n.name));
            if mentioned {
                push(&item.id(), &n.id(), LinkKind::Mention, &mut out);
            }
        }
    }
    // 入れ子の文脈ファイルは、最も近い祖先の文脈ファイルにつなぐ
    let contexts: Vec<&Item> = items.iter().filter(|i| i.kind == Kind::Context).collect();
    for c in &contexts {
        let Some((dir, _)) = c.path.rsplit_once('/') else { continue };
        if dir.starts_with('.') {
            continue;
        }
        let parent = contexts
            .iter()
            .filter(|p| p.path != c.path)
            .filter(|p| {
                let pdir = p.path.rsplit_once('/').map_or("", |(d, _)| d);
                !pdir.starts_with('.') && (pdir.is_empty() || dir.starts_with(&format!("{pdir}/")) || dir == pdir)
            })
            .max_by_key(|p| depth(&p.path));
        if let Some(p) = parent {
            push(&p.id(), &c.id(), LinkKind::Nested, &mut out);
        }
    }
    let _ = files;
    out
}

fn contains_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        let boundary = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '-' || c == '_'));
        boundary(before) && boundary(after)
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    pub path: String,
    pub kind: LinkKind,
    /// 0 始まりの行番号
    pub line: usize,
}

/// 本文から、ほかのファイルへの参照を拾う。`@path` の取り込みと Markdown のリンク。
pub fn references(text: &str) -> Vec<Reference> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for (line_no, line) in text.lines().enumerate() {
        if line.trim_start().starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        // @path（CLAUDE.md の取り込み）。メールアドレスや @user を避けるため、拡張子か / を要る
        for (i, _) in line.match_indices('@') {
            let before = line[..i].chars().next_back();
            if before.is_some_and(|c| c.is_alphanumeric() || c == '`') {
                continue;
            }
            let rest = &line[i + 1..];
            let path: String = rest.chars().take_while(|c| !c.is_whitespace() && !matches!(c, ')' | ']' | ',' | '`' | '"' | '\'')).collect();
            let path = path.trim_end_matches(['.', ':', ';']).to_string();
            if (path.contains('/') || path.ends_with(".md")) && !path.contains("://") && !path.starts_with('/') {
                out.push(Reference { path, kind: LinkKind::Import, line: line_no });
            }
        }
        // [text](path)
        let mut rest = line;
        let mut base = 0;
        while let Some(p) = rest.find("](") {
            let after = &rest[p + 2..];
            if let Some(end) = after.find(')') {
                let target = after[..end].split_whitespace().next().unwrap_or("");
                let target = target.split('#').next().unwrap_or("");
                if !target.is_empty() && !target.contains("://") && !target.starts_with("mailto:") && !target.starts_with('#') {
                    out.push(Reference { path: target.to_string(), kind: LinkKind::Mention, line: line_no });
                }
                base += p + 2 + end;
                rest = &line[base..];
            } else {
                break;
            }
        }
    }
    out
}

/// `dir` からの相対パスをリポジトリからの相対パスにする。`~` や絶対パスは扱わない。
pub fn resolve(dir: &str, target: &str) -> Option<String> {
    if target.starts_with('~') || target.starts_with('/') {
        return None;
    }
    let target = target.trim_start_matches("./");
    let mut parts: Vec<&str> = if dir.is_empty() { Vec::new() } else { dir.split('/').collect() };
    for seg in target.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    let p = parts.join("/");
    (!p.is_empty()).then_some(p.trim_end_matches('/').to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    #[test]
    fn classifies_harness_files() {
        assert_eq!(classify("AGENTS.md", None), Some(Kind::Context));
        assert_eq!(classify("pkg/CLAUDE.md", None), Some(Kind::Context));
        assert_eq!(classify(".github/copilot-instructions.md", None), Some(Kind::Context));
        assert_eq!(classify(".claude/skills/x/SKILL.md", None), Some(Kind::Skill));
        assert_eq!(classify(".claude/agents/rev.md", Some("x")), Some(Kind::Agent));
        assert_eq!(classify(".claude/commands/ship.md", Some("x")), Some(Kind::Command));
        let flow = "```mermaid\nflowchart TD\na-->b\n```";
        assert_eq!(classify(".harness/workflows/w.md", Some(flow)), Some(Kind::Workflow));
        assert_eq!(classify("docs/arch.md", Some(flow)), None);
        assert_eq!(classify("docs/release-workflow.md", Some(flow)), Some(Kind::Workflow));
        assert_eq!(classify("README.md", Some("hi")), None);
        assert_eq!(classify("docs/agents/notes.md", Some("---\ndescription: x\n---")), None);
    }

    #[test]
    fn scans_items_hooks_mcp_and_links() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        write(r, "CLAUDE.md", "# Rules\n@AGENTS.md\nUse `pr-review` skill. Run /ship when done.\n");
        write(r, "AGENTS.md", "# Agents\nSee [docs](docs/guide.md).\n");
        write(r, "pkg/CLAUDE.md", "# Pkg rules\n");
        write(r, ".claude/skills/pr-review/SKILL.md", "---\nname: pr-review\ndescription: Use when reviewing PRs\n---\nbody\n");
        write(r, ".claude/commands/ship.md", "---\ndescription: ship it\n---\nship\n");
        write(r, ".claude/agents/critic.md", "---\nname: critic\ndescription: critic agent\n---\n");
        write(r, ".harness/workflows/loop.md", "# Loop\n```mermaid\nflowchart TD\na[[pr-review]] --> b((critic))\n```\n");
        write(r, ".claude/settings.json", r#"{"hooks":{"PostToolUse":[{"matcher":"Edit","hooks":[{"type":"command","command":"cargo fmt"}]}]}}"#);
        write(r, ".mcp.json", r#"{"mcpServers":{"github":{"command":"gh-mcp","args":["serve"]}}}"#);
        write(r, "README.md", "readme");
        let s = scan(r);
        let inv = &s.inventory;
        assert_eq!(inv.count(Kind::Context), 3);
        assert_eq!(inv.count(Kind::Skill), 1);
        assert_eq!(inv.count(Kind::Command), 1);
        assert_eq!(inv.count(Kind::Agent), 1);
        assert_eq!(inv.count(Kind::Workflow), 1);
        assert_eq!(inv.count(Kind::Hook), 1);
        assert_eq!(inv.count(Kind::Mcp), 1);
        let hook = inv.of_kind(Kind::Hook).next().unwrap();
        assert_eq!(hook.name, "PostToolUse · Edit");
        assert_eq!(hook.description, "cargo fmt");
        let has = |f: &str, t: &str, k: LinkKind| inv.links.iter().any(|l| l.from == f && l.to == t && l.why == k);
        assert!(has("CLAUDE.md", "AGENTS.md", LinkKind::Import));
        assert!(has("CLAUDE.md", ".claude/skills/pr-review/SKILL.md", LinkKind::Mention));
        assert!(has("CLAUDE.md", ".claude/commands/ship.md", LinkKind::Mention));
        assert!(has(".harness/workflows/loop.md", ".claude/skills/pr-review/SKILL.md", LinkKind::Calls));
        assert!(has(".harness/workflows/loop.md", ".claude/agents/critic.md", LinkKind::Calls));
        assert!(inv.links.iter().any(|l| l.to == "pkg/CLAUDE.md" && l.why == LinkKind::Nested));
        assert!(s.files.contains("README.md"));
        assert_eq!(inv.items[0].path, "AGENTS.md");
    }

    #[test]
    fn finds_imports_and_links_but_not_emails_or_urls() {
        let t = "@docs/a.md and mail me@x.com\n[x](./b.md#sec) [y](https://e.com)\n```\n@ignored/in/code.md\n```\n";
        let refs = references(t);
        let paths: Vec<_> = refs.iter().map(|r| r.path.as_str()).collect();
        assert_eq!(paths, vec!["docs/a.md", "./b.md"]);
        assert_eq!(resolve("pkg", "../docs/a.md").as_deref(), Some("docs/a.md"));
        assert_eq!(resolve("", "../x"), None);
        assert_eq!(resolve("", "~/x"), None);
    }
}
