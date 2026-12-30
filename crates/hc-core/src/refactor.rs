//! ハーネスのリファクタリング（指示の切り出し・移動・名前の変更と、それに伴う参照の更新）。
//!
//! どの操作も `TransactionPlan` を返すだけで、ファイルには書き込まない。
//! 意味を決められない参照は推測で書き換えず、`notes` で利用者に知らせる。

use crate::behavior::always_on_tokens;
use crate::files::{FileWrite, HarnessRole, build_file_ops_plan, classify, list_files, skill_bundle_dir};
use crate::frontmatter::parse_frontmatter;
use crate::harness_test::{Expect, Given, Outcome, TestCase, build_report, free_test_path, hook_reference};
use crate::i18n::{current_locale, tr};
use crate::ir::{HarnessGraph, HookStage, SoftRule, SoftRuleKind, TransactionPlan};
use crate::rules::{compile_soft_rule_to_guardrail, edit_pattern_matches, enforcing_hook, slugify_pattern};
use crate::sandbox::{build_transaction_plan, is_allowed_path};
use crate::scan::{at_import_re, join_rel, logical_scope_dir, repo_walker, scan_repository};
use crate::simulator::glob_matches;
use anyhow::{Context, Result, bail};
use regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::fs;
use std::ops::Range;
use std::path::Path;
use std::sync::OnceLock;

/// Skill の一覧に出る説明の上限（これを超えた分は Claude Code が切り捨てる）。
const MAX_DESCRIPTION: usize = 1536;
const MAX_NAME: usize = 64;
/// 参照を調べるファイルの上限サイズ。
const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// 手で直す場所を 1 件ずつ示す上限。
const MAX_LISTED: usize = 8;

/// 操作の対象。行番号は 1 始まりで、両端を含む。
#[derive(Debug, Clone, Deserialize)]
pub struct Target {
    pub path: String,
    /// 画面に出ている内容。ディスクと違えば、行がずれるので案を作らない
    pub content: String,
    pub from_line: usize,
    pub to_line: usize,
    /// 範囲を選ばず、カーソルを置いただけ
    #[serde(default)]
    pub cursor: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentAccess {
    Read,
    Run,
    All,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    ExtractSkill { name: String, description: String },
    ExtractAgent { name: String, description: String, access: AgentAccess },
    MoveToRule { name: String, paths: Vec<String> },
    RenameSkill { name: String },
    /// `line` のルールを Hook か permissions で強制する
    AddGuard { line: usize },
    /// `line` のルールを守る Hook の回帰テストを作る
    AddTests { line: usize },
}

#[derive(Debug, Serialize)]
pub struct Refactoring {
    pub plan: TransactionPlan,
    /// どの作業でも常に読み込む推定トークン数
    pub before_tokens: usize,
    pub after_tokens: usize,
    /// 自動では直せない場所など、適用する前に知っておくこと
    pub notes: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Extractable {
    pub from_line: usize,
    pub to_line: usize,
    pub title: String,
    /// 見出しから作った名前の案。日本語の見出しなど、作れなければ空
    pub name: String,
    pub description: String,
    /// 対象パスの案
    pub paths: Vec<String>,
    /// パス別ルールへ移せるか（指示書とルールだけ）
    pub to_rule: bool,
}

#[derive(Debug, Serialize)]
pub struct RuleOption {
    pub line: usize,
    pub text: String,
    pub kind: SoftRuleKind,
    pub enforced_by: Option<String>,
    pub can_guard: bool,
    pub can_test: bool,
    /// CI で実行するコマンド
    pub ci_command: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Options {
    pub extract: Option<Extractable>,
    pub rules: Vec<RuleOption>,
    /// 名前を変えられる Skill
    pub skill: Option<String>,
}

/// 選んだ場所でできる操作を調べる。
pub fn options(repo_root: &Path, target: &Target) -> Result<Options> {
    ensure_saved(repo_root, target)?;
    let doc = Doc::new(&target.content);
    let role = classify(&target.path);
    let graph = scan_repository(repo_root)?;
    let extract = can_extract(&target.path)
        .then(|| doc.resolve(target))
        .flatten()
        .map(|r| describe(repo_root, target, &doc, r, role));
    let rules = graph
        .soft_rules
        .iter()
        .filter(|r| r.source_path == target.path && (target.from_line..=target.to_line).contains(&r.line_number))
        .map(|r| {
            let edit = r.kind == SoftRuleKind::ForbidEditPath;
            RuleOption {
                line: r.line_number,
                text: r.text.clone(),
                kind: r.kind,
                enforced_by: r.enforced_by.clone(),
                can_guard: !r.enforced && r.kind != SoftRuleKind::Convention,
                can_test: edit && enforcing_hook(r, &graph.hooks).is_some(),
                ci_command: r.target_pattern.clone().filter(|_| r.kind == SoftRuleKind::RequireCommandBeforeStop),
            }
        })
        .collect();
    let skill = skill_of(repo_root, &target.path).map(|dir| base_name(&dir).to_string());
    Ok(Options { extract, rules, skill })
}

/// 操作の変更案を作る。
pub fn refactor(repo_root: &Path, target: &Target, action: &Action) -> Result<Refactoring> {
    let root = &repo_root.canonicalize()?;
    ensure_saved(root, target)?;
    let (mut plan, notes) = match action {
        Action::ExtractSkill { name, description } => {
            let description = check_description(description)?;
            extract(root, target, name, Destination::Skill { description })?
        }
        Action::ExtractAgent { name, description, access } => {
            let description = check_description(description)?;
            extract(root, target, name, Destination::Agent { description, access: *access })?
        }
        Action::MoveToRule { name, paths } => {
            let paths: Vec<String> = paths.iter().map(|p| p.trim().to_string()).filter(|p| !p.is_empty()).collect();
            if paths.is_empty() || paths.iter().any(|p| p.contains(['\n', '\r'])) {
                bail!("{}", tr("対象のパスを指定してください", "Enter at least one path"));
            }
            extract(root, target, name, Destination::Rule { paths })?
        }
        Action::RenameSkill { name } => rename_skill(root, &target.path, name)?,
        Action::AddGuard { line } => add_guard(root, &target.path, *line)?,
        Action::AddTests { line } => {
            let graph = scan_repository(root)?;
            let rule = rule_at(&graph, &target.path, *line)?;
            let Some(hook) = enforcing_hook(rule, &graph.hooks) else {
                bail!("{}", tr("このルールを守る Hook がありません", "No hook enforces this rule"));
            };
            let Some(write) = guard_tests(root, rule, &hook_reference(root, &hook.command))? else {
                bail!("{}", tr("同じ操作のテストがすでにあります", "Tests for these actions already exist"));
            };
            let title = tr("回帰テストを作る", "Create regression tests");
            (build_transaction_plan(root, title, "", vec![write])?, Vec::new())
        }
    };
    let (before_tokens, after_tokens) = always_on_tokens(root, &plan)?;
    if before_tokens != after_tokens {
        let diff = after_tokens as i64 - before_tokens as i64;
        let label = tr("常に読み込む推定トークン数", "Estimated always-on tokens");
        plan.description = format!("{label}: {before_tokens} → {after_tokens} ({diff:+})");
    }
    Ok(Refactoring { plan, before_tokens, after_tokens, notes })
}

fn ensure_saved(repo_root: &Path, target: &Target) -> Result<()> {
    if !is_allowed_path(&target.path) {
        bail!("{}: {}", target.path, tr("このファイルは変更できません", "This file cannot be changed"));
    }
    let full = repo_root.join(&target.path);
    if fs::symlink_metadata(&full).is_ok_and(|m| m.file_type().is_symlink()) {
        bail!("{}: {}", target.path, tr("リンク先のファイルを開いてください", "Open the linked file instead"));
    }
    let disk = fs::read_to_string(&full).with_context(|| target.path.clone())?;
    if disk != target.content {
        bail!(
            "{}: {}",
            target.path,
            tr(
                "未保存の変更があります。先に適用するか破棄してください",
                "There are unsaved changes. Apply or discard them first"
            )
        );
    }
    Ok(())
}

// ── 文書の構造 ──

/// 行ごとに分けた Markdown。行は改行を含む。
struct Doc<'a> {
    lines: Vec<&'a str>,
    /// コードブロックの中の行なら、何番目のブロックか
    fence: Vec<Option<usize>>,
    /// front matter の次の行
    body: usize,
}

impl<'a> Doc<'a> {
    fn new(text: &'a str) -> Self {
        let mut lines = text.split_inclusive('\n').map(str::trim_end);
        let body = if lines.next() == Some("---") { lines.position(|l| l == "---").map_or(0, |i| i + 2) } else { 0 };
        Self::with_body(text, body)
    }

