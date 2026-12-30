//! Skill の選択を試す依頼文（`.harness/skill-tests/*.yaml`）と、AI に見せる Skill の一覧。
//!
//! Claude Code は Skill の本文ではなく、名前と説明の一覧だけを見て選ぶ
//! （<https://code.claude.com/docs/en/skills>）。その一覧を保存済みの内容と下書きの両方から作り、
//! キーワードの一致をすぐに示す。モデルに選ばせる評価は `hc_runtime::skill_trial` が行う。

use crate::behavior::{ensure_current, is_harness_file};
use crate::frontmatter::parse_frontmatter;
use crate::harness_test::{FileError, SETTINGS_PATH, read_inside, yaml_files};
use crate::i18n::tr;
use crate::ir::{HarnessGraph, SkillBundle, TransactionPlan};
use crate::repo_copy::RepoCopy;
use crate::rules::slugify_pattern;
use crate::sandbox::{sha256_hex, write_plan_into_checkout};
use crate::scan::scan_repository;
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::ops::Range;
use std::path::Path;

pub const SKILL_TEST_DIR: &str = ".harness/skill-tests";
/// 一覧に載る説明の上限。超えた分は Claude Code が切り捨てる。
const MAX_LISTED_CHARS: usize = 1536;
const CLAUDE_SKILLS: &str = ".claude/skills";
const CLAUDE_COMMANDS: &str = ".claude/commands/";

// ── 依頼文の保存形式 ──

/// 1 つの Skill の依頼文。1 ファイルに 1 つの Skill を書く。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SkillTests {
    skill: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    should_trigger: Vec<String>,
    #[serde(default, deserialize_with = "null_as_empty")]
    should_not_trigger: Vec<String>,
}

fn null_as_empty<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    Ok(Option::<Vec<String>>::deserialize(d)?.unwrap_or_default())
}

const LISTS: [(&str, bool); 2] = [("should_trigger", true), ("should_not_trigger", false)];

impl SkillTests {
    fn parse(raw: &str) -> Result<Self> {
        let t: Self = serde_yaml::from_str(raw)?;
        if t.skill.trim().is_empty() {
            bail!("{}", tr("skill が空です", "skill is empty"));
        }
        let mut seen = BTreeSet::new();
        for p in t.should_trigger.iter().chain(&t.should_not_trigger) {
            if p.trim().is_empty() {
                bail!("{}", tr("空の依頼文があります", "A request is empty"));
            }
            if !seen.insert(p.trim()) {
                bail!("{}: {p}", tr("同じ依頼文が 2 回書かれています", "This request appears twice"));
            }
        }
        Ok(t)
    }

    fn list(&self, should_trigger: bool) -> &Vec<String> {
        if should_trigger { &self.should_trigger } else { &self.should_not_trigger }
    }

