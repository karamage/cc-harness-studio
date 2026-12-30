//! ハーネスの単体テスト（`.harness/tests/**/*.yaml`）。
//!
//! 模擬イベントに対して「どの Hook が呼ばれ、操作がどうなるか」を期待値として保存する。
//! このモジュールはテストの読み込みと `.claude/settings.json` の照合だけを行い、外部コマンドは起動しない。
//! Hook の実行は `hc_runtime::harness_test` が担う。
//!
//! 照合規則は Claude Code の Hook 仕様（<https://code.claude.com/docs/en/hooks>）に合わせる。
//! 静的に決められない条件（`if`、コマンド以外の Hook など）は推測せず「判定不能」にする。

use crate::i18n::{current_locale, tr};
use crate::ir::{HookStage, TransactionPlan};
use crate::sandbox::{build_single_file_plan, sha256_hex};
use crate::shell::sh_quote;
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::fs;
use std::path::Path;

pub const TEST_DIR: &str = ".harness/tests";
/// リポジトリで共有される設定だけを対象にし、手元と CI で同じ結果にする（`settings.local.json` は見ない）。
pub const SETTINGS_PATH: &str = ".claude/settings.json";

/// 模擬イベントに対する Hook の結果。複数の Hook が呼ばれたときは、後ろにあるものほど優先する。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// Hook が呼ばれない
    NotMatched,
    /// Hook が呼ばれ、操作を止めない
    Allowed,
    /// Hook が失敗した。期待値には使えない
    Error,
    /// 利用者に確認を求める（PreToolUse のみ）
    Ask,
    /// Hook が操作を止める。PostToolUse では、実行後に問題を知らせることを指す
    Blocked,
}

impl Outcome {
    pub fn label(self) -> &'static str {
        match self {
            Outcome::NotMatched => tr("対象外", "not matched"),
            Outcome::Allowed => tr("通過", "allowed"),
            Outcome::Error => tr("Hook の失敗", "hook error"),
            Outcome::Ask => tr("確認", "ask"),
            Outcome::Blocked => tr("拒否", "blocked"),
        }
    }
}