    fn with_body(text: &'a str, body: usize) -> Self {
        let lines: Vec<&str> = text.split_inclusive('\n').collect();
        let mut fence = vec![None; lines.len()];
        let mut open: Option<(char, usize)> = None;
        let mut count = 0;
        for i in body..lines.len() {
            let t = lines[i].trim();
            let mark = t.chars().next().filter(|c| matches!(c, '`' | '~'));
            let run = mark.map_or(0, |m| t.chars().take_while(|c| *c == m).count());
            match open {
                Some((m, n)) => {
                    fence[i] = Some(count);
                    if mark == Some(m) && run >= n && t.chars().all(|c| c == m) {
                        open = None;
                    }
                }
                None if run >= 3 => {
                    count += 1;
                    fence[i] = Some(count);
                    open = mark.map(|m| (m, run));
                }
                None => {}
            }
        }
        Self { lines, fence, body }
    }

    fn blank(&self, i: usize) -> bool {
        self.fence[i].is_none() && self.lines[i].trim().is_empty()
    }

    fn heading(&self, i: usize) -> Option<(usize, &'a str)> {
        if self.fence[i].is_some() || i < self.body {
            return None;
        }
        let line = self.lines[i].trim_end();
        let level = line.bytes().take_while(|b| *b == b'#').count();
        let text = line[level..].strip_prefix([' ', '\t'])?.trim().trim_end_matches('#').trim_end();
        ((1..=6).contains(&level) && !text.is_empty()).then_some((level, text))
    }

    fn headings(&self, range: Range<usize>) -> Vec<&'a str> {
        range.filter_map(|i| self.heading(i)).map(|(_, t)| t).collect()
    }

    /// 切り出す行の範囲。選択なら、途中で切れたコードブロックと箇条書きを補う。
    /// カーソルだけなら、いまの節（`##` 以下）か、つながった段落を選ぶ。
    fn resolve(&self, t: &Target) -> Option<Range<usize>> {
        let n = self.lines.len();
        let (mut start, mut end) = if t.cursor {
            let at = t.from_line.checked_sub(1).filter(|i| (self.body..n).contains(i))?;
            let head = (self.body..=at).rev().find_map(|i| self.heading(i).map(|(level, _)| (i, level)));
            match head {
                Some((i, level)) if level > 1 => {
                    let next = (i + 1..n).find(|&k| self.heading(k).is_some_and(|(l, _)| l <= level));
                    (i, next.unwrap_or(n))
                }
                _ if self.blank(at) || self.heading(at).is_some() => return None,
                _ => {
                    let edge = |i: &usize| self.blank(*i) || self.heading(*i).is_some();
                    let start = (self.body..at).rev().find(edge).map_or(self.body, |i| i + 1);
                    (start, (at..n).find(edge).unwrap_or(n))
                }
            }
        } else {
            (t.from_line.saturating_sub(1).max(self.body), t.to_line.min(n))
        };
        while start < end && self.blank(start) {
            start += 1;
        }
        while start < end && self.blank(end - 1) {
            end -= 1;
        }
        if start >= end {
            return None;
        }
        while start > 0 && self.fence[start].is_some() && self.fence[start] == self.fence[start - 1] {
            start -= 1;
        }
        let deeper = |i: usize| !self.blank(i) && indent(self.lines[i]) > indent(self.lines[start]);
        while end < n && (deeper(end) || (self.fence[end].is_some() && self.fence[end] == self.fence[end - 1])) {
            end += 1;
        }
        Some(start..end)
    }
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches([' ', '\t']).len()
}

fn list_marker(line: &str) -> Option<&str> {
    static RE: OnceLock<Regex> = OnceLock::new();
    let re = RE.get_or_init(|| Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s+").unwrap());
    re.find(line).map(|m| m.as_str())
}

fn is_japanese(text: &str) -> bool {
    text.chars().any(|c| matches!(c, 'ぁ'..='ヿ' | '一'..='鿿'))
}

fn base_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// `from_dir` から見た `to` の相対パス。
fn relative(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let to: Vec<&str> = to.split('/').collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count().min(to.len() - 1);
    let mut out = vec![".."; from.len() - common];
    out.extend(&to[common..]);
    out.join("/")
}

/// GitHub が見出しに付けるアンカー。
fn anchor(heading: &str) -> String {
    heading
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .map(|c| if c == ' ' { '-' } else { c })
        .collect()
}

// ── リンク ──

#[derive(Clone, Copy, PartialEq)]
enum LinkKind {
    /// `[label](target)` と `[label]: target`
    Markdown,
    /// `@path`
    Import,
}

/// コードを除いた本文のリンク先を置き換える。`f` は、変えないなら `None` を返す。
/// `Import` には `@` を除いたパスを渡し、返した文字列で `@` ごと置き換える。
fn map_links(text: &str, mut f: impl FnMut(usize, LinkKind, &str) -> Option<String>) -> String {
    static LINK: OnceLock<Regex> = OnceLock::new();
    let link = LINK.get_or_init(|| Regex::new(r"(?:\]\(\s*<?|^\s{0,3}\[[^\]]+\]:\s*<?)([^)\s<>]+)").unwrap());
    static CODE: OnceLock<Regex> = OnceLock::new();
    let code = CODE.get_or_init(|| Regex::new(r"`+[^`\n]+`+").unwrap());
    let doc = Doc::new(text);
    let mut out = String::with_capacity(text.len());
    for (i, line) in doc.lines.iter().enumerate() {
        if doc.fence[i].is_some() || i < doc.body {
            out.push_str(line);
            continue;
        }
        let spans: Vec<Range<usize>> = code.find_iter(line).map(|m| m.range()).collect();
        let mut edits: Vec<(Range<usize>, String)> = Vec::new();
        for (re, kind) in [(link, LinkKind::Markdown), (at_import_re(), LinkKind::Import)] {
            for c in re.captures_iter(line) {
                let m = c.get(1).unwrap();
                if spans.iter().any(|s| s.contains(&m.start())) {
                    continue;
                }
                let start = if kind == LinkKind::Import { m.start() - 1 } else { m.start() };
                if let Some(new) = f(i + 1, kind, m.as_str()) {
                    edits.push((start..m.end(), new));
                }
            }
        }
        edits.sort_by_key(|(r, _)| r.start);
        let mut at = 0;
        for (r, new) in edits {
            if r.start >= at {
                out.push_str(&line[at..r.start]);
                out.push_str(&new);
                at = r.end;
            }
        }
        out.push_str(&line[at..]);
    }
    out
}

/// リンク先のうち、リポジトリ内のファイルを指し得るものを、パスと残り（`#...` / `?...`）に分ける。
fn split_link(target: &str) -> Option<(&str, &str)> {
    if target.starts_with(['/', '~']) || target.contains(':') {
        return None;
    }
    Some(target.split_at(target.find(['#', '?']).unwrap_or(target.len())))
}

/// `from` に書かれた `raw` が指すファイル。ファイルからの相対パス、リポジトリ直下からのパスの順に探す。
fn resolve_link(root: &Path, from: &str, raw: &str) -> Option<String> {
    [join_rel(dir_of(from), raw), join_rel("", raw)]
        .into_iter()
        .flatten()
        .find(|p| !p.is_empty() && root.join(p).exists())
}

// ── 切り出しと移動 ──

enum Destination {
    Skill { description: String },
    Agent { description: String, access: AgentAccess },
    Rule { paths: Vec<String> },
}

fn can_extract(path: &str) -> bool {
    use HarnessRole::*;
    path.ends_with(".md") && matches!(classify(path), Some(Instruction | Rule | Skill | Agent | Command))
}

fn describe(root: &Path, target: &Target, doc: &Doc, range: Range<usize>, role: Option<HarnessRole>) -> Extractable {
    let text = doc.lines[range.clone()].concat();
    let first = doc.lines[range.start];
    let plain = |s: &str| s.replace(['`', '*'], "").trim().to_string();
    let title = match doc.heading(range.start) {
        Some((_, h)) => plain(h),
        None => plain(&first[list_marker(first).map_or(0, str::len)..]).chars().take(60).collect(),
    };
    let ascii = !title.is_empty() && title.is_ascii() && doc.heading(range.start).is_some();
    let name = if ascii { slugify_pattern(&title) } else { String::new() };
    let description = if is_japanese(&text) {
        format!("{title}に関わる作業をするときに使う。")
    } else {
        format!("Use when working on {title}.")
    };
    Extractable {
        from_line: range.start + 1,
        to_line: range.end,
        name,
        description,
        paths: suggest_paths(root, &target.path, &text),
        to_rule: matches!(role, Some(HarnessRole::Instruction | HarnessRole::Rule)),
        title,
    }
}

/// 本文にバッククォートで書かれた、実在するフォルダと glob。なければ指示書のあるフォルダ。
fn suggest_paths(root: &Path, source: &str, text: &str) -> Vec<String> {
    static CODE: OnceLock<Regex> = OnceLock::new();
    let code = CODE.get_or_init(|| Regex::new(r"`([\w@.*{},/-]+)`").unwrap());
    let mut out: Vec<String> = Vec::new();
    for c in code.captures_iter(text) {
        let raw = c[1].trim_start_matches("./");
        let path = if raw.contains('*') && raw.contains(['/', '.']) {
            raw.to_string()
        } else if raw.contains('/') && !raw.contains("..") && root.join(raw).is_dir() {
            format!("{}/**", raw.trim_matches('/'))
        } else {
            continue;
        };
        if !path.starts_with('.') && !path.starts_with('/') && !out.contains(&path) {
            out.push(path);
        }
    }
    if out.is_empty() && classify(source) == Some(HarnessRole::Instruction) {
        out.extend(logical_scope_dir(source).map(|d| format!("{d}/**")));
    }
    out
}

fn check_name(name: &str) -> Result<()> {
    let ok = !name.is_empty()
        && name.len() <= MAX_NAME
        && name.split('-').all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()));
    if !ok {
        bail!(
            "{}",
            tr(
                "名前は英小文字と数字を - でつないで付けてください（64 文字まで）",
                "Use lowercase letters and digits joined by hyphens (up to 64 characters)"
            )
        );
    }
    Ok(())
}