    fn list_mut(&mut self, should_trigger: bool) -> &mut Vec<String> {
        if should_trigger { &mut self.should_trigger } else { &mut self.should_not_trigger }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TestEdit {
    Add { prompt: String, should_trigger: bool },
    Remove { prompt: String },
    /// 期待する結果を反対にする
    Flip { prompt: String },
}

/// 依頼文を 1 件変えたファイルの内容を返す。コメントや並びは残す。`content` が空なら新しく作る。
pub fn edit_tests(content: &str, skill: &str, edit: &TestEdit) -> Result<String> {
    let base = if content.trim().is_empty() {
        format!("skill: {}\n", yaml_scalar(skill)?)
    } else {
        content.to_string()
    };
    let mut want = SkillTests::parse(&base)
        .context(tr("依頼文のファイルを読めません。先に直してください", "The requests file cannot be read. Fix it first"))?;
    let mut text = Some(base);
    let locate = |t: &SkillTests, prompt: &str| {
        LISTS
            .iter()
            .find_map(|(key, on)| t.list(*on).iter().position(|p| p.trim() == prompt.trim()).map(|i| (*key, *on, i)))
    };
    let (remove, add) = match edit {
        TestEdit::Add { prompt, should_trigger } => {
            let prompt = prompt.trim();
            if prompt.is_empty() {
                bail!("{}", tr("依頼文を入力してください", "Enter a request"));
            }
            if locate(&want, prompt).is_some() {
                bail!("{}: {prompt}", tr("同じ依頼文がすでにあります", "This request already exists"));
            }
            (None, Some((prompt.to_string(), *should_trigger)))
        }
        TestEdit::Remove { prompt } | TestEdit::Flip { prompt } => {
            let found = locate(&want, prompt)
                .with_context(|| format!("{}: {prompt}", tr("依頼文が見つかりません", "Request not found")))?;
            let flipped = matches!(edit, TestEdit::Flip { .. }).then(|| (prompt.trim().to_string(), !found.1));
            (Some(found), flipped)
        }
    };
    if let Some((key, on, i)) = remove {
        want.list_mut(on).remove(i);
        text = text.and_then(|t| remove_item(&t, key, i));
    }
    if let Some((prompt, on)) = add {
        let key = if on { LISTS[0].0 } else { LISTS[1].0 };
        text = text.and_then(|t| insert_item(&t, key, &prompt));
        want.list_mut(on).push(prompt);
    }
    // 行単位で直せない書き方（`[a, b]` など）なら、全体を書き直す
    match text.filter(|t| SkillTests::parse(t).is_ok_and(|got| got == want)) {
        Some(t) => Ok(t),
        None => Ok(serde_yaml::to_string(&want)?),
    }
}

fn yaml_scalar(text: &str) -> Result<String> {
    Ok(serde_yaml::to_string(text)?.trim_end().to_string())
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn quiet(line: &str) -> bool {
    let t = line.trim_start();
    t.is_empty() || t.starts_with('#')
}

/// 一覧 `key` のキーの行と、各項目の行の範囲。項目を 1 行ずつ並べていないなら `None`。
fn item_lines(lines: &[&str], key: &str) -> Option<(usize, Vec<Range<usize>>)> {
    let head = lines.iter().position(|l| l.strip_prefix(key).is_some_and(|r| r.starts_with(':')))?;
    if !quiet(&lines[head][key.len() + 1..]) {
        return None;
    }
    let mut items: Vec<Range<usize>> = Vec::new();
    let mut at = None;
    for (i, line) in lines.iter().enumerate().skip(head + 1).filter(|(_, l)| !quiet(l)) {
        let is_item = line.trim_start().starts_with("- ");
        match (at, items.last_mut()) {
            (None, _) if is_item => {
                at = Some(indent(line));
                items.push(i..i + 1);
            }
            (Some(k), _) if is_item && indent(line) == k => items.push(i..i + 1),
            (Some(k), Some(last)) if indent(line) > k => last.end = i + 1,
            _ => break,
        }
    }
    Some((head, items))
}

fn remove_item(text: &str, key: &str, index: usize) -> Option<String> {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let range = item_lines(&lines, key)?.1.get(index)?.clone();
    lines.drain(range);
    Some(lines.concat())
}

fn insert_item(text: &str, key: &str, prompt: &str) -> Option<String> {
    let mut text = text.to_string();
    if !text.ends_with('\n') {
        text.push('\n');
    }
    if !text.lines().any(|l| l.strip_prefix(key).is_some_and(|r| r.starts_with(':'))) {
        text.push_str(&format!("{key}:\n"));
    }
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let (head, items) = item_lines(&lines, key)?;
    let (at, pad) = items.last().map_or((head + 1, 2), |r| (r.end, indent(lines[r.start])));
    let item = format!("{}- {}\n", " ".repeat(pad), yaml_scalar(prompt).ok()?);
    Some(format!("{}{item}{}", lines[..at].concat(), lines[at..].concat()))
}

// ── AI に見せる一覧 ──

/// AI が Skill を選ぶときに見る 1 行。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ListedSkill {
    pub name: String,
    pub path: String,
    pub description: String,
}

/// 一覧に載る説明。`when_to_use` を続け、上限で切る。
fn listed_description(raw: &str) -> String {
    let doc = parse_frontmatter(raw);
    let text = |key: &str| doc.get_str(key).map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let main = text("description")
        .or_else(|| doc.body.lines().map(str::trim).find(|l| !l.is_empty()).map(String::from))
        .unwrap_or_default();
    let full = match text("when_to_use") {
        Some(when) => format!("{main} - {when}"),
        None => main,
    };
    full.chars().take(MAX_LISTED_CHARS).collect::<String>().replace('<', "&lt;").replace('>', "&gt;")
}

fn auto_off(raw: &str) -> bool {
    parse_frontmatter(raw).get_str("disable-model-invocation").is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
}

fn has_paths(raw: &str) -> bool {
    !parse_frontmatter(raw).get_string_list("paths").is_empty()
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(d, _)| d)
}

/// `.claude/skills` から読み込まれるか。別の場所を指すリンクが置かれている場合も含む。
fn in_claude_skills(root: &Path, s: &SkillBundle) -> bool {
    let folder = s.dir_path.rsplit('/').next().unwrap_or_default();
    parent(&s.dir_path) == CLAUDE_SKILLS
        || root
            .join(CLAUDE_SKILLS)
            .join(folder)
            .canonicalize()
            .is_ok_and(|p| root.join(&s.dir_path).canonicalize().is_ok_and(|d| d == p))
}

/// 一覧と、`target` が載らない理由。
fn listing(root: &Path, graph: &HarnessGraph, target: &SkillBundle) -> (Vec<ListedSkill>, Option<String>) {
    let settings: Value = read_inside(root, SETTINGS_PATH)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default();
    let visibility = |name: &str| settings["skillOverrides"][name].as_str().unwrap_or("on");
    let hidden = |name: &str| matches!(visibility(name), "off" | "user-invocable-only");
    let entry = |name: &str, path: &str, raw: &str| ListedSkill {
        name: name.into(),
        path: path.into(),
        description: if visibility(name) == "name-only" { String::new() } else { listed_description(raw) },
    };

    let why_hidden = if target.auto_invocation_disabled {
        Some(tr(
            "disable-model-invocation が true なので、AI には選ばれません",
            "disable-model-invocation is true, so the AI never chooses this skill",
        ))
    } else if hidden(&target.name) {
        Some(tr(
            "settings.json の skillOverrides で隠されているので、AI には選ばれません",
            "skillOverrides in settings.json hides this skill, so the AI never chooses it",
        ))
    } else {
        None
    };
    let siblings = parent(&target.dir_path);
    let claude = siblings.ends_with(CLAUDE_SKILLS) || in_claude_skills(root, target);
    let mut out: Vec<ListedSkill> = Vec::new();
    for s in &graph.skills {
        let mine = s.skill_md_path == target.skill_md_path;
        let loaded = parent(&s.dir_path) == siblings || (claude && in_claude_skills(root, s));
        // `paths` を持つ Skill は、一致するファイルを扱うまで一覧に載らない
        let shown = if mine {
            why_hidden.is_none()
        } else {
            loaded
                && s.name != target.name
                && !s.auto_invocation_disabled
                && !hidden(&s.name)
                && !has_paths(&s.raw_content)
        };
        if shown && !out.iter().any(|o| o.name == s.name) {
            out.push(entry(&s.name, &s.skill_md_path, &s.raw_content));
        }
    }
    // コマンドも Skill と同じ一覧に載る。同じ名前なら Skill が優先される
    for c in graph.commands.iter().filter(|_| claude) {
        let Some(rel) = c.rel_path.strip_prefix(CLAUDE_COMMANDS).and_then(|r| r.strip_suffix(".md")) else { continue };
        let name = rel.replace('/', ":");
        if name != target.name && !auto_off(&c.raw_content) && !hidden(&name) && !out.iter().any(|o| o.name == name) {
            out.push(entry(&name, &c.rel_path, &c.raw_content));
        }
    }
    (out, why_hidden.map(String::from))
}

// ── キーワードの一致 ──

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct KeywordHit {
    pub name: String,
    /// 依頼文と、名前か説明の両方にある語
    pub words: Vec<String>,
    /// 依頼文に Skill の名前がそのまま書かれている
    pub named: bool,
}

impl KeywordHit {
    /// 選ばれそうだと見なす目安。
    pub fn likely(&self) -> bool {
        self.named || self.words.len() >= 2
    }
}

/// どの説明にも現れ、選ぶ手がかりにならない語。
const STOP_WORDS: &[&str] = &[
    "a", "an", "and", "are", "as", "at", "be", "by", "can", "do", "for", "from", "how", "if", "in", "into", "is", "it",
    "its", "me", "my", "of", "on", "or", "our", "please", "that", "the", "then", "this", "to", "use", "used", "uses",
    "using", "want", "we", "what", "when", "where", "which", "will", "with", "you", "your",
];

#[derive(Clone, Copy, PartialEq)]
enum Script {
    Latin,
    Katakana,
    Kanji,
    Other,
}

fn script(c: char) -> Script {
    match c {
        'ァ'..='ヺ' | 'ー' => Script::Katakana,
        '一'..='鿿' | '々' => Script::Kanji,
        c if c.is_ascii_alphanumeric() => Script::Latin,
        // かなは助詞や語尾が多く、一致しても手がかりにならない
        _ => Script::Other,
    }
}

/// 日本語は空白で区切られないので、文字の種類が変わる場所で分ける。
fn runs(text: &str) -> Vec<(Script, String)> {
    let mut out: Vec<(Script, String)> = Vec::new();
    let mut last = Script::Other;
    for c in text.to_lowercase().chars() {
        let s = script(c);
        match out.last_mut() {
            Some((_, run)) if s == last && s != Script::Other => run.push(c),
            _ if s != Script::Other => out.push((s, c.to_string())),
            _ => {}
        }
        last = s;
    }
    out
}

/// `changes` と `change` のような語尾の違いをそろえる。
fn stem(word: &str) -> String {
    let cut = |end: &str, min: usize| word.strip_suffix(end).filter(|w| w.len() >= min);
    if let Some(w) = cut("ies", 3) {
        return format!("{w}y");
    }
    let base = cut("ing", 3).or_else(|| cut("ed", 3)).or_else(|| cut("es", 3));
    let base = base.or_else(|| cut("s", 3).filter(|w| !w.ends_with('s'))).unwrap_or(word);
    base.strip_suffix('e').filter(|w| w.len() >= 3).unwrap_or(base).to_string()
}

/// 依頼文と説明の両方に現れる語を調べる。1 語も一致しなければ `None`。
pub fn keyword_hit(name: &str, description: &str, prompt: &str) -> Option<KeywordHit> {
    let known = runs(&format!("{name} {description}"));
    let stems: BTreeSet<String> = known.iter().filter(|(s, _)| *s == Script::Latin).map(|(_, r)| stem(r)).collect();
    let mut words: Vec<String> = Vec::new();
    let mut add = |w: String| {
        if !words.iter().any(|x| stem(x) == stem(&w)) {
            words.push(w);
        }
    };
    for (kind, run) in runs(prompt) {
        match kind {
            Script::Latin if run.len() >= 2 && !STOP_WORDS.contains(&run.as_str()) && stems.contains(&stem(&run)) => add(run),
            Script::Katakana if run.chars().count() >= 2 && known.iter().any(|(k, r)| *k == kind && r.contains(&run)) => {
                add(run)
            }
            Script::Kanji => {
                // 「依頼文確認」のように続く語は、説明にもある 2 文字以上の並びごとに数える
                let chars: Vec<char> = run.chars().collect();
                let mut i = 0;
                while i + 2 <= chars.len() {
                    let found = (i + 2..=chars.len())
                        .rev()
                        .map(|j| chars[i..j].iter().collect::<String>())
                        .find(|part| known.iter().any(|(k, r)| *k == kind && r.contains(part)));
                    i += found.as_ref().map_or(1, |p| p.chars().count());
                    if let Some(p) = found {
                        add(p);
                    }
                }
            }
            _ => {}
        }
    }
    let named = {
        let (text, name) = (prompt.to_lowercase(), name.to_lowercase());
        let part = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
        !name.is_empty()
            && text.match_indices(&name).any(|(i, m)| {
                !part(text[..i].chars().next_back()) && !part(text[i + m.len()..].chars().next())
            })
    };
    (named || !words.is_empty()).then(|| KeywordHit { name: name.into(), words, named })
}

/// 依頼文から推測した候補。一致の強い順に並べる。
fn candidates(skills: &[ListedSkill], prompt: &str) -> Vec<KeywordHit> {
    let mut hits: Vec<KeywordHit> =
        skills.iter().filter_map(|s| keyword_hit(&s.name, &s.description, prompt)).collect();
    hits.sort_by_key(|h| std::cmp::Reverse((h.named, h.words.len())));
    hits
}

/// 依頼文によって本文まで読み込まれそうな Skill。Context Simulator が使う。
pub fn likely_hit(skill: &SkillBundle, prompt: &str) -> Option<KeywordHit> {
    let hit = keyword_hit(&skill.name, &listed_description(&skill.raw_content), prompt).filter(KeywordHit::likely)?;
    // 自動で選ばれない Skill は、利用者が `/name` と打ったときだけ読み込まれる
    let typed = prompt.trim_start().strip_prefix('/').is_some_and(|r| r.starts_with(&skill.name));
    (typed || !skill.auto_invocation_disabled).then_some(hit)
}

// ── 変更前後の比較 ──

#[derive(Debug, Clone, Serialize)]
pub struct RequestCase {
    pub prompt: String,
    pub should_trigger: bool,
    pub path: String,
    pub line: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct Side {
    /// 対象の Skill の名前
    pub name: String,
    /// 一覧の内容から作る値。同じなら、モデルの評価結果をそのまま使える
    pub fingerprint: String,
    pub skills: Vec<ListedSkill>,
    /// 対象が一覧に載らない理由
    pub hidden: Option<String>,
    /// 一覧に載る条件など、評価の結果を読むときの注意
    pub note: Option<String>,
    /// 依頼文ごとのキーワードの候補（`cases` と同じ並び）
    pub candidates: Vec<Vec<KeywordHit>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SkillChoice {
    pub name: String,
    pub path: String,
    pub cases: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct TriggerReport {
    pub repo_root: String,
    pub skills: Vec<SkillChoice>,
    /// 対象の `SKILL.md`。Skill が 1 つもなければ `None`
    pub skill: Option<String>,
    /// 依頼文を足すファイル。まだ無いこともある
    pub tests_path: String,
    pub cases: Vec<RequestCase>,
    pub errors: Vec<FileError>,
    /// 保存済みの内容。AI に見せる一覧が下書きと同じなら `None`
    pub before: Option<Side>,
    pub after: Option<Side>,
}

/// 依頼文を読み込み、保存済みの内容と、`plan`（エディタの下書き）を適用した内容でキーワードを照合する。
/// 開いているリポジトリには書き込まず、外部コマンドも起動しない。
pub fn build_report(repo_root: &Path, skill: Option<&str>, plan: Option<&TransactionPlan>) -> Result<TriggerReport> {
    let root = repo_root.canonicalize()?;
    let saved = scan_repository(&root)?;
    let draft = match plan {
        Some(plan) => {
            for c in &plan.changes {
                ensure_current(&root, c)?;
            }
            let must: Vec<String> = plan.changes.iter().map(|c| c.rel_path.clone()).collect();
            let keep = |rel: &str| !rel.starts_with(".harness/.snapshots/") && is_harness_file(rel);
            let copy = RepoCopy::create(&root, keep, &must)?;
            write_plan_into_checkout(copy.root(), plan, None)?;
            let graph = scan_repository(copy.root())?;
            Some((copy, graph))
        }
        None => None,
    };
    let (now_root, now) = draft.as_ref().map_or((root.as_path(), &saved), |(c, g)| (c.root(), g));

    let mut errors = Vec::new();
    let mut files: Vec<(String, String, SkillTests)> = Vec::new();
    for path in yaml_files(now_root, SKILL_TEST_DIR)? {
        let raw = read_inside(now_root, &path).map(Option::unwrap_or_default);
        match raw.and_then(|raw| SkillTests::parse(&raw).map(|t| (raw, t))) {
            Ok((raw, t)) => files.push((path, raw, t)),
            Err(e) => errors.push(FileError { path, message: format!("{e:#}") }),
        }
    }
    let count = |name: &str| {
        let mine = files.iter().filter(|(_, _, t)| t.skill == name);
        mine.map(|(_, _, t)| t.should_trigger.len() + t.should_not_trigger.len()).sum()
    };
    let mut skills: Vec<SkillChoice> = now
        .skills
        .iter()
        .map(|s| SkillChoice { name: s.name.clone(), path: s.skill_md_path.clone(), cases: count(&s.name) })
        .collect();
    skills.sort_by(|a, b| (&a.name, &a.path).cmp(&(&b.name, &b.path)));

    let find = |g: &HarnessGraph, path: &str| g.skills.iter().find(|s| s.skill_md_path == path).cloned();
    let target = skill
        .and_then(|p| find(now, p))
        .or_else(|| skills.first().and_then(|s| find(now, &s.path)));
    let mut report = TriggerReport {
        repo_root: root.to_string_lossy().into(),
        skills,
        skill: target.as_ref().map(|s| s.skill_md_path.clone()),
        tests_path: String::new(),
        cases: Vec::new(),
        errors,
        before: None,
        after: None,
    };
    let Some(target) = target else { return Ok(report) };
    let old = draft.as_ref().and_then(|_| find(&saved, &target.skill_md_path));

    // 名前を変えている途中でも、保存済みの名前で書いた依頼文を使う
    let names: Vec<&str> = std::iter::once(&target).chain(&old).map(|s| s.name.as_str()).collect();
    let mine: Vec<_> = files.iter().filter(|(_, _, t)| names.contains(&t.skill.as_str())).collect();
    for (path, raw, tests) in &mine {
        let lines: Vec<&str> = raw.lines().collect();
        for (key, should_trigger) in LISTS {
            let items = item_lines(&lines, key).map(|(_, items)| items).unwrap_or_default();
            for (i, prompt) in tests.list(should_trigger).iter().enumerate() {
                let line = items.get(i).map_or(1, |r| r.start + 1);
                report.cases.push(RequestCase { prompt: prompt.trim().into(), should_trigger, path: path.clone(), line });
            }
        }
    }
    report.cases.sort_by_key(|c| !c.should_trigger);
    report.tests_path = match mine.first() {
        Some((path, ..)) => path.clone(),
        None => (1..)
            .map(|n| if n == 1 { String::new() } else { format!("-{n}") })
            .map(|n| format!("{SKILL_TEST_DIR}/{}{n}.yaml", slugify_pattern(&target.name)))
            .find(|p| !files.iter().any(|(used, ..)| used == p))
            .context("no free file name")?,
    };

    let side = |root: &Path, graph: &HarnessGraph, target: &SkillBundle| {
        let (skills, hidden) = listing(root, graph, target);
        let seed: String = skills.iter().map(|s| format!("{}\0{}\0", s.name, s.description)).collect();
        Side {
            name: target.name.clone(),
            fingerprint: sha256_hex(seed.as_bytes()),
            candidates: report.cases.iter().map(|c| candidates(&skills, &c.prompt)).collect(),
            skills,
            hidden,
            note: has_paths(&target.raw_content).then(|| {
                tr(
                    "paths があるので、実際には一致するファイルを扱うまで候補に入りません",
                    "This skill sets paths, so it is only available after a matching file is used",
                )
                .into()
            }),
        }
    };
    let after = side(now_root, now, &target);
    let before = old.map(|s| side(&root, &saved, &s)).filter(|b| b.fingerprint != after.fingerprint);
    report.before = before;
    report.after = Some(after);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::{FileWrite, build_file_ops_plan};
    use std::fs;

    const DB: &str = ".claude/skills/db-migration/SKILL.md";
    const TESTS: &str = ".harness/skill-tests/db-migration.yaml";

    fn repo(files: &[(&str, &str)]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (p, c) in files {
            let full = dir.path().join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, c).unwrap();
        }
        dir
    }

    fn skill(name: &str, rest: &str) -> String {
        format!("---\nname: {name}\n{rest}\n---\n\n本文の先頭。\n")
    }

    fn hits(description: &str, prompt: &str) -> Vec<String> {
        keyword_hit("db-migration", description, prompt).map(|h| h.words).unwrap_or_default()
    }

    #[test]
    fn 日本語の依頼文も語に分けて照合する() {
        let ja = "データベースのスキーマにカラムを追加・変更するときに使う。";
        assert_eq!(hits(ja, "DBにカラムを追加して"), ["db", "カラム", "追加"]);
        assert_eq!(hits(ja, "マイグレーションをレビューして"), [""; 0]);
        // かなだけの一致や、よく使う語は数えない
        assert_eq!(hits("Use this when you add a column", "これをするとき use this"), [""; 0]);
        assert_eq!(hits("依頼文の確認", "依頼文確認方法"), ["依頼文", "確認"]);
    }

    #[test]
    fn 英語は語の単位で比べ_語尾の違いをそろえる() {
        let en = "Use when the database schema changes. Generates migrations.";
        assert_eq!(hits(en, "Change the databases, generating a migration"), ["change", "databases", "generating", "migration"]);
        // 語の途中だけの一致は数えない
        assert_eq!(hits("customer token", "to use custom"), [""; 0]);
        let named = |prompt| keyword_hit("release", "x", prompt).is_some_and(|h| h.named);
        assert!(named("release を使って") && !named("pre-release-notes を書いて"));
    }

    #[test]
    fn ai_に見せる一覧は_claude_code_の規則に従う() {
        let long = "長".repeat(MAX_LISTED_CHARS + 10);
        let dir = repo(&[
            (DB, &skill("db-migration", "description: 表を変える\nwhen_to_use: <列> の追加")),
            (".claude/skills/a/SKILL.md", &skill("a", &format!("description: {long}"))),
            (".claude/skills/b/SKILL.md", "---\nname: b\n---\n\n# 見出し\n"),
            (".claude/skills/manual/SKILL.md", &skill("manual", "description: x\ndisable-model-invocation: true")),
            (".claude/skills/scoped/SKILL.md", &skill("scoped", "description: x\npaths: [src/**]")),
            (".claude/skills/off/SKILL.md", &skill("off", "description: x")),
            (".claude/skills/short/SKILL.md", &skill("short", "description: x")),
            (".agents/skills/other/SKILL.md", &skill("other", "description: x")),
            (".claude/commands/git/ship.md", "---\ndescription: 出荷\n---\nx\n"),
            (".claude/commands/a.md", "同じ名前\n"),
            (SETTINGS_PATH, r#"{"skillOverrides":{"off":"off","short":"name-only"}}"#),
        ]);
        let r = build_report(dir.path(), Some(DB), None).unwrap();
        let side = r.after.unwrap();
        let of = |n: &str| side.skills.iter().find(|s| s.name == n).map(|s| s.description.as_str());
        let mut names: Vec<&str> = side.skills.iter().map(|s| s.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["a", "b", "db-migration", "git:ship", "short"]);
        assert_eq!(of("db-migration"), Some("表を変える - &lt;列&gt; の追加"));
        assert_eq!(of("a").unwrap().chars().count(), MAX_LISTED_CHARS);
        assert_eq!((of("b"), of("short"), of("git:ship")), (Some("# 見出し"), Some(""), Some("出荷")));

        for (path, name) in [(".claude/skills/manual/SKILL.md", "manual"), (".claude/skills/off/SKILL.md", "off")] {
            let side = build_report(dir.path(), Some(path), None).unwrap().after.unwrap();
            assert!(side.hidden.is_some() && !side.skills.iter().any(|s| s.name == name), "{name}");
        }
        // Codex 用の Skill には、Claude Code の Skill を混ぜない
        let side = build_report(dir.path(), Some(".agents/skills/other/SKILL.md"), None).unwrap().after.unwrap();
        assert_eq!(side.skills.len(), 1);
    }

    #[test]
    fn 下書きの説明と依頼文で_保存済みとの違いを比べる() {
        let tests = "skill: db-migration\nshould_trigger:\n  - カラムを追加して\nshould_not_trigger:\n  # 作業ではない\n  - マイグレーションをレビューして\n";
        let dir = repo(&[(DB, &skill("db-migration", "description: Changes tables")), (TESTS, tests)]);
        let saved = build_report(dir.path(), None, None).unwrap();
        assert!(saved.before.is_none());
        let lines: Vec<_> = saved.cases.iter().map(|c| (c.line, c.should_trigger)).collect();
        assert_eq!(lines, [(3, true), (6, false)]);

        let plan = |path: &str, content: &str| {
            let w = FileWrite { path: path.into(), content: content.into(), base: None };
            build_file_ops_plan(dir.path(), "t", "", &[w], &[]).unwrap()
        };
        let p = plan(DB, &skill("db-change", "description: カラムの追加に使う"));
        let r = build_report(dir.path(), Some(DB), Some(&p)).unwrap();
        let (before, after) = (r.before.unwrap(), r.after.unwrap());
        assert_eq!((before.name.as_str(), after.name.as_str()), ("db-migration", "db-change"));
        assert_eq!((before.candidates[0].len(), after.candidates[0][0].words.len()), (0, 2));
        assert_eq!((r.cases.len(), r.tests_path.as_str()), (2, TESTS));

        // 本文だけの変更では、AI に見せる一覧は変わらない
        let p = plan(DB, &(skill("db-migration", "description: Changes tables") + "追記\n"));
        assert!(build_report(dir.path(), Some(DB), Some(&p)).unwrap().before.is_none());
        let p = plan(TESTS, "skill: db-migration\nshould_triger: [x]\n");
        let r = build_report(dir.path(), Some(DB), Some(&p)).unwrap();
        assert_eq!((r.errors.len(), r.cases.len(), r.tests_path.as_str()), (1, 0, TESTS));
        fs::write(dir.path().join(TESTS), "x").unwrap();
        assert!(build_report(dir.path(), Some(DB), Some(&p)).is_err());
    }

    #[test]
    fn 依頼文を編集してもコメントと並びを残す() {
        let add = |p: &str, on| TestEdit::Add { prompt: p.into(), should_trigger: on };
        let edit = |text: &str, e: &TestEdit| edit_tests(text, "db", e).unwrap();
        let a = edit("", &add("列を足す: 今すぐ", true));
        assert_eq!(a, "skill: db\nshould_trigger:\n  - '列を足す: 今すぐ'\n");
        let b = edit(&a, &add("レビュー", false));
        let commented = b.replace("should_not_trigger:", "\n# 作業ではない\nshould_not_trigger:");
        let c = edit(&commented, &add("- 記号", true));
        assert_eq!(
            c,
            "skill: db\nshould_trigger:\n  - '列を足す: 今すぐ'\n  - '- 記号'\n\n# 作業ではない\nshould_not_trigger:\n  - レビュー\n"
        );
        let flipped = edit(&c, &TestEdit::Flip { prompt: "レビュー".into() });
        assert!(flipped.ends_with("  - '- 記号'\n  - レビュー\n\n# 作業ではない\nshould_not_trigger:\n"));
        let removed = edit(&flipped, &TestEdit::Remove { prompt: "列を足す: 今すぐ".into() });
        assert!(!removed.contains("今すぐ") && removed.contains("# 作業ではない"));

        let inline = edit("skill: db\nshould_trigger: [a, b]\n", &TestEdit::Flip { prompt: "a".into() });
        assert_eq!(SkillTests::parse(&inline).unwrap().should_not_trigger, ["a"]);
        assert!(edit_tests(&c, "db", &add(" レビュー ", true)).is_err());
        assert!(edit_tests("skill: [", "db", &add("x", true)).is_err());
    }
}