/// 模擬イベントの内容。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Given {
    pub stage: HookStage,
    /// ツール名（PreToolUse / PostToolUse）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// 対象パス。リポジトリからの相対パスで書く
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Bash などに渡すコマンド。文字列として渡すだけで実行はしない
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// `tool_input` に加える項目（`content` や MCP ツールの引数など）
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub input: Map<String, Value>,
    /// 依頼文（UserPromptSubmit）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    /// 開始の種類（SessionStart）。省略時は `startup`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// サブエージェント名（SubagentStop）
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expect {
    /// 検証する Hook のスクリプトのパス、またはコマンド全体。省略時は呼ばれる Hook をすべて検証する
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hook: Option<String>,
    pub result: Outcome,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestCase {
    pub name: String,
    pub given: Given,
    pub expect: Expect,
}

impl TestCase {
    /// 書かれていても使われない項目や、起こり得ない期待値を拒否する。
    /// 黙って無視すると、何も確かめていないテストが合格に見えてしまう。
    pub fn validate(&self) -> Result<()> {
        let g = &self.given;
        if self.name.trim().is_empty() {
            bail!("{}", tr("name が空です", "name is empty"));
        }
        let on_tool = matches!(g.stage, HookStage::PreToolUse | HookStage::PostToolUse);
        if on_tool && g.tool.as_deref().is_none_or(|t| t.trim().is_empty()) {
            bail!("{}", tr("given.tool が必要です", "given.tool is required"));
        }
        if g.stage == HookStage::SubagentStop && g.agent.is_none() {
            bail!("{}", tr("given.agent が必要です", "given.agent is required"));
        }
        let misplaced = [
            ("tool", g.tool.is_some() && !on_tool),
            ("target", g.target.is_some() && !on_tool),
            ("command", g.command.is_some() && !on_tool),
            ("input", !g.input.is_empty() && !on_tool),
            ("prompt", g.prompt.is_some() && g.stage != HookStage::UserPromptSubmit),
            ("source", g.source.is_some() && g.stage != HookStage::SessionStart),
            ("agent", g.agent.is_some() && g.stage != HookStage::SubagentStop),
        ];
        if let Some((key, _)) = misplaced.iter().find(|(_, bad)| *bad) {
            bail!(
                "given.{key}: {} {}",
                g.stage.as_str(),
                tr("では使えません", "does not use this field")
            );
        }
        let impossible = match self.expect.result {
            Outcome::Error => true,
            Outcome::Ask => g.stage != HookStage::PreToolUse,
            Outcome::Blocked => g.stage == HookStage::SessionStart,
            Outcome::NotMatched | Outcome::Allowed => false,
        };
        if impossible {
            bail!(
                "expect.result: {} {}",
                g.stage.as_str(),
                tr("では起こらない結果です", "cannot produce this result")
            );
        }
        Ok(())
    }
}

impl Given {
    /// matcher と比べる値。matcher を持たないイベントでは `None`。
    fn subject(&self) -> Option<&str> {
        match self.stage {
            HookStage::PreToolUse | HookStage::PostToolUse => self.tool.as_deref(),
            HookStage::SessionStart => Some(self.source.as_deref().unwrap_or("startup")),
            HookStage::SubagentStop => self.agent.as_deref(),
            HookStage::UserPromptSubmit | HookStage::Stop => None,
        }
    }

    /// Hook の標準入力に渡す JSON。ファイルのパスは本番と同じく絶対パスにする。
    pub fn payload(&self, root: &Path) -> Value {
        let mut v = json!({
            "session_id": "hc-studio-test",
            "transcript_path": "",
            "cwd": root.to_string_lossy(),
            "permission_mode": "default",
            "hook_event_name": self.stage.as_str(),
        });
        match self.stage {
            HookStage::PreToolUse | HookStage::PostToolUse => {
                let tool = self.tool.as_deref().unwrap_or_default();
                let mut input = self.input.clone();
                if let Some(t) = &self.target {
                    let key = match tool {
                        "NotebookEdit" => "notebook_path",
                        "Glob" | "Grep" => "path",
                        _ => "file_path",
                    };
                    input.insert(key.into(), json!(root.join(t).to_string_lossy()));
                }
                if let Some(c) = &self.command {
                    input.insert("command".into(), json!(c));
                }
                v["tool_name"] = json!(tool);
                v["tool_input"] = Value::Object(input);
                v["tool_use_id"] = json!("toolu_hc_studio_test");
                if self.stage == HookStage::PostToolUse {
                    v["tool_response"] = json!({});
                }
            }
            HookStage::UserPromptSubmit => v["prompt"] = json!(self.prompt.as_deref().unwrap_or_default()),
            HookStage::SessionStart => v["source"] = json!(self.subject()),
            HookStage::SubagentStop => {
                v["agent_type"] = json!(self.agent);
                v["stop_hook_active"] = json!(false);
            }
            HookStage::Stop => v["stop_hook_active"] = json!(false),
        }
        v
    }
}

// ── 設定の照合 ──

/// `settings.json` に書かれた Hook 1 件。
#[derive(Debug, Clone)]
struct HookEntry {
    stage: HookStage,
    matcher: String,
    /// `command` / `http` / `prompt` など
    kind: String,
    command: String,
    args: Vec<String>,
    condition: Option<String>,
    background: bool,
    line: usize,
}

#[derive(Debug, Clone, Default)]
struct HookSettings {
    hooks: Vec<HookEntry>,
    /// `disableAllHooks: true` が書かれた行
    disabled_line: Option<usize>,
}

fn parse_settings(raw: &str) -> Result<HookSettings> {
    let val: Value = serde_json::from_str(raw).with_context(|| {
        format!("{SETTINGS_PATH}: {}", tr("JSON として読めません", "invalid JSON"))
    })?;
    let line_at = |at: usize| raw[..at].matches('\n').count() + 1;
    let find = |needle: &str, from: usize| raw[from..].find(needle).map(|i| i + from);
    let mut out = HookSettings::default();
    if val["disableAllHooks"] == json!(true) {
        out.disabled_line = Some(find("\"disableAllHooks\"", 0).map_or(1, line_at));
    }
    let Some(stages) = val["hooks"].as_object() else { return Ok(out) };
    // キーは書かれた順に並ぶので、前から順に探せば同じコマンドが並んでいても行を取り違えない
    let mut cursor = find("\"hooks\"", 0).unwrap_or(0);
    for (name, groups) in stages {
        let Some(stage) = HookStage::from_str(name) else { continue };
        cursor = find(&format!("\"{name}\""), cursor).unwrap_or(cursor);
        for group in groups.as_array().into_iter().flatten() {
            let matcher = group["matcher"].as_str();
            let matcher_at = matcher.and_then(|_| find("\"matcher\"", cursor));
            for h in group["hooks"].as_array().into_iter().flatten() {
                let command = h["command"].as_str().unwrap_or_default().to_string();
                let quoted = Value::String(command.clone()).to_string();
                let command_at = find(&quoted, cursor);
                cursor = command_at.map_or(cursor, |at| at + quoted.len());
                out.hooks.push(HookEntry {
                    stage,
                    matcher: matcher.unwrap_or_default().to_string(),
                    kind: h["type"].as_str().unwrap_or("command").to_string(),
                    command,
                    args: h["args"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a.as_str().map(String::from))
                        .collect(),
                    condition: h["if"].as_str().map(String::from),
                    background: h["async"] == json!(true) || h["asyncRewake"] == json!(true),
                    line: line_at(matcher_at.or(command_at).unwrap_or(cursor)),
                });
            }
            cursor = cursor.max(matcher_at.unwrap_or(0));
        }
    }
    Ok(out)
}

/// コマンドの各語を、引用符と `$CLAUDE_PROJECT_DIR/` や `./` を除いたリポジトリ相対の表記で返す。
pub fn command_words(command: &str) -> Vec<String> {
    command
        .split_whitespace()
        .map(|w| normalize_ref(&w.replace(['"', '\''], "")))
        .filter(|w| !w.is_empty())
        .collect()
}

fn normalize_ref(raw: &str) -> String {
    let mut s = raw.trim();
    for prefix in ["${CLAUDE_PROJECT_DIR}/", "$CLAUDE_PROJECT_DIR/", "./"] {
        s = s.strip_prefix(prefix).unwrap_or(s);
    }
    s.to_string()
}

/// テストの `expect.hook` に書く名前。リポジトリ内のスクリプトを呼ぶならそのパス、そうでなければコマンド全体。
pub fn hook_reference(root: &Path, command: &str) -> String {
    command_words(command)
        .into_iter()
        .find(|w| w.contains('/') && !w.starts_with('/') && root.join(w).is_file())
        .unwrap_or_else(|| command.trim().to_string())
}

impl HookEntry {
    fn refers_to(&self, name: &str) -> bool {
        let want = normalize_ref(name);
        self.command.trim() == name.trim()
            || command_words(&self.command).contains(&want)
            || self.args.iter().any(|a| normalize_ref(a) == want)
    }

    /// `sh -c` に渡す形。`args` がある Hook はシェルを通さず起動されるので、展開されないよう引用符で囲む。
    fn shell_command(&self, root: &Path) -> String {
        if self.args.is_empty() {
            return self.command.clone();
        }
        let dir = root.to_string_lossy();
        std::iter::once(&self.command)
            .chain(&self.args)
            .map(|w| sh_quote(&w.replace("${CLAUDE_PROJECT_DIR}", &dir)))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// matcher が文字列の一覧として扱われるか（それ以外の文字を含むと正規表現になる）。
fn is_literal_matcher(m: &str) -> bool {
    m.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ' | ',' | '|'))
}

/// JavaScript の正規表現のうち Rust で読めないもの（先読みなど）は `Err` を返す。
fn matcher_fires(matcher: &str, subject: &str) -> Result<bool, regex::Error> {
    if matcher.is_empty() || matcher == "*" {
        return Ok(true);
    }
    if is_literal_matcher(matcher) {
        return Ok(matcher.split(['|', ',']).any(|m| m.trim() == subject));
    }
    Ok(Regex::new(matcher)?.is_match(subject))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchStatus {
    Matched,
    NotMatched,
    /// `expect.hook` に当たる Hook が設定にない
    Missing,
    /// 設定だけでは呼ばれるか決められない
    Undetermined,
}

#[derive(Debug, Clone, Serialize)]
pub struct MatchedHook {
    pub matcher: String,
    pub command: String,
    pub line: usize,
    /// バックグラウンドで動くため、操作を止められない
    pub background: bool,
    /// 実際に `sh -c` へ渡す文字列
    #[serde(skip)]
    pub shell_command: String,
}

/// 設定の照合結果。スクリプトの実行結果（`HookExecution`）とは分けて記録する。
#[derive(Debug, Clone, Serialize)]
pub struct Matching {
    pub status: MatchStatus,
    pub reason: String,
    /// `settings.json` の該当行
    pub line: Option<usize>,
    pub hooks: Vec<MatchedHook>,
}

fn match_case(root: &Path, settings: &HookSettings, case: &TestCase) -> Matching {
    let en = current_locale().is_en();
    let stage = case.given.stage;
    let done = |status, reason: String, line| Matching { status, reason, line, hooks: Vec::new() };
    let named = |h: &&HookEntry| case.expect.hook.as_deref().is_none_or(|n| h.refers_to(n));

    if let Some(name) = &case.expect.hook {
        if !settings.hooks.iter().any(|h| h.refers_to(name)) {
            let reason = if en {
                format!("No hook in {SETTINGS_PATH} calls {name}")
            } else {
                format!("{SETTINGS_PATH} に {name} を呼ぶ Hook がありません")
            };
            return done(MatchStatus::Missing, reason, None);
        }
    }
    if let Some(line) = settings.disabled_line {
        let reason = tr("disableAllHooks により、すべての Hook が無効です", "disableAllHooks turns every hook off");
        return done(MatchStatus::NotMatched, reason.into(), Some(line));
    }
    let candidates: Vec<&HookEntry> = settings.hooks.iter().filter(|h| h.stage == stage).filter(named).collect();
    let Some(first) = candidates.first() else {
        let other = case.expect.hook.as_ref().and_then(|_| settings.hooks.iter().find(named));
        let reason = match (other, en) {
            (Some(o), true) => format!("This hook is registered for {}, not {}", o.stage.as_str(), stage.as_str()),
            (Some(o), false) => format!("この Hook は {} ではなく {} に登録されています", stage.as_str(), o.stage.as_str()),
            (None, true) => format!("No hook is registered for {}", stage.as_str()),
            (None, false) => format!("{} に Hook が登録されていません", stage.as_str()),
        };
        return done(MatchStatus::NotMatched, reason, other.map(|o| o.line));
    };

    let subject = case.given.subject();
    let on_tool = matches!(stage, HookStage::PreToolUse | HookStage::PostToolUse);
    let mut hooks: Vec<MatchedHook> = Vec::new();
    for h in &candidates {
        let fires: Result<bool, regex::Error> = subject.map_or(Ok(true), |s| {
            // Monitor が起動するコマンドには、PreToolUse の Bash 向け Hook も呼ばれる
            let monitor = stage == HookStage::PreToolUse && s == "Monitor";
            Ok(matcher_fires(&h.matcher, s)? || (monitor && matcher_fires(&h.matcher, "Bash")?))
        });
        let unknown = match fires {
            Ok(false) => continue,
            // ツール以外のイベントで `if` を持つ Hook は呼ばれない
            Ok(true) if h.condition.is_some() && !on_tool => continue,
            Ok(true) => match (&h.condition, h.kind.as_str()) {
                (Some(c), _) if en => format!("The hook has a condition this tool cannot evaluate: if = {c}"),
                (Some(c), _) => format!("Hook の if 条件「{c}」は、ここでは判定できません"),
                (None, "command") => {
                    let shell_command = h.shell_command(root);
                    // 同じ Hook が複数あっても 1 回だけ呼ばれる
                    if !hooks.iter().any(|m| m.shell_command == shell_command) {
                        hooks.push(MatchedHook {
                            matcher: h.matcher.clone(),
                            command: h.command.clone(),
                            line: h.line,
                            background: h.background,
                            shell_command,
                        });
                    }
                    continue;
                }
                (None, kind) if en => format!("Hooks of type {kind} cannot be tested here"),
                (None, kind) => format!("type が {kind} の Hook は、ここでは検証できません"),
            },
            Err(_) if en => format!("The matcher \"{}\" uses a regular expression that cannot be read here", h.matcher),
            Err(_) => format!("matcher「{}」の正規表現は、ここでは判定できません", h.matcher),
        };
        let hint = if case.expect.hook.is_some() {
            ""
        } else {
            tr("。expect.hook で検証する Hook を絞れます", ". Use expect.hook to pick the hook to test")
        };
        return done(MatchStatus::Undetermined, format!("{unknown}{hint}"), Some(h.line));
    }

    let subject = subject.unwrap_or_default();
    let quoted = |ms: Vec<&str>| {
        let mut ms: Vec<String> = ms
            .into_iter()
            .map(|m| if m.is_empty() { "*" } else { m })
            .map(|m| if en { format!("\"{m}\"") } else { format!("「{m}」") })
            .collect();
        ms.dedup();
        ms.join(if en { ", " } else { "" })
    };
    if hooks.is_empty() {
        let list = quoted(candidates.iter().map(|h| h.matcher.as_str()).collect());
        let literal = candidates.iter().all(|h| is_literal_matcher(&h.matcher));
        let reason = match (candidates.iter().any(|h| h.condition.is_some() && !on_tool), literal, en) {
            (true, _, true) => format!("Hooks with an if condition never run on {}", stage.as_str()),
            (true, _, false) => format!("if 条件を持つ Hook は {} では呼ばれません", stage.as_str()),
            (_, _, true) => format!("The {} matcher {list} does not include {subject}", stage.as_str()),
            (_, true, false) => format!("{} の matcher{list}に {subject} が含まれていません", stage.as_str()),
            (_, false, false) => format!("{} の matcher{list}は {subject} に一致しません", stage.as_str()),
        };
        return done(MatchStatus::NotMatched, reason, Some(first.line));
    }
    let list = quoted(hooks.iter().map(|h| h.matcher.as_str()).collect());
    let reason = match (case.given.subject().is_some(), en) {
        (true, true) => format!("The {} matcher {list} matches {subject}", stage.as_str()),
        (true, false) => format!("{} の matcher{list}が {subject} に一致します", stage.as_str()),
        (false, true) => format!("Hooks for {} always run", stage.as_str()),
        (false, false) => format!("{} の Hook は常に呼ばれます", stage.as_str()),
    };
    Matching { status: MatchStatus::Matched, reason, line: Some(hooks[0].line), hooks }
}

// ── 判定 ──

/// Hook を 1 回実行した記録。
#[derive(Debug, Clone, Serialize)]
pub struct HookExecution {
    pub command: String,
    pub outcome: Outcome,
    pub reason: String,
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseStatus {
    Passed,
    Failed,
    /// 設定は一致したが、Hook をまだ実行していない。合格には数えない
    NotRun,
    /// この道具では結果を決められない。合格には数えない
    Undetermined,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaseReport {
    pub id: String,
    pub path: String,
    pub line: usize,
    #[serde(flatten)]
    pub case: TestCase,
    pub status: CaseStatus,
    pub actual: Option<Outcome>,
    pub reason: String,
    pub matching: Matching,
    pub executions: Vec<HookExecution>,
}

impl CaseReport {
    /// 合否を決めるために Hook の実行が要るか。
    pub fn needs_execution(&self) -> bool {
        self.matching.status == MatchStatus::Matched && self.case.expect.result != Outcome::NotMatched
    }

    /// 照合と実行の記録から合否を決め直す。
    pub fn judge(&mut self) {
        let expected = self.case.expect.result;
        let worst = self.executions.iter().max_by_key(|e| e.outcome);
        let (status, actual, reason) = match self.matching.status {
            MatchStatus::Undetermined => (CaseStatus::Undetermined, None, self.matching.reason.clone()),
            MatchStatus::Missing => (CaseStatus::Failed, None, self.matching.reason.clone()),
            MatchStatus::NotMatched => (
                if expected == Outcome::NotMatched { CaseStatus::Passed } else { CaseStatus::Failed },
                Some(Outcome::NotMatched),
                self.matching.reason.clone(),
            ),
            MatchStatus::Matched if expected == Outcome::NotMatched => {
                (CaseStatus::Failed, None, self.matching.reason.clone())
            }
            MatchStatus::Matched => match worst {
                None => (
                    CaseStatus::NotRun,
                    None,
                    tr("Hook のコマンドをまだ実行していません", "The hook command has not been run yet").into(),
                ),
                Some(e) => (
                    if e.outcome == expected { CaseStatus::Passed } else { CaseStatus::Failed },
                    Some(e.outcome),
                    e.reason.clone(),
                ),
            },
        };
        self.status = status;
        self.actual = actual;
        self.reason = reason;
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FileError {
    pub path: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct TestReport {
    pub repo_root: String,
    pub settings_path: &'static str,
    /// テスト・設定・Hook のスクリプトの内容から作る値。変わったら、前の実行結果は使えない
    pub fingerprint: String,
    pub cases: Vec<CaseReport>,
    /// 読めなかったテストや設定。1 件でもあれば全体を合格にしない
    pub errors: Vec<FileError>,
}

impl TestReport {
    pub fn count(&self, status: CaseStatus) -> usize {
        self.cases.iter().filter(|c| c.status == status).count()
    }
}

/// テストを読み込み、保存済みの設定と照合する。外部コマンドは起動しない。
pub fn build_report(repo_root: &Path) -> Result<TestReport> {
    let root = repo_root
        .canonicalize()
        .with_context(|| format!("リポジトリが開けません: {}", repo_root.display()))?;
    let mut errors = Vec::new();
    let raw_settings = match read_inside(&root, SETTINGS_PATH) {
        Ok(raw) => raw.unwrap_or_else(|| "{}".into()),
        Err(e) => {
            errors.push(FileError { path: SETTINGS_PATH.into(), message: format!("{e:#}") });
            "{}".into()
        }
    };
    let settings = parse_settings(&raw_settings).unwrap_or_else(|e| {
        errors.push(FileError { path: SETTINGS_PATH.into(), message: format!("{e:#}") });
        HookSettings::default()
    });
    // 設定が読めないときに「Hook が呼ばれない」と判定すると、対象外を期待するテストが合格してしまう
    let settings_error = errors.first().map(|e| e.message.clone());

    let mut seed = raw_settings;
    let mut cases = Vec::new();
    for path in test_files(&root)? {
        let parsed = read_inside(&root, &path).and_then(|raw| {
            let raw = raw.unwrap_or_default();
            seed.push_str(&format!("\0{path}\0{raw}"));
            parse_cases(&raw)
        });
        match parsed {
            Ok(list) => {
                for (i, (line, case)) in list.into_iter().enumerate() {
                    let matching = match &settings_error {
                        Some(e) => Matching {
                            status: MatchStatus::Undetermined,
                            reason: e.clone(),
                            line: None,
                            hooks: Vec::new(),
                        },
                        None => match_case(&root, &settings, &case),
                    };
                    let mut report = CaseReport {
                        id: format!("{path}#{i}"),
                        path: path.clone(),
                        line,
                        case,
                        status: CaseStatus::NotRun,
                        actual: None,
                        reason: String::new(),
                        matching,
                        executions: Vec::new(),
                    };
                    report.judge();
                    cases.push(report);
                }
            }
            Err(e) => errors.push(FileError { path, message: format!("{e:#}") }),
        }
    }
    for h in &settings.hooks {
        for word in command_words(&h.command).into_iter().chain(h.args.iter().map(|a| normalize_ref(a))) {
            if let Ok(Some(script)) = read_inside(&root, &word) {
                seed.push_str(&format!("\0{word}\0{script}"));
            }
        }
    }
    Ok(TestReport {
        repo_root: root.to_string_lossy().into(),
        settings_path: SETTINGS_PATH,
        fingerprint: sha256_hex(seed.as_bytes()),
        cases,
        errors,
    })
}

/// 設定の Hook が呼ぶ、リポジトリ内のファイル（依存パッケージは除く）。
pub(crate) fn script_refs(root: &Path, raw_settings: &str) -> Vec<String> {
    let hooks = parse_settings(raw_settings).unwrap_or_default().hooks;
    hooks
        .iter()
        .flat_map(|h| command_words(&h.command).into_iter().chain(h.args.iter().map(|a| normalize_ref(a))))
        .filter(|w| !w.starts_with('/') && !w.starts_with("node_modules/") && root.join(w).is_file())
        .collect()
}

/// リポジトリ内の通常ファイルを読む。無ければ `None`、リンクなどでリポジトリの外に出るなら失敗する。
pub(crate) fn read_inside(root: &Path, rel: &str) -> Result<Option<String>> {
    let full = root.join(rel);
    if !full.is_file() {
        return Ok(None);
    }
    if !full.canonicalize()?.starts_with(root) {
        bail!("{rel}: {}", tr("リポジトリの外を指しています", "points outside the repository"));
    }
    Ok(Some(fs::read_to_string(&full)?))
}

pub(crate) fn test_files(root: &Path) -> Result<Vec<String>> {
    yaml_files(root, TEST_DIR)
}

/// `dir` 以下の YAML ファイル。
pub(crate) fn yaml_files(root: &Path, dir: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut dirs = vec![root.join(dir)];
    while let Some(dir) = dirs.pop() {
        if !dir.is_dir() || !dir.canonicalize()?.starts_with(root) {
            continue;
        }
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "yaml" || e == "yml") {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    out.sort();
    Ok(out)
}

/// 1 ファイルに 1 件、または一覧で複数件を書ける。先頭の行番号と組にして返す。
fn parse_cases(raw: &str) -> Result<Vec<(usize, TestCase)>> {
    let is_list = serde_yaml::from_str::<serde_yaml::Value>(raw)?.is_sequence();
    let cases = if is_list {
        let list: Vec<TestCase> = serde_yaml::from_str(raw)?;
        let starts = list_item_lines(raw);
        list.into_iter()
            .enumerate()
            .map(|(i, c)| (starts.get(i).copied().unwrap_or(1), c))
            .collect()
    } else {
        vec![(1, serde_yaml::from_str(raw)?)]
    };
    if cases.is_empty() {
        bail!("{}", tr("テストが書かれていません", "no test cases"));
    }
    for (line, c) in &cases {
        c.validate()
            .with_context(|| if current_locale().is_en() { format!("line {line}") } else { format!("{line} 行目") })?;
    }
    Ok(cases)
}

fn list_item_lines(raw: &str) -> Vec<usize> {
    let item = |l: &str| {
        let body = l.trim_start();
        (body == "-" || body.starts_with("- ")).then(|| l.len() - body.len())
    };
    let indent = raw.lines().find_map(item);
    raw.lines()
        .enumerate()
        .filter(|(_, l)| indent.is_some() && item(l) == indent)
        .map(|(i, _)| i + 1)
        .collect()
}

/// まだ使われていないテストファイルのパス。
pub(crate) fn free_test_path(repo_root: &Path, slug: &str) -> Result<String> {
    (1..)
        .map(|n| if n == 1 { format!("{TEST_DIR}/{slug}.yaml") } else { format!("{TEST_DIR}/{slug}-{n}.yaml") })
        .find(|p| fs::symlink_metadata(repo_root.join(p)).is_err())
        .context("no free file name")
}

/// テストを新しいファイルとして追加する変更案を作る。
pub fn build_add_case_plan(repo_root: &Path, case: &TestCase) -> Result<TransactionPlan> {
    case.validate()?;
    let result = serde_json::to_value(case.expect.result)?;
    let slug: String = [
        case.given.stage.as_str(),
        case.given.subject().unwrap_or_default(),
        result.as_str().unwrap_or_default(),
    ]
    .iter()
    .filter(|s| !s.is_empty())
    .map(|s| s.to_ascii_lowercase().replace(|c: char| !c.is_ascii_alphanumeric(), "-"))
    .collect::<Vec<_>>()
    .join("-");
    let path = free_test_path(repo_root, &slug)?;
    let title = format!("{}: {}", tr("ハーネステストを追加", "Add harness test"), case.name);
    build_single_file_plan(repo_root, &path, serde_yaml::to_string(case)?, title)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOOK: &str = ".harness/hooks/guard.sh";

    fn case(tool: &str, result: &str) -> String {
        format!(
            "name: t\ngiven:\n  stage: PreToolUse\n  tool: {tool}\n  target: gen/a.sql\nexpect:\n  hook: {HOOK}\n  result: {result}\n"
        )
    }

    fn settings(matcher: &str) -> String {
        format!(
            "{{\n  \"hooks\": {{\n    \"PreToolUse\": [\n      {{\n        \"matcher\": {},\n        \"hooks\": [{{ \"type\": \"command\", \"command\": \"sh {HOOK}\" }}]\n      }}\n    ]\n  }}\n}}\n",
            json!(matcher)
        )
    }

    fn report(settings: &str, files: &[(&str, &str)]) -> TestReport {
        let dir = tempfile::tempdir().unwrap();
        for (p, c) in files.iter().chain(&[(SETTINGS_PATH, settings)]) {
            let full = dir.path().join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, c).unwrap();
        }
        build_report(dir.path()).unwrap()
    }

    fn one(settings: &str, case: &str) -> CaseReport {
        let mut r = report(settings, &[(".harness/tests/a.yaml", case)]);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        r.cases.remove(0)
    }

    #[test]
    fn matcher_は公式の規則で照合する() {
        for (m, tool, want) in [
            ("", "Edit", true),
            ("*", "Edit", true),
            ("Edit|Write", "Write", true),
            ("Edit, Write", "Write", true),
            // 文字だけの matcher は完全一致。正規表現として扱うと NotebookEdit まで拾ってしまう
            ("Edit", "NotebookEdit", false),
            ("edit", "Edit", false),
            ("Edit.*", "NotebookEdit", true),
            ("^Edit$", "NotebookEdit", false),
            ("mcp__db__.*", "mcp__db__query", true),
        ] {
            assert_eq!(matcher_fires(m, tool).unwrap(), want, "{m} / {tool}");
        }
    }

    #[test]
    fn 外した_matcher_を実行せずに見つけ_行を示す() {
        let c = one(&settings("Edit|MultiEdit"), &case("Write", "blocked"));
        assert_eq!(c.status, CaseStatus::Failed);
        assert_eq!(c.actual, Some(Outcome::NotMatched));
        assert_eq!(c.matching.line, Some(5));
        assert_eq!(c.reason, "PreToolUse の matcher「Edit|MultiEdit」に Write が含まれていません");
    }

    #[test]
    fn 一致しただけでは合格にしない() {
        for result in ["blocked", "allowed"] {
            let c = one(&settings("Edit|Write"), &case("Write", result));
            assert_eq!(c.status, CaseStatus::NotRun);
            assert!(c.needs_execution());
        }
        // 対象外を期待するテストは、照合だけで決まる
        let c = one(&settings("Edit|Write"), &case("Write", "not_matched"));
        assert_eq!(c.status, CaseStatus::Failed);
        assert!(!c.needs_execution());
        assert_eq!(one(&settings("Edit"), &case("Write", "not_matched")).status, CaseStatus::Passed);
    }

    #[test]
    fn 設定にない_hook_は対象外を期待していても失敗する() {
        let c = one("{}", &case("Write", "not_matched"));
        assert_eq!((c.status, c.matching.status), (CaseStatus::Failed, MatchStatus::Missing));
    }

    #[test]
    fn 決められない条件は判定不能にする() {
        let cond = settings("Edit").replace("\"type\"", "\"if\": \"Edit(*.sql)\", \"type\"");
        let kind = settings("Edit").replace("\"type\": \"command\"", "\"type\": \"http\"");
        for s in [cond, kind, settings("^(?!Read).*$")] {
            assert_eq!(one(&s, &case("Edit", "blocked")).status, CaseStatus::Undetermined, "{s}");
        }
    }

    #[test]
    fn 無効化された設定では呼ばれない() {
        let s = settings("Edit").replacen('{', "{\n  \"disableAllHooks\": true,", 1);
        let c = one(&s, &case("Edit", "blocked"));
        assert_eq!((c.status, c.matching.line), (CaseStatus::Failed, Some(2)));
    }

    #[test]
    fn 壊れた設定では何も合格にしない() {
        let r = report("{ broken", &[(".harness/tests/a.yaml", &case("Read", "not_matched"))]);
        assert_eq!(r.errors[0].path, SETTINGS_PATH);
        assert_eq!(r.cases[0].status, CaseStatus::Undetermined);
    }

    #[test]
    fn 書き間違いや使われない項目はエラーにする() {
        for (from, to) in [
            ("tool: Write", "tol: Write"),
            ("  tool: Write\n", ""),
            ("target: gen/a.sql", "prompt: hi"),
            ("result: blocked", "result: error"),
            ("result: blocked", "result: denied"),
            ("PreToolUse", "SessionStart"),
        ] {
            let text = case("Write", "blocked").replace(from, to);
            let r = report(&settings("Edit"), &[(".harness/tests/a.yaml", &text)]);
            assert_eq!((r.cases.len(), r.errors.len()), (0, 1), "{text}");
        }
    }

    #[test]
    fn 一覧で書いた各ケースの行番号() {
        let raw = "# 対で登録する\n- name: a\n  given: { stage: Stop }\n  expect:\n    result: allowed\n\n- name: b\n  given:\n    stage: Stop\n  expect: { result: blocked }\n";
        let lines: Vec<usize> = parse_cases(raw).unwrap().into_iter().map(|(l, _)| l).collect();
        assert_eq!(lines, [2, 7]);
    }

    #[test]
    fn hook_はスクリプトのパスで探せる() {
        for command in [
            "sh .harness/hooks/guard.sh",
            "\"$CLAUDE_PROJECT_DIR\"/.harness/hooks/guard.sh --strict",
            "sh ./.harness/hooks/guard.sh",
        ] {
            let s = settings("Edit").replace(&format!("\"sh {HOOK}\""), &json!(command).to_string());
            assert_eq!(one(&s, &case("Edit", "blocked")).matching.status, MatchStatus::Matched, "{command}");
        }
    }

    #[test]
    fn ファイルのパスは絶対パスで渡す() {
        let c = one(&settings("Edit"), &case("Edit", "blocked"));
        let p = c.case.given.payload(Path::new("/repo"));
        assert_eq!(p["tool_input"]["file_path"], "/repo/gen/a.sql");
        assert_eq!(p["hook_event_name"], "PreToolUse");
    }

    #[test]
    fn 保存した案は同じ内容で読み直せて_既存のテストを上書きしない() {
        let dir = tempfile::tempdir().unwrap();
        let (_, mut c) = parse_cases(&case("Write", "blocked")).unwrap().remove(0);
        c.name = "生成SQL: \"Write\" を拒否 # 1".into();
        let plan = build_add_case_plan(dir.path(), &c).unwrap();
        assert_eq!(plan.changes[0].rel_path, ".harness/tests/pretooluse-write-blocked.yaml");
        assert_eq!(parse_cases(&plan.changes[0].new_content).unwrap(), [(1, c.clone())]);
        crate::sandbox::apply_transaction(dir.path(), &plan, None).unwrap();
        let next = build_add_case_plan(dir.path(), &c).unwrap();
        assert_eq!(next.changes[0].rel_path, ".harness/tests/pretooluse-write-blocked-2.yaml");
    }

    #[test]
    fn スクリプトが変わったら前の実行結果を使わない() {
        let t = case("Edit", "blocked");
        let print = |script: &str| {
            report(&settings("Edit"), &[(".harness/tests/a.yaml", &t), (HOOK, script)]).fingerprint
        };
        assert_eq!(print("exit 2"), print("exit 2"));
        assert_ne!(print("exit 2"), print("exit 0"));
    }
}