fn check_description(raw: &str) -> Result<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        bail!("{}", tr("いつ使うかの説明を書いてください", "Describe when to use it"));
    }
    if text.chars().count() > MAX_DESCRIPTION {
        bail!("{} ({MAX_DESCRIPTION})", tr("説明が長すぎます", "The description is too long"));
    }
    Ok(text)
}

fn yaml_scalar(text: &str) -> Result<String> {
    Ok(serde_yaml::to_string(text)?.trim_end().to_string())
}

fn exists_error(what: &str) -> anyhow::Error {
    anyhow::anyhow!("{what}: {}", tr("すでにあります。別の名前にしてください", "already exists. Choose another name"))
}

fn extract(root: &Path, target: &Target, name: &str, dest: Destination) -> Result<(TransactionPlan, Vec<String>)> {
    check_name(name)?;
    if !can_extract(&target.path) {
        bail!("{}: {}", target.path, tr("このファイルからは切り出せません", "Cannot extract from this file"));
    }
    let doc = Doc::new(&target.content);
    let Some(range) = doc.resolve(target) else {
        bail!("{}", tr("切り出す範囲を選んでください", "Select the lines to extract"));
    };
    let source = target.path.as_str();
    let moved = doc.lines[range.clone()].concat();
    let ja = is_japanese(&moved);
    // Claude Code 以外も読む指示書には、Skill やルールの場所も書いておく
    let claude_only = base_name(source) == "CLAUDE.md" || source.contains(".claude/");

    let (new_path, taken, head, pointer) = match &dest {
        Destination::Skill { description } => {
            let dir = format!(".claude/skills/{name}");
            let path = format!("{dir}/SKILL.md");
            let at = if claude_only { String::new() } else if ja { format!("（`{path}`）") } else { format!(" (`{path}`)") };
            let pointer = if ja { format!("`{name}` スキル{at}の手順に従う。") } else { format!("Follow the `{name}` skill{at}.") };
            (path, dir, format!("name: {name}\ndescription: {}\n", yaml_scalar(description)?), Some(pointer))
        }
        Destination::Agent { description, access } => {
            let path = format!(".claude/agents/{name}.md");
            let tools = match access {
                AgentAccess::Read => "tools: Read, Grep, Glob\n",
                AgentAccess::Run => "tools: Read, Grep, Glob, Bash\n",
                AgentAccess::All => "",
            };
            let at = if claude_only { String::new() } else if ja { format!("（`{path}`）") } else { format!(" (`{path}`)") };
            let pointer = if ja {
                format!("`{name}` サブエージェント{at}に任せる。")
            } else {
                format!("Delegate this to the `{name}` subagent{at}.")
            };
            let head = format!("name: {name}\ndescription: {}\n{tools}", yaml_scalar(description)?);
            (path.clone(), path, head, Some(pointer))
        }
        Destination::Rule { paths } => {
            if !matches!(classify(source), Some(HarnessRole::Instruction | HarnessRole::Rule)) {
                bail!("{source}: {}", tr("指示書とルールだけが対象です", "Only instructions and rules can be moved"));
            }
            let path = format!(".claude/rules/{name}.md");
            let list = paths.iter().map(|p| format!("`{p}`")).collect::<Vec<_>>().join(", ");
            let pointer = (!claude_only).then(|| {
                if ja { format!("{list} を扱うときは、`{path}` に従う。") } else { format!("When working on {list}, follow `{path}`.") }
            });
            let mut head = String::from("paths:\n");
            for p in paths {
                head.push_str(&format!("  - {}\n", serde_json::to_string(p)?));
            }
            (path.clone(), path, head, pointer)
        }
    };
    let graph = scan_repository(root)?;
    let clash = match &dest {
        Destination::Skill { .. } => graph.skills.iter().any(|s| s.name == name),
        Destination::Agent { .. } => graph.agents.iter().any(|a| a.name == name),
        Destination::Rule { .. } => false,
    };
    if clash || fs::symlink_metadata(root.join(&taken)).is_ok() {
        return Err(exists_error(&taken));
    }

    // 残す側の文章。見出しから選んだときは、ほかからのリンクが切れないよう見出しを残す
    let eol = if target.content.contains("\r\n") { "\r\n" } else { "\n" };
    let first = doc.lines[range.start];
    let heading_kept = doc.heading(range.start).is_some() && pointer.is_some();
    let replacement = pointer.map(|p| {
        if heading_kept {
            format!("{}{eol}{eol}{p}{eol}", first.trim_end())
        } else {
            format!("{}{p}{eol}", list_marker(first).unwrap_or_default())
        }
    });
    let rest = splice(&doc, &range, replacement.as_deref(), eol);

    // 見出しごと移ったアンカーは移動先へ、元に残った見出しは元のファイルへ向ける
    let moved_heads: Vec<String> = doc.headings(range.clone()).into_iter().map(anchor).collect();
    let gone = &moved_heads[usize::from(heading_kept)..];
    let all_heads: Vec<String> = doc.headings(0..doc.lines.len()).into_iter().map(anchor).collect();
    let is_gone = |rest: &str| rest.strip_prefix('#').is_some_and(|a| gone.iter().any(|g| g == a));

    let rest = map_links(&rest, |_, kind, t| {
        (kind == LinkKind::Markdown && is_gone(t)).then(|| format!("{}{t}", relative(dir_of(source), &new_path)))
    });
    let mut notes = Vec::new();
    let mut on_demand: Vec<String> = Vec::new();
    let body = map_links(&new_body(&moved, name), |_, kind, t| {
        if kind == LinkKind::Import {
            let file = resolve_link(root, source, t)?;
            if matches!(dest, Destination::Rule { .. }) {
                return Some(format!("@{}", relative(dir_of(&new_path), &file)));
            }
            on_demand.push(file.clone());
            return Some(format!("`{file}`"));
        }
        let (path, tail) = split_link(t)?;
        if path.is_empty() {
            let a = tail.strip_prefix('#')?;
            let stays = !moved_heads.iter().any(|h| h == a) && all_heads.iter().any(|h| h == a);
            return stays.then(|| format!("{}{tail}", relative(dir_of(&new_path), source)));
        }
        let file = resolve_link(root, source, path)?;
        Some(format!("{}{tail}", relative(dir_of(&new_path), &file)))
    });
    if !on_demand.is_empty() {
        let list = on_demand.join(", ");
        notes.push(if current_locale().is_en() {
            format!("{list} was imported with @. It is now a path to read when needed.")
        } else {
            format!("@ で取り込んでいた {list} は、必要なときに読むパスの記述に変えました。")
        });
    }
    if let Destination::Rule { paths } = &dest {
        let files = list_files(root)?;
        let all = || files.files.iter().map(|f| &f.path).chain(&files.others);
        for p in paths.iter().filter(|p| !all().any(|f| glob_matches(p, f))) {
            notes.push(format!("{p}: {}", tr("一致するファイルがまだありません。", "No file matches yet.")));
        }
        if !claude_only {
            notes.push(
                tr(
                    ".claude/rules を自動で読むのは Claude Code だけです。ほかのエージェント向けに参照を残しました。",
                    "Only Claude Code loads .claude/rules automatically. A reference stays for other agents.",
                )
                .into(),
            );
        }
    }
    for c in graph.contexts.iter().filter(|c| c.rel_path != source && has_block(&c.content, &moved)) {
        notes.push(if current_locale().is_en() {
            format!("{} contains the same text. It is not changed.", c.rel_path)
        } else {
            format!("{} にも同じ記述があります。こちらは変えていません。", c.rel_path)
        });
    }

    let mut writes = vec![(source.to_string(), rest), (new_path.clone(), format!("---\n{head}---\n\n{body}"))];
    if !gone.is_empty() {
        let manual = update_files(root, &[source], &mut writes, |file, text| {
            let mut lines = Vec::new();
            let new = map_links(text, |line, kind, t| {
                let (path, tail) = split_link(t).filter(|(p, tail)| kind == LinkKind::Markdown && !p.is_empty() && is_gone(tail))?;
                (resolve_link(root, file, path)? == source).then(|| {
                    lines.push(line);
                    format!("{}{tail}", relative(dir_of(file), &new_path))
                })
            });
            (new, lines, Vec::new())
        })?;
        notes.extend(manual.notes());
    }
    let title = match (&dest, current_locale().is_en()) {
        (Destination::Skill { .. }, false) => format!("Skill に切り出す: {name}"),
        (Destination::Skill { .. }, true) => format!("Extract to skill: {name}"),
        (Destination::Agent { .. }, false) => format!("サブエージェントに分ける: {name}"),
        (Destination::Agent { .. }, true) => format!("Extract to subagent: {name}"),
        (Destination::Rule { .. }, false) => format!("パス別ルールに移す: {name}"),
        (Destination::Rule { .. }, true) => format!("Move to path rule: {name}"),
    };
    Ok((build_transaction_plan(root, title, "", writes)?, notes))
}

