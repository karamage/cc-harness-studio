//! 変更案の「挙動の差分」（保存済みの内容と、変更案を適用した内容の比較）。
//!
//! 両方の一時的な写しに同じテストを当て、結果が変わる操作を求める。開いているリポジトリには書き込まない。
//! このモジュールは設定の照合と静的な比較だけを行う。Hook の実行は `hc_runtime::harness_test` が、
//! ここで作った `before` / `after` の写しの中で行う。

use crate::files::classify;
use crate::harness_test::{
    CaseReport, CaseStatus, MatchStatus, Outcome, SETTINGS_PATH, TEST_DIR, TestReport, build_report, script_refs,
    test_files,
};
use crate::i18n::tr;
use crate::ir::{AgentRole, ContextScope, HarnessGraph, PlannedFileChange, SkillBundle, TransactionPlan};
use crate::repo_copy::RepoCopy;
use crate::sandbox::{is_allowed_path, sha256_hex, write_plan_into_checkout};
use crate::scan::{logical_scope_dir, scan_repository};
use crate::simulator::simulate_context_stack;
use anyhow::{Context, Result, bail};
use regex::Regex;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// 写しに何を複製するか。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CopyScope {
    /// ハーネスのファイルだけ（照合と静的な比較に足りる）
    Harness,
    /// 除外されていないすべてのファイル（Hook を実行するとき）
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseChange {
    Changed,
    Unchanged,
    /// Hook を実行するまで、変わるかどうか分からない。「変わらない」には数えない
    NotRun,
    Undetermined,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaseDiff {
    pub id: String,
    pub change: CaseChange,
    pub before: CaseReport,
    pub after: CaseReport,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffError {
    pub path: String,
    pub message: String,
    /// 変更案を適用した後の内容で起きるか（`false` なら保存済みの内容だけの問題）
    pub in_draft: bool,
}

/// 追加は `before` が、削除は `after` が `None` になる。
#[derive(Debug, Clone, Serialize)]
pub struct Change<T> {
    pub path: String,
    pub name: String,
    pub before: Option<T>,
    pub after: Option<T>,
}

/// AI が Skill を選ぶときに見る情報。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SkillTrigger {
    pub description: String,
    pub auto: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AgentTools {
    /// `None` は制限なし
    pub tools: Option<Vec<String>>,
    pub disallowed: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PermissionChange {
    /// `allow` / `ask` / `deny`
    pub list: &'static str,
    pub rule: String,
    pub added: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LayerChange {
    pub path: String,
    pub before: Option<usize>,
    pub after: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextChange {
    /// 対象のパス（`packages/api/` やルールの glob）。空なら、どの作業でも常に読み込む分
    pub scopes: Vec<String>,
    pub before: usize,
    pub after: usize,
    pub layers: Vec<LayerChange>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BehaviorDiff {
    pub repo_root: String,
    pub settings_path: &'static str,
    /// 変わったら、前の実行結果は使えない
    pub fingerprint: String,
    pub cases: Vec<CaseDiff>,
    /// 変更案で無くなる、または条件が書き換わる保存済みテストの名前
    pub dropped_tests: Vec<String>,
    pub errors: Vec<DiffError>,
    pub contexts: Vec<ContextChange>,
    pub skills: Vec<Change<SkillTrigger>>,
    pub agents: Vec<Change<AgentTools>>,
    pub permissions: Vec<PermissionChange>,
}

/// 比較の途中の状態。Hook を実行するなら `before` と `after` に対して行い、最後に `finish` を呼ぶ。
/// これを破棄すると写しも消える。
pub struct Comparison {
    copies: [RepoCopy; 2],
    pub before: TestReport,
    pub after: TestReport,
    diff: BehaviorDiff,
}

impl Comparison {
    /// 変更案を写しに書き、照合と静的な比較まで行う。Hook のコマンドは起動しない。
    pub fn prepare(repo_root: &Path, plan: &TransactionPlan, scope: CopyScope) -> Result<Self> {
        let root = repo_root
            .canonicalize()
            .with_context(|| format!("リポジトリが開けません: {}", repo_root.display()))?;
        for c in &plan.changes {
            ensure_current(&root, c)?;
        }
        let saved_settings = fs::read_to_string(root.join(SETTINGS_PATH)).unwrap_or_default();
        let draft_settings = plan.changes.iter().find(|c| c.rel_path == SETTINGS_PATH);
        let mut must = vec![SETTINGS_PATH.to_string()];
        must.extend(test_files(&root)?);
        must.extend(script_refs(&root, &saved_settings));
        must.extend(draft_settings.map(|c| script_refs(&root, &c.new_content)).unwrap_or_default());
        must.extend(plan.changes.iter().map(|c| c.rel_path.clone()));
        let keep = |rel: &str| {
            !rel.starts_with(".harness/.snapshots/") && (scope == CopyScope::All || is_harness_file(rel))
        };

        let (before, after) = std::thread::scope(|s| {
            let before = s.spawn(|| RepoCopy::create(&root, keep, &must));
            let after = RepoCopy::create(&root, keep, &must);
            (before.join().expect("copy thread panicked"), after)
        });
        let (before, after) = (before?, after?);
        // 比べたいのは設定の違いなので、テストは変更後のものを両方に当てる
        let tests: Vec<String> = plan
            .changes
            .iter()
            .filter(|c| c.rel_path.starts_with(&format!("{TEST_DIR}/")))
            .map(|c| c.rel_path.clone())
            .collect();
        if !tests.is_empty() {
            write_plan_into_checkout(before.root(), plan, Some(&tests))?;
        }
        write_plan_into_checkout(after.root(), plan, None)?;

        let reports = [&before, &after].map(|c| report_in(c, &root));
        let [before_report, after_report] = reports;
        let (before_report, after_report) = (before_report?, after_report?);
        let graphs = (scan_repository(before.root())?, scan_repository(after.root())?);

        let mut seed = format!("{}\0{}", before_report.fingerprint, after_report.fingerprint);
        for c in &plan.changes {
            seed.push_str(&format!("\0{}\0{:?}\0{}", c.rel_path, c.operation, c.new_content));
        }
        let saved = build_report(&root)?;
        let kept = |c: &CaseReport| {
            after_report.cases.iter().any(|a| a.case.given == c.case.given && a.case.expect == c.case.expect)
        };
        let diff = BehaviorDiff {
            repo_root: root.to_string_lossy().into(),
            settings_path: SETTINGS_PATH,
            fingerprint: sha256_hex(seed.as_bytes()),
            cases: Vec::new(),
            dropped_tests: saved.cases.iter().filter(|c| !kept(c)).map(|c| c.case.name.clone()).collect(),
            errors: errors(&before_report, &after_report),
            contexts: context_changes(&graphs.0, &graphs.1),
            skills: skill_changes(&graphs.0, &graphs.1),
            agents: agent_changes(&graphs.0, &graphs.1),
            permissions: permission_changes(&graphs.0, &graphs.1),
        };
        Ok(Self { copies: [before, after], before: before_report, after: after_report, diff })
    }

    /// 実行の記録も含めて、ケースごとの違いをまとめる。
    pub fn finish(self) -> BehaviorDiff {
        let Self { copies, before, after, mut diff } = self;
        // 同じテストファイルを当てているので、並びも ID も両方で同じになる
        diff.cases = before
            .cases
            .into_iter()
            .zip(after.cases)
            .map(|(mut before, mut after)| {
                show_original_paths(&mut before, &copies[0], &diff.repo_root);
                show_original_paths(&mut after, &copies[1], &diff.repo_root);
                CaseDiff { id: after.id.clone(), change: classify_case(&before, &after), before, after }
            })
            .collect();
        diff
    }
}

pub(crate) fn is_harness_file(rel: &str) -> bool {
    is_allowed_path(rel) || classify(rel).is_some() || rel.ends_with(".md")
}

/// 変更案を適用する前と後の、どの作業でも常に読み込む推定トークン数。
pub fn always_on_tokens(repo_root: &Path, plan: &TransactionPlan) -> Result<(usize, usize)> {
    let must: Vec<String> = plan.changes.iter().map(|c| c.rel_path.clone()).collect();
    let keep = |rel: &str| !rel.starts_with(".harness/.snapshots/") && is_harness_file(rel);
    let after = RepoCopy::create(repo_root, keep, &must)?;
    write_plan_into_checkout(after.root(), plan, None)?;
    let count = |root: &Path| Ok::<_, anyhow::Error>(simulate_context_stack(&scan_repository(root)?, "", "").total_tokens);
    Ok((count(repo_root)?, count(after.root())?))
}

/// 差分を作った後にファイルが変わっていたら、古い内容どうしを比べることになるので中止する。
pub(crate) fn ensure_current(root: &Path, change: &PlannedFileChange) -> Result<()> {
    let full = root.join(&change.rel_path);
    let disk = if full.try_exists()? { Some(fs::read_to_string(&full)?) } else { None };
    if disk != change.old_content {
        bail!(
            "{}: {}",
            change.rel_path,
            tr(
                "差分を作った後にファイルが変わりました。差分を作り直してください",
                "The file changed after this diff was made. Create the diff again"
            )
        );
    }
    Ok(())
}

fn report_in(copy: &RepoCopy, root: &Path) -> Result<TestReport> {
    let mut report = build_report(copy.root())?;
    // 元のリポジトリを絶対パスで指す Hook も、写しの中のスクリプトを動かす
    let (from, to) = (root.to_string_lossy(), copy.root().to_string_lossy());
    for hook in report.cases.iter_mut().flat_map(|c| &mut c.matching.hooks) {
        hook.shell_command = hook.shell_command.replace(from.as_ref(), &to);
    }
    Ok(report)
}

/// 出力に現れる写しのパスを、利用者が知っている元のパスに直す。
fn show_original_paths(case: &mut CaseReport, copy: &RepoCopy, root: &str) {
    let from = copy.root().to_string_lossy();
    let fix = |s: &mut String| *s = s.replace(from.as_ref(), root);
    fix(&mut case.reason);
    for e in &mut case.executions {
        fix(&mut e.reason);
        fix(&mut e.stdout);
        fix(&mut e.stderr);
    }
}

fn errors(before: &TestReport, after: &TestReport) -> Vec<DiffError> {
    let same = |a: &str, b: &str| after.errors.iter().any(|e| e.path == a && e.message == b);
    let list = |r: &TestReport, in_draft| {
        r.errors
            .iter()
            .filter(|e| in_draft || !same(&e.path, &e.message))
            .map(|e| DiffError { path: e.path.clone(), message: e.message.clone(), in_draft })
            .collect::<Vec<_>>()
    };
    [list(after, true), list(before, false)].concat()
}

/// 実行しなくても分かる範囲で見た結果。
enum Observed {
    Unknown,
    /// Hook が呼ばれることだけ分かっている
    Called,
    Outcome(Outcome),
}

fn observe(c: &CaseReport) -> Observed {
    match (c.matching.status, c.actual) {
        (MatchStatus::Undetermined, _) => Observed::Unknown,
        (MatchStatus::Missing | MatchStatus::NotMatched, _) => Observed::Outcome(Outcome::NotMatched),
        (MatchStatus::Matched, Some(o)) => Observed::Outcome(o),
        (MatchStatus::Matched, None) => Observed::Called,
    }
}

fn classify_case(before: &CaseReport, after: &CaseReport) -> CaseChange {
    use Observed::*;
    let settled = |c: &CaseReport| matches!(c.status, CaseStatus::Passed | CaseStatus::Failed);
    let same_if = |same| if same { CaseChange::Unchanged } else { CaseChange::Changed };
    match (observe(before), observe(after)) {
        (Unknown, _) | (_, Unknown) => CaseChange::Undetermined,
        (Outcome(a), Outcome(b)) => same_if(a == b && before.status == after.status),
        (Called, Outcome(self::Outcome::NotMatched)) | (Outcome(self::Outcome::NotMatched), Called) => {
            CaseChange::Changed
        }
        // 「対象外」を期待するテストは、呼ばれるかどうかだけを見る
        (Called, Called) if settled(before) && settled(after) => CaseChange::Unchanged,
        _ => CaseChange::NotRun,
    }
}

// ── 静的な比較 ──

fn changes<S, T: PartialEq>(
    before: &[S],
    after: &[S],
    key: impl Fn(&S) -> (&str, &str),
    value: impl Fn(&S) -> T,
) -> Vec<Change<T>> {
    let mut all: BTreeMap<String, Change<T>> = BTreeMap::new();
    for (list, is_after) in [(before, false), (after, true)] {
        for s in list {
            let (path, name) = key(s);
            let c = all.entry(path.into()).or_insert_with(|| Change {
                path: path.into(),
                name: name.into(),
                before: None,
                after: None,
            });
            let slot = if is_after { &mut c.after } else { &mut c.before };
            *slot = Some(value(s));
        }
    }
    all.into_values().filter(|c| c.before != c.after).collect()
}

fn skill_changes(before: &HarnessGraph, after: &HarnessGraph) -> Vec<Change<SkillTrigger>> {
    changes(
        &before.skills,
        &after.skills,
        |s: &SkillBundle| (&s.skill_md_path, &s.name),
        |s| SkillTrigger { description: s.description.clone(), auto: !s.auto_invocation_disabled },
    )
}

fn agent_changes(before: &HarnessGraph, after: &HarnessGraph) -> Vec<Change<AgentTools>> {
    let sorted = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    changes(
        &before.agents,
        &after.agents,
        |a: &AgentRole| (&a.rel_path, &a.name),
        |a| AgentTools { tools: a.tools.as_deref().map(sorted), disallowed: sorted(&a.disallowed_tools) },
    )
}

fn permission_changes(before: &HarnessGraph, after: &HarnessGraph) -> Vec<PermissionChange> {
    let (b, a) = (&before.permissions, &after.permissions);
    let mut out = Vec::new();
    for (list, old, new) in [("deny", &b.deny, &a.deny), ("ask", &b.ask, &a.ask), ("allow", &b.allow, &a.allow)] {
        for (from, other, added) in [(old, new, false), (new, old, true)] {
            for rule in from.iter().filter(|r| !other.contains(r)) {
                out.push(PermissionChange { list, rule: rule.clone(), added });
            }
        }
    }
    out
}

fn context_changes(before: &HarnessGraph, after: &HarnessGraph) -> Vec<ContextChange> {
    let compare = |target: &str| {
        let [b, a] = [before, after].map(|g| simulate_context_stack(g, target, ""));
        let mut all: BTreeMap<String, LayerChange> = BTreeMap::new();
        for (sim, is_after) in [(&b, false), (&a, true)] {
            for l in &sim.layers {
                let c = all.entry(l.rel_path.clone()).or_insert_with(|| LayerChange {
                    path: l.rel_path.clone(),
                    before: None,
                    after: None,
                });
                *(if is_after { &mut c.after } else { &mut c.before }) = Some(l.tokens);
            }
        }
        let layers: Vec<LayerChange> = all.into_values().filter(|c| c.before != c.after).collect();
        ContextChange { scopes: Vec::new(), before: b.total_tokens, after: a.total_tokens, layers }
    };

    let always = compare("");
    let mut out: Vec<ContextChange> = Vec::new();
    for (scope, target) in scopes(&[before, after]) {
        let mut c = compare(&target);
        // 常に読み込む分の増減は先頭の行で伝え、場面ごとの行では繰り返さない
        c.layers.retain(|l| !always.layers.contains(l));
        if c.layers.is_empty() {
            continue;
        }
        match out.iter_mut().find(|o| o.layers == c.layers && (o.before, o.after) == (c.before, c.after)) {
            Some(same) => same.scopes.push(scope),
            None => {
                c.scopes.push(scope);
                out.push(c);
            }
        }
    }
    if !always.layers.is_empty() {
        out.insert(0, always);
    }
    out
}

/// 指示書やルールが対象にしている場所と、そこでの作業を模擬するパス。
fn scopes(graphs: &[&HarnessGraph]) -> BTreeMap<String, String> {
    // `*.{ts,tsx}` は、そのままでは自分自身に一致しないので、先頭の候補に置き換える
    let braces = Regex::new(r"\{([^,{}]*)[^{}]*\}").expect("valid regex");
    let mut out = BTreeMap::new();
    for ctx in graphs.iter().flat_map(|g| &g.contexts) {
        match ctx.scope {
            ContextScope::DirectoryScoped => {
                if let Some(dir) = logical_scope_dir(&ctx.rel_path) {
                    out.insert(format!("{dir}/"), format!("{dir}/"));
                }
            }
            ContextScope::GlobRule => {
                for p in &ctx.path_patterns {
                    let target = p.trim().trim_start_matches("./").trim_start_matches('/');
                    out.insert(p.clone(), braces.replace_all(target, "$1").into_owned());
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::files::{FileWrite, build_file_ops_plan};
    use crate::ir::FileOperation;

    const HOOK: &str = ".harness/hooks/guard.sh";
    const TESTS: &str = ".harness/tests/a.yaml";

    fn settings(matcher: &str) -> String {
        format!(
            r#"{{"permissions":{{"deny":["Read(./.env)"]}},"hooks":{{"PreToolUse":[{{"matcher":"{matcher}","hooks":[{{"type":"command","command":"sh {HOOK}"}}]}}]}}}}"#
        )
    }

    fn case(tool: &str, result: &str) -> String {
        format!(
            "- name: {tool} {result}\n  given: {{ stage: PreToolUse, tool: {tool}, target: gen/a.sql }}\n  expect: {{ hook: {HOOK}, result: {result} }}\n"
        )
    }

    fn repo() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (p, c) in [
            (SETTINGS_PATH, settings("Edit|Write")),
            (HOOK, "exit 2\n".into()),
            (TESTS, case("Edit", "blocked") + &case("Write", "blocked") + &case("Read", "not_matched")),
            ("AGENTS.md", "# 規約\n".into()),
            ("packages/api/AGENTS.md", "# API\n".into()),
            (".claude/rules/ts.md", "---\npaths: [\"**/*.{ts,tsx}\"]\n---\n型を付ける\n".into()),
            (".claude/agents/reviewer.md", "---\nname: reviewer\ntools: Read\n---\nレビュー\n".into()),
            (".claude/skills/ship/SKILL.md", "---\nname: ship\ndescription: 出荷する\n---\n手順\n".into()),
        ] {
            let full = dir.path().join(p);
            fs::create_dir_all(full.parent().unwrap()).unwrap();
            fs::write(full, c).unwrap();
        }
        dir
    }

    fn plan(root: &Path, writes: &[(&str, &str)], deletes: &[&str]) -> TransactionPlan {
        let writes: Vec<FileWrite> = writes
            .iter()
            .map(|(p, c)| FileWrite { path: p.to_string(), content: c.to_string(), base: None })
            .collect();
        let deletes: Vec<String> = deletes.iter().map(|d| d.to_string()).collect();
        build_file_ops_plan(root, "t", "", &writes, &deletes).unwrap()
    }

    fn diff(root: &Path, writes: &[(&str, &str)], deletes: &[&str]) -> BehaviorDiff {
        Comparison::prepare(root, &plan(root, writes, deletes), CopyScope::Harness).unwrap().finish()
    }

    fn case_changes(d: &BehaviorDiff) -> Vec<CaseChange> {
        d.cases.iter().map(|c| c.change).collect()
    }

    #[test]
    fn 外した_matcher_だけを変化として示し_元のファイルは変えない() {
        let dir = repo();
        let d = diff(dir.path(), &[(SETTINGS_PATH, &settings("Edit"))], &[]);
        assert_eq!(case_changes(&d), [CaseChange::NotRun, CaseChange::Changed, CaseChange::Unchanged]);
        let c = &d.cases[1];
        assert_eq!((c.before.status, c.after.status), (CaseStatus::NotRun, CaseStatus::Failed));
        assert_eq!(c.after.reason, "PreToolUse の matcher「Edit」に Write が含まれていません");
        assert!(d.permissions.is_empty() && d.contexts.is_empty() && d.errors.is_empty());
        assert_eq!(fs::read_to_string(dir.path().join(SETTINGS_PATH)).unwrap(), settings("Edit|Write"));
    }

    #[test]
    fn 新たに呼ばれる_hook_と未登録になる_hook() {
        let dir = repo();
        let d = diff(dir.path(), &[(SETTINGS_PATH, &settings("Edit|Write|Read"))], &[]);
        assert_eq!(case_changes(&d), [CaseChange::NotRun, CaseChange::NotRun, CaseChange::Changed]);
        assert_eq!(d.cases[2].after.status, CaseStatus::Failed);

        let d = diff(dir.path(), &[(SETTINGS_PATH, "{}")], &[]);
        assert_eq!(case_changes(&d), [CaseChange::Changed; 3]);
        assert_eq!(d.permissions.len(), 1);
        assert!(!d.permissions[0].added && d.permissions[0].list == "deny");
    }

    #[test]
    fn テストは変更後のものを両方に当て_無くなるテストを知らせる() {
        let dir = repo();
        let tests = case("Edit", "blocked") + &case("Write", "not_matched") + &case("Bash", "not_matched");
        let d = diff(dir.path(), &[(TESTS, &tests)], &[]);
        assert_eq!(case_changes(&d), [CaseChange::NotRun, CaseChange::Unchanged, CaseChange::Unchanged]);
        assert_eq!(d.dropped_tests, ["Write blocked", "Read not_matched"]);

        let d = diff(dir.path(), &[(TESTS, "- name: [")], &[]);
        assert_eq!((d.cases.len(), d.errors.len(), d.errors[0].in_draft), (0, 1, true));
    }

    #[test]
    fn 除外されたハーネスも比べる() {
        let dir = repo();
        fs::create_dir_all(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".gitignore"), ".harness\n.claude\n").unwrap();
        let d = diff(dir.path(), &[(SETTINGS_PATH, &settings("Edit"))], &[]);
        assert_eq!((d.cases.len(), d.errors.len(), d.cases[1].change), (3, 0, CaseChange::Changed));
    }

    #[test]
    fn 指示書と_skill_と権限の変化() {
        let dir = repo();
        let long = "規約を追加する。".repeat(40);
        let d = diff(
            dir.path(),
            &[
                ("packages/api/AGENTS.md", &long),
                (".claude/rules/ts.md", &format!("---\npaths: [\"**/*.{{ts,tsx}}\"]\n---\n{long}")),
                (".claude/agents/reviewer.md", "---\nname: reviewer\ntools: Read, Bash\n---\nレビュー\n"),
            ],
            &[".claude/skills/ship/SKILL.md"],
        );
        // Skill の一覧は常に読み込むので先頭の行に、残りはそれぞれの場面に出る
        let scopes: Vec<&[String]> = d.contexts.iter().map(|c| c.scopes.as_slice()).collect();
        assert_eq!(scopes, [&[][..], &["**/*.{ts,tsx}".to_string()], &["packages/api/".to_string()]]);
        let api = &d.contexts[2];
        assert!(api.after > api.before);
        assert_eq!(api.layers.len(), 1);
        assert_eq!(api.layers[0].path, "packages/api/AGENTS.md");
        assert_eq!((d.skills.len(), d.skills[0].after.is_none()), (1, true));
        let tools = |t: &Option<AgentTools>| t.as_ref().unwrap().tools.clone().unwrap();
        assert_eq!(tools(&d.agents[0].before), ["Read"]);
        assert_eq!(tools(&d.agents[0].after), ["Bash", "Read"]);
    }

    #[test]
    fn 差分を作った後に変わったファイルは比べない() {
        let dir = repo();
        let p = plan(dir.path(), &[(SETTINGS_PATH, "{}")], &[]);
        fs::write(dir.path().join(SETTINGS_PATH), "{ }").unwrap();
        assert!(Comparison::prepare(dir.path(), &p, CopyScope::Harness).is_err());
    }

    #[test]
    fn 複製の範囲が違っても指紋は同じで_内容が変われば変わる() {
        let dir = repo();
        let p = plan(dir.path(), &[(HOOK, "exit 0\n")], &[]);
        assert_eq!(p.changes[0].operation, FileOperation::Update);
        let print = |p: &TransactionPlan, s| Comparison::prepare(dir.path(), p, s).unwrap().finish().fingerprint;
        assert_eq!(print(&p, CopyScope::Harness), print(&p, CopyScope::All));
        let other = plan(dir.path(), &[(HOOK, "exit 1\n")], &[]);
        assert_ne!(print(&p, CopyScope::Harness), print(&other, CopyScope::Harness));
    }
}