/// `range` を取り除き、`replacement` があればその場所に入れる。取り除くだけなら空行を 1 つにまとめる。
fn splice(doc: &Doc, range: &Range<usize>, replacement: Option<&str>, eol: &str) -> String {
    let (before, after) = (&doc.lines[..range.start], &doc.lines[range.end..]);
    if let Some(r) = replacement {
        return format!("{}{r}{}", before.concat(), after.concat());
    }
    let gap = before.last().is_some_and(|l| l.trim().is_empty()) || after.first().is_some_and(|l| l.trim().is_empty());
    let (before, after) = (before.concat(), after.concat());
    if !gap {
        return before + &after;
    }
    let (head, tail) = (before.trim_end(), after.trim_start_matches(['\r', '\n']));
    match (head.is_empty(), tail.is_empty()) {
        (true, _) => tail.to_string(),
        (_, true) => format!("{head}{eol}"),
        _ => format!("{head}{eol}{eol}{tail}"),
    }
}

/// 切り出した文章を、`# 見出し` から始まる 1 つの文書に整える。
fn new_body(moved: &str, name: &str) -> String {
    let text = moved.replace("\r\n", "\n");
    // 先頭が水平線（`---`）でも、front matter とはみなさない
    let doc = Doc::with_body(&text, 0);
    let base = doc.lines.iter().filter(|l| !l.trim().is_empty()).map(|l| indent(l)).min().unwrap_or(0);
    let top = (0..doc.lines.len()).filter_map(|i| doc.heading(i)).map(|(l, _)| l).min().unwrap_or(1);
    let starts = doc.heading(0).is_some_and(|(l, _)| l == top);
    let want = if starts { 1 } else { 2 };
    let mut out = if starts { String::new() } else { format!("# {name}\n\n") };
    for (i, line) in doc.lines.iter().enumerate() {
        match doc.heading(i) {
            Some((level, _)) => {
                out.push_str(&"#".repeat((level + want - top).clamp(1, 6)));
                out.push_str(&line[level..]);
            }
            None => out.push_str(line.get(base..).unwrap_or("\n")),
        }
    }
    if !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// `block` と同じ行の並びが `text` にあるか。
fn has_block(text: &str, block: &str) -> bool {
    let lines = |s: &str| s.lines().map(|l| l.trim_end().to_string()).filter(|l| !l.is_empty()).collect::<Vec<_>>();
    let (hay, needle) = (lines(text), lines(block));
    !needle.is_empty() && hay.windows(needle.len()).any(|w| w == needle)
}

// ── 参照の更新 ──

/// 自動では変えなかった参照（`path:line`）。
#[derive(Default)]
struct Manual {
    /// 書き込めないファイルにある参照
    outside: Vec<String>,
    /// 別の意味かもしれない記述
    unsure: Vec<String>,
}

impl Manual {
    fn notes(&self) -> Vec<String> {
        let list = |items: &[String]| {
            let more = items.len().saturating_sub(MAX_LISTED);
            let shown = items[..items.len() - more].join(", ");
            if more == 0 { shown } else { format!("{shown} (+{more})") }
        };
        let mut out = Vec::new();
        if !self.outside.is_empty() {
            let what = tr("Studio が書き込めないファイルの参照です。手で直してください", "References in files Studio cannot write. Update them by hand");
            out.push(format!("{what}: {}", list(&self.outside)));
        }
        if !self.unsure.is_empty() {
            let what = tr("別の意味かもしれないため、変えていません", "Left as is because these may mean something else");
            out.push(format!("{what}: {}", list(&self.unsure)));
        }
        out
    }
}

/// ハーネスと Markdown の全ファイルに `f` を当て、変わったものを `writes` に足す。
/// `f` は新しい内容と、変えた行、判断できなかった行を返す。
fn update_files(
    root: &Path,
    skip: &[&str],
    writes: &mut Vec<(String, String)>,
    mut f: impl FnMut(&str, &str) -> (String, Vec<usize>, Vec<usize>),
) -> Result<Manual> {
    let mut manual = Manual::default();
    let list = list_files(root)?;
    let files = list.files.iter().filter(|h| h.link_to.is_none()).map(|h| (h.path.as_str(), h.writable));
    for (path, writable) in files.chain(list.others.iter().filter(|p| p.ends_with(".md")).map(|p| (p.as_str(), false))) {
        let full = root.join(path);
        if skip.contains(&path) || !fs::metadata(&full).is_ok_and(|m| m.len() <= MAX_FILE_BYTES) {
            continue;
        }
        let Ok(text) = fs::read_to_string(&full) else { continue };
        let (new, changed, unsure) = f(path, &text);
        manual.unsure.extend(unsure.iter().map(|l| format!("{path}:{l}")));
        if new == text {
            continue;
        }
        if writable {
            writes.push((path.to_string(), new));
        } else {
            manual.outside.extend(changed.iter().map(|l| format!("{path}:{l}")));
        }
    }
    Ok(manual)
}

// ── Skill の名前の変更 ──

/// 名前を変えられる Skill のディレクトリ。
fn skill_of(root: &Path, path: &str) -> Option<String> {
    skill_bundle_dir(path).filter(|d| d.contains("skills/") && root.join(d).join("SKILL.md").is_file())
}

fn rename_skill(root: &Path, path: &str, name: &str) -> Result<(TransactionPlan, Vec<String>)> {
    check_name(name)?;
    let Some(old_dir) = skill_of(root, path) else {
        bail!("{path}: {}", tr("Skill のファイルではありません", "Not part of a skill"));
    };
    let new_dir = format!("{}/{name}", dir_of(&old_dir));
    let graph = scan_repository(root)?;
    let skill_md = format!("{old_dir}/SKILL.md");
    let raw = fs::read_to_string(root.join(&skill_md))?;
    let shown = parse_frontmatter(&raw).get_str("name");
    if new_dir == old_dir && shown.as_deref().is_none_or(|n| n == name) {
        bail!("{}", tr("いまと同じ名前です", "This is already the name"));
    }
    if (new_dir != old_dir && fs::symlink_metadata(root.join(&new_dir)).is_ok())
        || graph.skills.iter().any(|s| s.name == name && s.skill_md_path != skill_md)
    {
        return Err(exists_error(name));
    }
    let mut old_names = vec![base_name(&old_dir).to_string()];
    old_names.extend(shown.filter(|n| n != &old_names[0]));

    let mut stuck = Vec::new();
    let mut bundle = Vec::new();
    collect_bundle(root, &old_dir, &mut bundle, &mut stuck)?;
    if new_dir != old_dir && !stuck.is_empty() {
        bail!(
            "{}: {}",
            tr("Studio では移せないファイルがあるため、名前を変えられません", "Cannot rename: Studio cannot move these files"),
            stuck.join(", ")
        );
    }
    let refs = SkillRefs { root, old_dir: &old_dir, new_name: name, old_names: &old_names, graph: &graph };
    let mut writes = Vec::new();
    let mut unsure_inside = Vec::new();
    let mut executables = Vec::new();
    for (file, text, executable) in &bundle {
        let (mut new, _, unsure) = refs.update(file, text);
        if *file == skill_md {
            new = rename_in_frontmatter(&new, name);
        }
        let to = format!("{new_dir}{}", &file[old_dir.len()..]);
        unsure_inside.extend(unsure.iter().map(|l| format!("{to}:{l}")));
        if *executable {
            executables.push(to.clone());
        }
        if new_dir != old_dir || new != *text {
            writes.push((to, new));
        }
    }
    let inside: Vec<&str> = bundle.iter().map(|(f, ..)| f.as_str()).collect();
    let mut manual = update_files(root, &inside, &mut writes, |file, text| refs.update(file, text))?;
    manual.unsure.extend(unsure_inside);
    let mut notes = manual.notes();
    for link in links_into(root, &old_dir) {
        notes.push(format!("{link}: {}", tr("リンク先が無くなるので、張り直してください", "This link will break. Recreate it")));
    }

    let writes: Vec<FileWrite> =
        writes.into_iter().map(|(path, content)| FileWrite { path, content, base: None }).collect();
    let deletes: Vec<String> =
        if new_dir == old_dir { Vec::new() } else { inside.iter().map(|f| f.to_string()).collect() };
    let title = format!("{}: {} → {name}", tr("Skill の名前を変える", "Rename skill"), old_names[0]);
    let mut plan = build_file_ops_plan(root, &title, "", &writes, &deletes)?;
    for c in &mut plan.changes {
        c.executable |= executables.contains(&c.rel_path);
    }
    Ok((plan, notes))
}

/// Skill のフォルダにある全ファイル（除外されたものも含む）。文字として読めないものや書き込めないものは `stuck` へ。
fn collect_bundle(root: &Path, dir: &str, out: &mut Vec<(String, String, bool)>, stuck: &mut Vec<String>) -> Result<()> {
    let mut entries = fs::read_dir(root.join(dir))?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let rel = format!("{dir}/{}", e.file_name().to_string_lossy());
        let kind = e.file_type()?;
        if kind.is_dir() {
            collect_bundle(root, &rel, out, stuck)?;
        } else if base_name(&rel) == ".DS_Store" {
            continue;
        } else if !kind.is_file() || !is_allowed_path(&rel) {
            stuck.push(rel);
        } else if let Ok(text) = fs::read_to_string(e.path()) {
            out.push((rel, text, is_executable(&e.path())));
        } else {
            stuck.push(rel);
        }
    }
    Ok(())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_path: &Path) -> bool {
    false
}

fn links_into(root: &Path, dir: &str) -> Vec<String> {
    let target = root.join(dir);
    repo_walker(root)
        .flatten()
        .filter(|e| e.file_type().is_some_and(|t| t.is_symlink()))
        .filter(|e| e.path().canonicalize().is_ok_and(|p| p.starts_with(&target)))
        .filter_map(|e| e.path().strip_prefix(root).ok().map(|p| p.to_string_lossy().into_owned()))
        .collect()
}

/// front matter の `name` の行だけを書き換える。
fn rename_in_frontmatter(text: &str, name: &str) -> String {
    let doc = Doc::new(text);
    let mut out = String::new();
    for (i, line) in doc.lines.iter().enumerate() {
        if i < doc.body && line.starts_with("name:") {
            out.push_str(&format!("name: {name}{}", &line[line.trim_end().len()..]));
        } else {
            out.push_str(line);
        }
    }
    out
}

struct SkillRefs<'a> {
    root: &'a Path,
    old_dir: &'a str,
    new_name: &'a str,
    /// フォルダ名と、それと違う場合は front matter の `name`
    old_names: &'a [String],
    graph: &'a HarnessGraph,
}

impl SkillRefs<'_> {
    fn update(&self, file: &str, text: &str) -> (String, Vec<usize>, Vec<usize>) {
        let doc = Doc::new(text);
        let agent = classify(file) == Some(HarnessRole::Agent);
        let (mut out, mut changed, mut unsure) = (String::new(), Vec::new(), Vec::new());
        let mut in_skills = false;
        for (i, line) in doc.lines.iter().enumerate() {
            if i < doc.body {
                // `skills:` は、次のキーが始まるまで続く
                in_skills = if line.starts_with([' ', '\t', '-']) { in_skills } else { line.starts_with("skills:") };
            } else {
                in_skills = false;
            }
            let mut new = self.update_paths(file, line);
            for old in self.old_names {
                let (next, doubt) = self.update_names(&new, old, agent && in_skills);
                new = next;
                if doubt {
                    unsure.push(i + 1);
                }
            }
            if new != *line {
                changed.push(i + 1);
            }
            out.push_str(&new);
        }
        unsure.dedup();
        (out, changed, unsure)
    }

    /// `skills/<name>` を含むパスのうち、この Skill を指すものを書き換える。
    fn update_paths(&self, file: &str, line: &str) -> String {
        let old = base_name(self.old_dir);
        let re = Regex::new(&format!(r"([\w.@~$\{{\}}/-]*?)\bskills/{}([^\w-]|$)", regex::escape(old))).unwrap();
        re.replace_all(line, |c: &Captures| {
            if self.points_here(file, &c[1]) {
                format!("{}skills/{}{}", &c[1], self.new_name, &c[2])
            } else {
                c[0].to_string()
            }
        })
        .into_owned()
    }

    fn points_here(&self, file: &str, prefix: &str) -> bool {
        let tail = format!("skills/{}", base_name(self.old_dir));
        for var in ["${CLAUDE_PROJECT_DIR}/", "$CLAUDE_PROJECT_DIR/"] {
            if let Some(rest) = prefix.strip_prefix(var) {
                return join_rel("", &format!("{rest}{tail}")).as_deref() == Some(self.old_dir);
            }
        }
        // `"$CLAUDE_PROJECT_DIR"/.claude/...` では、引用符の後ろから始まる
        if prefix.starts_with("/.claude/") {
            return format!("{}{tail}", &prefix[1..]) == self.old_dir;
        }
        if prefix.starts_with('/') {
            return Path::new(&format!("{prefix}{tail}")) == self.root.join(self.old_dir);
        }
        if prefix.starts_with(['~', '$']) {
            return false;
        }
        let path = format!("{}{tail}", prefix.trim_start_matches('@'));
        let places = [join_rel("", &path), join_rel(dir_of(file), &path)];
        let mut found = places.iter().flatten().filter(|p| self.root.join(p).is_dir()).peekable();
        if found.peek().is_some() {
            return found.any(|p| p == self.old_dir);
        }
        // `skills/deploy` のように、途中から書いたもの
        self.old_dir.ends_with(&format!("/{path}"))
    }

    /// 名前だけの参照を書き換える。2 つ目の値は、この Skill のことか判断できない記述があったか。
    fn update_names(&self, line: &str, old: &str, list: bool) -> (String, bool) {
        let lower = line.to_lowercase();
        let about_skill = lower.contains("skill") || line.contains("スキル");
        let about_command = lower.contains("command") || line.contains("コマンド");
        let other = self.graph.commands.iter().any(|c| c.slash == format!("/{old}"))
            || self.graph.agents.iter().any(|a| a.name == old);
        let mut unsure = false;
        let mut out = String::new();
        let mut at = 0;
        for (i, _) in line.match_indices(old) {
            let (before, after) = (&line[..i], &line[i + old.len()..]);
            let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
            let next = after.chars().next();
            if i < at
                || before.ends_with(word)
                || next.is_some_and(|c| word(c) || c == '/')
                || (next == Some('.') && after[1..].starts_with(word))
            {
                continue;
            }
            let code = before.ends_with('`') && next == Some('`');
            let slash = before.strip_suffix('/').is_some_and(|b| {
                b.chars().last().is_none_or(|c| c.is_whitespace() || !c.is_ascii() || "`\"'(".contains(c))
            });
            let labelled = {
                let b = before.trim_end().to_lowercase();
                b.ends_with("skill:") || b.ends_with("skill(")
            };
            let named = {
                let a = after.trim_start().to_lowercase();
                !before.ends_with(['/', '.', '`']) && (a.starts_with("skill") || a.starts_with("スキル"))
            };
            let certain = labelled || named || list;
            if !certain && !code && !slash {
                continue;
            }
            if certain || about_skill || (slash && about_command && !other) {
                out.push_str(&line[at..i]);
                out.push_str(self.new_name);
                at = i + old.len();
            } else {
                unsure = true;
            }
        }
        out.push_str(&line[at..]);
        (out, unsure)
    }
}

// ── 強制手段と回帰テスト ──

fn rule_at<'a>(graph: &'a HarnessGraph, path: &str, line: usize) -> Result<&'a SoftRule> {
    graph
        .soft_rules
        .iter()
        .find(|r| r.source_path == path && r.line_number == line)
        .with_context(|| tr("この行からルールを読み取れません", "No rule was found on this line"))
}

fn add_guard(root: &Path, path: &str, line: usize) -> Result<(TransactionPlan, Vec<String>)> {
    let graph = scan_repository(root)?;
    let rule = rule_at(&graph, path, line)?;
    if let Some(by) = &rule.enforced_by {
        bail!("{}: {by}", tr("このルールはすでに守られています", "This rule is already enforced"));
    }
    let mut plan = compile_soft_rule_to_guardrail(root, rule)?;
    let mut notes = Vec::new();
    let script = plan.changes.iter().map(|c| c.rel_path.clone()).find(|p| p.ends_with(".sh"));
    match script.filter(|_| rule.kind == SoftRuleKind::ForbidEditPath) {
        Some(script) => {
            if let Some(write) = guard_tests(root, rule, &script)? {
                plan.changes.extend(build_transaction_plan(root, "", "", vec![write])?.changes);
            }
        }
        None if rule.kind == SoftRuleKind::ForbidReadSecret => notes.push(
            tr(
                "permissions で止めるため、ハーネステストの対象にはなりません。",
                "This uses permissions, which harness tests do not cover.",
            )
            .into(),
        ),
        None => notes.push(
            tr(
                "作業を終えるたびにコマンドを実行します。時間のかかるコマンドには向きません。",
                "The command runs every time the agent stops, so avoid slow commands.",
            )
            .into(),
        ),
    }
    Ok((plan, notes))
}

/// 止めたい操作と、引き続き通したい操作を対にしたテスト。すでにあるものは除き、残らなければ `None`。
fn guard_tests(root: &Path, rule: &SoftRule, hook: &str) -> Result<Option<(String, String)>> {
    let pattern = rule.target_pattern.as_deref().unwrap_or_default();
    let hits = |p: &str| edit_pattern_matches(pattern, p);
    let list = list_files(root)?;
    let files = || list.others.iter().chain(list.files.iter().map(|f| &f.path));
    let Some(inside) = files().find(|p| hits(p)).cloned().or_else(|| Some(sample_path(pattern)).filter(|p| hits(p))) else {
        bail!("{pattern}: {}", tr("テストに使うパスを決められません", "Could not choose a path to test"));
    };
    let shared = |p: &str| p.bytes().zip(inside.bytes()).take_while(|(a, b)| a == b).count();
    let outside = files()
        .filter(|p| !hits(p))
        .max_by_key(|p| shared(p))
        .cloned()
        .or_else(|| ["README.md", "src/example.txt"].into_iter().find(|p| !hits(p)).map(String::from));

    let ja = is_japanese(&rule.text);
    let case = |tool: &str, path: &str, result: Outcome| TestCase {
        name: match (result == Outcome::Blocked, ja) {
            (true, true) => format!("{pattern} への {tool} を拒否する"),
            (false, true) => format!("{path} への {tool} は通す"),
            (true, false) => format!("Block {tool} on {pattern}"),
            (false, false) => format!("Allow {tool} on {path}"),
        },
        given: Given {
            stage: HookStage::PreToolUse,
            tool: Some(tool.into()),
            target: Some(path.into()),
            command: None,
            input: Default::default(),
            prompt: None,
            source: None,
            agent: None,
        },
        expect: Expect { hook: Some(hook.into()), result },
    };
    let mut cases = vec![case("Edit", &inside, Outcome::Blocked), case("Write", &inside, Outcome::Blocked)];
    cases.extend(outside.map(|p| case("Edit", &p, Outcome::Allowed)));
    let saved = build_report(root)?.cases;
    cases.retain(|new| {
        !saved.iter().any(|s| {
            let (a, b) = (&s.case, new);
            a.given.stage == b.given.stage
                && a.given.tool == b.given.tool
                && a.expect == b.expect
                && a.given.target.as_deref().is_some_and(hits) == b.given.target.as_deref().is_some_and(hits)
        })
    });
    if cases.is_empty() {
        return Ok(None);
    }
    let path = free_test_path(root, &format!("block-edit-{}", slugify_pattern(pattern)))?;
    Ok(Some((path, serde_yaml::to_string(&cases)?)))
}

/// glob に一致するパスの例。
fn sample_path(pattern: &str) -> String {
    let mut out = String::new();
    let mut choice = false;
    let mut skipping = false;
    for c in pattern.trim_start_matches("./").replace("**/", "").chars() {
        match c {
            '{' => choice = true,
            '}' => (choice, skipping) = (false, false),
            ',' if choice => skipping = true,
            _ if skipping => {}
            '*' if out.ends_with("example") => {}
            '*' => out.push_str("example"),
            '?' => out.push('x'),
            _ => out.push(c),
        }
    }
    if out.ends_with('/') { out + "example" } else { out }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::harness_test::{CaseStatus, MatchStatus};
    use crate::sandbox::apply_transaction;

    const AGENTS: &str = "# 規約\n\n[手順](#リリース手順) を守る。\n\n## リリース手順\n\n@docs/release.md を読む。\n\n1. [一覧](docs/list.md#top) を確認する\n2. [規約](#規約) を守る\n\n```sh\n# 見出しではない\npnpm build\n```\n\n### 戻し方\n\n前の版を出す。\n\n## ルール\n\n- `gen/` は手編集しない\n- 必ず `pnpm test` を通す\n- 丁寧に書く\n";

    fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (p, c) in files {
            let full = dir.path().join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, c).unwrap();
        }
        dir
    }

    fn base() -> tempfile::TempDir {
        repo(&[
            ("AGENTS.md", AGENTS),
            ("docs/release.md", &"リリースの詳しい説明。".repeat(20)),
            ("docs/list.md", "# top\n"),
            ("docs/guide.md", "[戻し方](../AGENTS.md#戻し方)\n"),
            (".claude/agents/reviewer.md", "---\nname: reviewer\n---\n[戻し方](../../AGENTS.md#戻し方) と [手順](../../AGENTS.md#リリース手順)\n"),
            ("gen/a.sql", "select 1;\n"),
            ("src/a.ts", "export {};\n"),
        ])
    }

    fn at(root: &Path, path: &str, from: usize, to: usize) -> Target {
        let content = fs::read_to_string(root.join(path)).unwrap();
        Target { path: path.into(), content, from_line: from, to_line: to, cursor: false }
    }

    fn cursor(root: &Path, path: &str, line: usize) -> Target {
        Target { cursor: true, ..at(root, path, line, line) }
    }

    fn content<'a>(r: &'a Refactoring, path: &str) -> &'a str {
        let c = r.plan.changes.iter().find(|c| c.rel_path == path);
        &c.unwrap_or_else(|| panic!("{path} がありません")).new_content
    }

    fn skill(name: &str) -> Action {
        Action::ExtractSkill { name: name.into(), description: "リリース: 新しい版を\n出すとき".into() }
    }

    #[test]
    fn 節を_skill_に切り出し_参照とトークン数を保つ() {
        let dir = base();
        let root = dir.path();
        let t = cursor(root, "AGENTS.md", 9);
        let o = options(root, &t).unwrap().extract.unwrap();
        assert_eq!((o.from_line, o.to_line, o.title.as_str(), o.name.as_str()), (5, 19, "リリース手順", ""));

        let r = refactor(root, &t, &skill("release")).unwrap();
        assert_eq!(
            content(&r, ".claude/skills/release/SKILL.md"),
            "---\nname: release\ndescription: 'リリース: 新しい版を 出すとき'\n---\n\n# リリース手順\n\n`docs/release.md` を読む。\n\n1. [一覧](../../../docs/list.md#top) を確認する\n2. [規約](../../../AGENTS.md#規約) を守る\n\n```sh\n# 見出しではない\npnpm build\n```\n\n## 戻し方\n\n前の版を出す。\n"
        );
        let rest = content(&r, "AGENTS.md");
        assert!(rest.contains("[手順](#リリース手順)"));
        assert!(rest.contains("## リリース手順\n\n`release` スキル（`.claude/skills/release/SKILL.md`）の手順に従う。\n\n## ルール\n"));
        // 残した見出しへのリンクはそのままで、移った見出しへのリンクだけを直す
        assert!(content(&r, ".claude/agents/reviewer.md").ends_with(
            "[戻し方](../skills/release/SKILL.md#戻し方) と [手順](../../AGENTS.md#リリース手順)\n"
        ));
        assert!(r.notes.iter().any(|n| n.contains("docs/guide.md:1")), "{:?}", r.notes);
        assert!(r.after_tokens < r.before_tokens);
        assert!(r.plan.description.contains(&format!("{} → {}", r.before_tokens, r.after_tokens)));

        apply_transaction(root, &r.plan, None).unwrap();
        let g = scan_repository(root).unwrap();
        assert_eq!(g.skills[0].description, "リリース: 新しい版を 出すとき");
        assert!(refactor(root, &cursor(root, "AGENTS.md", 5), &skill("release")).is_err());
    }

    #[test]
    fn 選択は途中で切れたコードブロックと箇条書きを補う() {
        let text = "a\n\n- x\n  続き\n- y\n\n```sh\none\ntwo\n```\n";
        let doc = Doc::new(text);
        let pick = |from_line, to_line, cursor| {
            doc.resolve(&Target { path: String::new(), content: String::new(), from_line, to_line, cursor })
        };
        assert_eq!(pick(2, 3, false), Some(2..4));
        assert_eq!(pick(8, 8, false), Some(6..10));
        assert_eq!(pick(5, 5, true), Some(2..5));
        assert_eq!(pick(2, 2, true), None);
        let fm = Doc::new("---\nname: a\n---\n本文\n");
        let all = Target { path: String::new(), content: String::new(), from_line: 1, to_line: 4, cursor: false };
        assert_eq!(fm.resolve(&all), Some(3..4));
    }

    #[test]
    fn 箇条書きの一部を切り出すと同じ形の参照が残る() {
        let dir = repo(&[("CLAUDE.md", "# A\n\n- one\n- two\n- three\n")]);
        let r = refactor(dir.path(), &at(dir.path(), "CLAUDE.md", 4, 4), &skill("two")).unwrap();
        assert_eq!(content(&r, "CLAUDE.md"), "# A\n\n- one\n- Follow the `two` skill.\n- three\n");
        assert!(content(&r, ".claude/skills/two/SKILL.md").ends_with("---\n\n# two\n\n- two\n"));
    }

    #[test]
    fn パス別ルールに移す() {
        let text = "# A\n\nSee [api](#api).\n\n## API\n\n- `packages/api/` uses @docs/a.md\n\n## Rest\n\nx\n";
        let dir = repo(&[("CLAUDE.md", text), ("AGENTS.md", text), ("docs/a.md", "a\n"), ("packages/api/x.ts", "")]);
        let root = dir.path();
        let t = cursor(root, "CLAUDE.md", 7);
        let o = options(root, &t).unwrap().extract.unwrap();
        assert_eq!((o.name.as_str(), o.paths), ("api", vec!["packages/api/**".to_string()]));
        let act = |paths: &[&str]| Action::MoveToRule { name: "api".into(), paths: paths.iter().map(|p| p.to_string()).collect() };
        let r = refactor(root, &t, &act(&["packages/api/**", "nowhere/**"])).unwrap();
        assert_eq!(content(&r, "CLAUDE.md"), "# A\n\nSee [api](.claude/rules/api.md#api).\n\n## Rest\n\nx\n");
        let rule = content(&r, ".claude/rules/api.md");
        assert_eq!(
            rule,
            "---\npaths:\n  - \"packages/api/**\"\n  - \"nowhere/**\"\n---\n\n# API\n\n- `packages/api/` uses @../../docs/a.md\n"
        );
        assert!(r.notes.iter().any(|n| n.starts_with("nowhere/**")));
        assert!(r.notes.iter().any(|n| n.starts_with("AGENTS.md")));

        // ほかのエージェントも読む指示書には参照を残す
        let r = refactor(root, &cursor(root, "AGENTS.md", 5), &act(&["packages/api/**"])).unwrap();
        assert!(content(&r, "AGENTS.md").contains("## API\n\nWhen working on `packages/api/**`, follow `.claude/rules/api.md`.\n"));
        apply_transaction(root, &r.plan, None).unwrap();
        let g = scan_repository(root).unwrap();
        let ctx = g.contexts.iter().find(|c| c.rel_path == ".claude/rules/api.md").unwrap();
        assert_eq!((ctx.imports[0].exists, ctx.imports[0].resolved_path.as_str()), (true, "docs/a.md"));
        assert!(refactor(root, &cursor(root, "AGENTS.md", 9), &act(&[" "])).is_err());
    }

    #[test]
    fn サブエージェントに分ける() {
        let dir = base();
        let act = Action::ExtractAgent { name: "releaser".into(), description: "x".into(), access: AgentAccess::Run };
        let r = refactor(dir.path(), &cursor(dir.path(), "AGENTS.md", 5), &act).unwrap();
        assert!(content(&r, ".claude/agents/releaser.md").starts_with(
            "---\nname: releaser\ndescription: x\ntools: Read, Grep, Glob, Bash\n---\n\n# リリース手順\n"
        ));
        assert!(content(&r, "AGENTS.md").contains("`releaser` サブエージェント"));
    }

    #[test]
    fn 未保存の内容や使えない名前では案を作らない() {
        let dir = base();
        let mut t = cursor(dir.path(), "AGENTS.md", 5);
        for name in ["", "Release", "a--b", "../x", "リリース"] {
            assert!(refactor(dir.path(), &t, &skill(name)).is_err(), "{name}");
        }
        t.content.push('x');
        assert!(refactor(dir.path(), &t, &skill("release")).is_err());
    }

    #[test]
    fn skill_の名前と参照をまとめて変える() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = repo(&[
            (".claude/skills/ship/SKILL.md", "---\nname: ship\ndescription: 出荷\n---\n\nsh .claude/skills/ship/scripts/run.js\n"),
            (".claude/skills/ship/scripts/run.js", "1;\n"),
            (".agents/skills/ship/SKILL.md", "---\nname: ship-codex\n---\n"),
            (
                "AGENTS.md",
                "`ship` スキルを使う。shipping は別。\n`ship` ブランチへ\n[手順](.claude/skills/ship/SKILL.md)\n.agents/skills/ship と ~/.claude/skills/ship\n/ship コマンド\nUse the ship skill\n",
            ),
            (".claude/agents/a.md", "---\nname: a\nskills:\n  - ship\n  - other\n---\n"),
            (".claude/settings.json", r#"{"permissions":{"allow":["Skill(ship)","Bash(sh \"$CLAUDE_PROJECT_DIR\"/.claude/skills/ship/scripts/run.js)"]}}"#),
            (".harness/workflows/w.md", "skill: ship\n"),
            (".harness/skill-tests/ship.yaml", "skill: ship\nshould_trigger:\n  - ship it\n"),
            ("docs/x.md", "see .claude/skills/ship/SKILL.md\n"),
        ]);
        let root = dir.path();
        let js = root.join(".claude/skills/ship/scripts/run.js");
        fs::set_permissions(&js, fs::Permissions::from_mode(0o755)).unwrap();
        symlink("../.claude/skills/ship", root.join("docs/link")).unwrap();

        let t = at(root, ".claude/skills/ship/SKILL.md", 1, 1);
        assert_eq!(options(root, &t).unwrap().skill.as_deref(), Some("ship"));
        let act = |n: &str| Action::RenameSkill { name: n.into() };
        assert!(refactor(root, &t, &act("ship")).is_err());
        assert!(refactor(root, &t, &act("ship-codex")).is_err());
        let r = refactor(root, &t, &act("release")).unwrap();
        assert_eq!(
            content(&r, "AGENTS.md"),
            "`release` スキルを使う。shipping は別。\n`ship` ブランチへ\n[手順](.claude/skills/release/SKILL.md)\n.agents/skills/ship と ~/.claude/skills/ship\n/release コマンド\nUse the release skill\n"
        );
        assert!(content(&r, ".claude/agents/a.md").contains("  - release\n  - other"));
        assert!(content(&r, ".claude/settings.json").contains("Skill(release)"));
        assert!(content(&r, ".claude/settings.json").contains("/.claude/skills/release/scripts/run.js"));
        assert_eq!(content(&r, ".harness/workflows/w.md"), "skill: release\n");
        assert_eq!(content(&r, ".harness/skill-tests/ship.yaml"), "skill: release\nshould_trigger:\n  - ship it\n");
        for want in ["AGENTS.md:2", "docs/x.md:1", "docs/link"] {
            assert!(r.notes.iter().any(|n| n.contains(want)), "{want}: {:?}", r.notes);
        }

        apply_transaction(root, &r.plan, None).unwrap();
        assert!(!root.join(".claude/skills/ship/SKILL.md").exists());
        let moved = root.join(".claude/skills/release");
        assert!(fs::read_to_string(moved.join("SKILL.md")).unwrap().starts_with("---\nname: release\ndescription: 出荷\n"));
        assert!(is_executable(&moved.join("scripts/run.js")));
    }

    #[test]
    fn 移せないファイルがある_skill_は名前を変えない() {
        let dir = repo(&[(".claude/skills/a/SKILL.md", "x\n"), (".claude/skills/a/LICENSE.txt", "MIT\n")]);
        let t = at(dir.path(), ".claude/skills/a/SKILL.md", 1, 1);
        let e = refactor(dir.path(), &t, &Action::RenameSkill { name: "b".into() }).unwrap_err();
        assert!(e.to_string().contains("LICENSE.txt"));
    }

    #[test]
    fn ルールを_hook_と対のテストに変える() {
        let dir = base();
        let root = dir.path();
        let o = options(root, &at(root, "AGENTS.md", 21, 25)).unwrap();
        let flags: Vec<_> = o.rules.iter().map(|r| (r.line, r.can_guard, r.can_test, r.ci_command.as_deref())).collect();
        assert_eq!(flags, [(23, true, false, None), (24, true, false, Some("pnpm test"))]);

        let t = at(root, "AGENTS.md", 23, 23);
        let r = refactor(root, &t, &Action::AddGuard { line: 23 }).unwrap();
        apply_transaction(root, &r.plan, None).unwrap();
        let report = build_report(root).unwrap();
        assert!(report.errors.is_empty());
        let got: Vec<_> = report.cases.iter().map(|c| (c.case.given.target.as_deref().unwrap(), c.case.expect.result)).collect();
        assert_eq!(got[..2], [("gen/a.sql", Outcome::Blocked); 2]);
        assert_eq!(got[2].1, Outcome::Allowed);
        assert!(report.cases.iter().all(|c| c.matching.status == MatchStatus::Matched && c.status == CaseStatus::NotRun));

        // 作った後は、同じ Hook もテストも重ねて作らない
        let o = options(root, &t).unwrap();
        assert_eq!((o.rules[0].can_guard, o.rules[0].can_test), (false, true));
        assert!(refactor(root, &t, &Action::AddGuard { line: 23 }).is_err());
        assert!(refactor(root, &t, &Action::AddTests { line: 23 }).is_err());
    }

    #[test]
    fn 相対パスと_glob_の例() {
        assert_eq!(relative("", "a/b.md"), "a/b.md");
        assert_eq!(relative("a/b", "a/c.md"), "../c.md");
        assert_eq!(relative(".claude/rules", "AGENTS.md"), "../../AGENTS.md");
        for p in ["gen/", "**/*.generated.{ts,tsx}", "src/**", "a?.sql", "schema.sql"] {
            assert!(edit_pattern_matches(p, &sample_path(p)), "{p} → {}", sample_path(p));
        }
    }
}
