//! AI を使わない検査。すぐに出せて、毎回同じ結果になる。
use crate::model::{Axis, Finding, Inventory, Kind, Scores, Severity};
use crate::scan::{Scan, references, resolve};
use crate::tokens;
use crate::workflow::{self, NodeKind};
use std::collections::{HashMap, HashSet, VecDeque};

pub const CONTEXT_SOFT_LIMIT: usize = 4_000;
pub const CONTEXT_HARD_LIMIT: usize = 9_000;

fn finding(severity: Severity, axis: Axis, rule: &str, title: impl Into<String>, detail: impl Into<String>, path: Option<&str>, line: Option<usize>) -> Finding {
    Finding {
        severity,
        axis,
        title: title.into(),
        detail: detail.into(),
        path: path.map(String::from),
        line,
        rule: Some(rule.to_string()),
    }
}

pub fn lint(scan: &Scan) -> Vec<Finding> {
    let inv = &scan.inventory;
    let mut out = Vec::new();
    lint_context(scan, &mut out);
    lint_skills(inv, &mut out);
    lint_agents_and_commands(inv, &mut out);
    lint_workflows(scan, &mut out);
    lint_feedback_and_safety(scan, &mut out);
    out.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.path.cmp(&b.path)));
    out
}

fn root_context<'a>(scan: &'a Scan) -> Vec<(&'a str, &'a str)> {
    scan.inventory
        .of_kind(Kind::Context)
        .filter(|i| !i.path.contains('/'))
        .filter_map(|i| scan.texts.get(&i.path).map(|t| (i.path.as_str(), t.as_str())))
        .collect()
}

fn lint_context(scan: &Scan, out: &mut Vec<Finding>) {
    let roots = root_context(scan);
    if !roots.iter().any(|(p, _)| *p == "AGENTS.md" || *p == "CLAUDE.md") {
        out.push(finding(
            Severity::Error,
            Axis::Context,
            "context/missing-root",
            "ルートに AGENTS.md も CLAUDE.md もありません",
            "エージェントが最初に読む文脈がありません。リポジトリの目的、構成、コマンド、守るべき規則を書いた AGENTS.md を置きましょう。",
            None,
            None,
        ));
    }
    for item in scan.inventory.of_kind(Kind::Context) {
        let Some(text) = scan.texts.get(&item.path) else { continue };
        let root = !item.path.contains('/');
        if root && item.tokens > CONTEXT_HARD_LIMIT {
            out.push(finding(
                Severity::Error,
                Axis::Context,
                "context/too-long",
                format!("{} が長すぎます（約 {} トークン）", item.path, tokens::short(item.tokens)),
                "毎回すべて読み込まれるため、指示が埋もれて守られにくくなります。手順はスキルへ、詳細は別ファイルへ分け、ここには要点だけを残しましょう。",
                Some(&item.path),
                None,
            ));
        } else if root && item.tokens > CONTEXT_SOFT_LIMIT {
            out.push(finding(
                Severity::Warn,
                Axis::Context,
                "context/too-long",
                format!("{} がやや長めです（約 {} トークン）", item.path, tokens::short(item.tokens)),
                "4k トークンを超えると、後半の指示ほど守られにくくなります。繰り返し使う手順はスキルに切り出せます。",
                Some(&item.path),
                None,
            ));
        }
        let dir = item.path.rsplit_once('/').map_or("", |(d, _)| d);
        for r in references(text) {
            let ok = resolve(dir, &r.path).is_some_and(|p| {
                scan.files.contains(&p) || scan.files.iter().any(|f| f.starts_with(&format!("{p}/")))
            });
            if !ok {
                out.push(finding(
                    Severity::Warn,
                    Axis::Context,
                    "context/broken-ref",
                    format!("参照先が見つかりません: {}", r.path),
                    "取り込みやリンクの先のファイルがありません。エージェントは存在しない文書を探して時間を使います。",
                    Some(&item.path),
                    Some(r.line),
                ));
            }
        }
    }
    // AGENTS.md と CLAUDE.md の二重管理
    let agents = roots.iter().find(|(p, _)| *p == "AGENTS.md");
    let claude = roots.iter().find(|(p, _)| *p == "CLAUDE.md");
    if let (Some((_, a)), Some((_, c))) = (agents, claude)
        && !c.contains("@AGENTS.md")
    {
        let sim = similarity(a, c);
        if sim > 0.5 {
            out.push(finding(
                Severity::Warn,
                Axis::Context,
                "context/duplicate",
                format!("AGENTS.md と CLAUDE.md の内容が {}% 重なっています", (sim * 100.0).round()),
                "同じ指示を 2 か所で直すと、いずれ食い違います。CLAUDE.md には `@AGENTS.md` と Claude 固有の差分だけを書きましょう。",
                Some("CLAUDE.md"),
                None,
            ));
        }
    }
}

/// 空でない行の一致率。
pub fn similarity(a: &str, b: &str) -> f32 {
    let set = |t: &str| -> HashSet<String> {
        t.lines().map(|l| l.trim().to_string()).filter(|l| l.len() > 3).collect()
    };
    let (sa, sb) = (set(a), set(b));
    let smaller = sa.len().min(sb.len());
    if smaller == 0 {
        return 0.0;
    }
    sa.intersection(&sb).count() as f32 / smaller as f32
}

fn lint_skills(inv: &Inventory, out: &mut Vec<Finding>) {
    if inv.count(Kind::Skill) == 0 {
        out.push(finding(
            Severity::Warn,
            Axis::Skills,
            "skills/none",
            "スキルがありません",
            "繰り返す作業（リリース、レビュー、移行など）をスキルにすると、必要なときだけ手順が読み込まれ、文脈を節約できます。",
            None,
            None,
        ));
    }
    let mut names: HashMap<&str, &str> = HashMap::new();
    for s in inv.of_kind(Kind::Skill) {
        let p = Some(s.path.as_str());
        let desc = s.meta.get("description").map(String::as_str).unwrap_or("");
        if let Some(prev) = names.insert(s.name.as_str(), s.path.as_str()) {
            out.push(finding(Severity::Error, Axis::Skills, "skill/duplicate-name", format!("スキル名 {} が重複しています", s.name), format!("{prev} と同じ名前です。どちらが呼ばれるか定まりません。"), p, None));
        }
        if desc.is_empty() {
            out.push(finding(Severity::Error, Axis::Skills, "skill/no-description", format!("{} に description がありません", s.name), "スキルは description を手がかりに選ばれます。無いと一度も呼ばれません。", p, Some(0)));
            continue;
        }
        let chars = desc.chars().count();
        if chars < 40 {
            out.push(finding(Severity::Warn, Axis::Skills, "skill/description-short", format!("{} の description が短すぎます", s.name), "「何をするか」に加えて「いつ使うか」を書くと、適切な場面で呼ばれるようになります。", p, Some(0)));
        } else if chars > 1024 {
            out.push(finding(Severity::Warn, Axis::Skills, "skill/description-long", format!("{} の description が長すぎます", s.name), "description は常に読み込まれます。1024 文字以内に収め、詳細は本文へ移しましょう。", p, Some(0)));
        }
        let lower = desc.to_lowercase();
        let has_trigger = ["use when", "use this", "when ", "使う", "とき", "場合", "時に", "trigger"].iter().any(|k| lower.contains(k));
        if !has_trigger {
            out.push(finding(Severity::Info, Axis::Skills, "skill/no-trigger", format!("{} の description に発動条件がありません", s.name), "「Use when ...」「〜するときに使う」のように、呼ぶべき場面を書くと発火率が上がります。", p, Some(0)));
        }
        let dir_name = s.path.rsplit('/').nth(1).unwrap_or("");
        if let Some(n) = s.meta.get("name")
            && n != dir_name
            && !dir_name.is_empty()
        {
            out.push(finding(Severity::Warn, Axis::Skills, "skill/name-mismatch", format!("{} のフォルダー名と name が違います", s.name), format!("フォルダーは {dir_name} です。名前を揃えると探しやすくなります。"), p, Some(0)));
        }
        if s.tokens > 5_000 {
            out.push(finding(Severity::Info, Axis::Skills, "skill/too-long", format!("{} の SKILL.md が長めです（約 {} トークン）", s.name, tokens::short(s.tokens)), "詳細は references/ 配下へ分け、本文から参照すると呼ばれたときの負荷が下がります。", p, None));
        }
    }
}

fn lint_agents_and_commands(inv: &Inventory, out: &mut Vec<Finding>) {
    for a in inv.of_kind(Kind::Agent) {
        let p = Some(a.path.as_str());
        if !a.meta.contains_key("description") {
            out.push(finding(Severity::Error, Axis::Skills, "agent/no-description", format!("エージェント {} に description がありません", a.name), "委任先を選ぶ手がかりが無く、呼ばれません。", p, Some(0)));
        }
        if !a.meta.contains_key("tools") {
            out.push(finding(Severity::Info, Axis::Safety, "agent/no-tools", format!("エージェント {} が全ツールを継承しています", a.name), "tools を絞ると、レビュー役が誤ってファイルを書き換えるといった事故を防げます。", p, Some(0)));
        }
    }
    for c in inv.of_kind(Kind::Command) {
        if !c.meta.contains_key("description") {
            out.push(finding(Severity::Warn, Axis::Skills, "command/no-description", format!("コマンド /{} に description がありません", c.name), "コマンド一覧で何をするかが分かりません。", Some(&c.path), Some(0)));
        }
    }
}

fn lint_workflows(scan: &Scan, out: &mut Vec<Finding>) {
    let inv = &scan.inventory;
    if inv.count(Kind::Workflow) == 0 {
        out.push(finding(
            Severity::Warn,
            Axis::Workflows,
            "workflows/none",
            "ワークフローがありません",
            "作業の流れ（調べる → 直す → 検証する → 戻る）を図にすると、エージェントは止まるべき場所と戻るべき場所を理解できます。",
            None,
            None,
        ));
    }
    let names: HashSet<String> = inv
        .items
        .iter()
        .filter(|i| matches!(i.kind, Kind::Skill | Kind::Agent | Kind::Command))
        .flat_map(|i| {
            let mut v = vec![i.name.clone()];
            if let Some(dir) = i.path.rsplit('/').nth(1) {
                v.push(dir.to_string());
            }
            v
        })
        .collect();
    let mut any_loop = false;
    for item in inv.of_kind(Kind::Workflow) {
        let Some(text) = scan.texts.get(&item.path) else { continue };
        let Some(loc) = workflow::parse(text) else { continue };
        let wf = &loc.workflow;
        let p = Some(item.path.as_str());
        any_loop |= wf.has_cycle();
        for n in &wf.nodes {
            if let Some(r) = n.reference()
                && !names.contains(&r)
            {
                out.push(finding(Severity::Error, Axis::Workflows, "workflow/unknown-ref", format!("{}: {} が見つかりません", wf.name, r), format!("ノード {} が呼ぶ{}がリポジトリにありません。", n.id, if n.kind == NodeKind::Skill { "スキル" } else { "エージェント" }), p, None));
            }
            let connected = wf.edges.iter().any(|e| e.from == n.id || e.to == n.id);
            if !connected && wf.nodes.len() > 1 {
                out.push(finding(Severity::Warn, Axis::Workflows, "workflow/dangling", format!("{}: {} がどこにもつながっていません", wf.name, n.label), "到達できないノードは実行されません。", p, None));
            }
        }
        // 開始から到達できないノード
        let starts: Vec<&str> = wf.nodes.iter().filter(|n| !wf.edges.iter().any(|e| e.to == n.id)).map(|n| n.id.as_str()).collect();
        let mut seen: HashSet<&str> = HashSet::new();
        let mut q: VecDeque<&str> = starts.iter().copied().collect();
        while let Some(v) = q.pop_front() {
            if seen.insert(v) {
                q.extend(wf.edges.iter().filter(|e| e.from == v).map(|e| e.to.as_str()));
            }
        }
        if !wf.nodes.is_empty() && starts.is_empty() {
            out.push(finding(Severity::Warn, Axis::Workflows, "workflow/no-start", format!("{} に開始点がありません", wf.name), "すべてのノードに入ってくる辺があり、どこから始めるか分かりません。", p, None));
        }
        let ends = wf.nodes.iter().filter(|n| !wf.edges.iter().any(|e| e.from == n.id)).count();
        if ends == 0 && !wf.nodes.is_empty() {
            out.push(finding(Severity::Warn, Axis::Workflows, "workflow/no-exit", format!("{} に終了点がありません", wf.name), "終わる条件が無いループは止まりません。完了や中断のノードを置きましょう。", p, None));
        }
        if !wf.nodes.iter().any(|n| matches!(n.kind, NodeKind::Decision | NodeKind::Human)) && wf.nodes.len() > 2 {
            out.push(finding(Severity::Info, Axis::Feedback, "workflow/no-check", format!("{} に判定がありません", wf.name), "テストや人の確認で分岐する判定を入れると、間違いに気づいて戻れる流れになります。", p, None));
        }
        let empty = wf.nodes.iter().filter(|n| n.kind == NodeKind::Step && n.body.trim().is_empty()).count();
        if empty > 0 && empty * 2 > wf.nodes.iter().filter(|n| n.kind == NodeKind::Step).count() {
            out.push(finding(Severity::Info, Axis::Workflows, "workflow/empty-steps", format!("{}: 指示の無いステップが {} 個あります", wf.name, empty), "ノードの節（## id · label）に具体的な指示を書くと、図がそのまま手順書になります。", p, None));
        }
    }
    if inv.count(Kind::Workflow) > 0 && !any_loop {
        out.push(finding(Severity::Info, Axis::Feedback, "workflows/no-loop", "どのワークフローにも戻りのループがありません", "検証に失敗したら作業に戻る辺を入れると、エージェントが自分で直せる流れになります。", None, None));
    }
}

fn lint_feedback_and_safety(scan: &Scan, out: &mut Vec<Finding>) {
    let roots = root_context(scan);
    let all: String = roots.iter().map(|(_, t)| t.to_lowercase()).collect::<Vec<_>>().join("\n");
    if roots.is_empty() {
        // 文脈ファイルが無ければ、検証の方法も境界も伝わっていない
        out.push(finding(Severity::Error, Axis::Feedback, "feedback/no-commands", "検証のコマンドが伝わっていません", "テスト・lint・型検査の実行方法を文脈ファイルに書くと、エージェントが自分で結果を確かめられます。", None, None));
        out.push(finding(Severity::Warn, Axis::Safety, "safety/no-boundaries", "してはいけないことが伝わっていません", "本番環境、秘密情報、生成物のファイルなど、触ってはいけない範囲を明記しましょう。", None, None));
    } else {
        let has_commands = ["test", "lint", "check", "build", "テスト", "検証"].iter().any(|k| all.contains(k)) && all.contains("```");
        if !has_commands {
            out.push(finding(Severity::Warn, Axis::Feedback, "feedback/no-commands", "検証のコマンドが書かれていません", "テスト・lint・型検査の実行方法をコードブロックで書くと、エージェントが自分で結果を確かめられます。", roots.first().map(|r| r.0), None));
        }
        let has_boundaries = ["never", "don't", "do not", "must not", "禁止", "しない", "しないこと", "してはいけない", "触らない"].iter().any(|k| all.contains(k));
        if !has_boundaries {
            out.push(finding(Severity::Info, Axis::Safety, "safety/no-boundaries", "してはいけないことが書かれていません", "本番環境、秘密情報、生成物のファイルなど、触ってはいけない範囲を明記しましょう。", roots.first().map(|r| r.0), None));
        }
    }
    if scan.inventory.count(Kind::Hook) == 0 {
        out.push(finding(Severity::Info, Axis::Feedback, "feedback/no-hooks", "フックがありません", "PostToolUse で整形や lint を自動で走らせると、指示に頼らず品質を保てます。", None, None));
    }
}

fn penalty(f: &Finding) -> u32 {
    match f.rule.as_deref() {
        Some("context/missing-root") => 70,
        Some("skills/none") => 55,
        Some("workflows/none") => 55,
        _ => match f.severity {
            Severity::Error => 18,
            Severity::Warn => 9,
            Severity::Info => 4,
        },
    }
}

/// 静的な採点。AI の採点が無いときの目安。
pub fn baseline(scan: &Scan, findings: &[Finding]) -> Scores {
    let mut s = Scores::default();
    for axis in crate::model::Axis::ALL {
        let p: u32 = findings.iter().filter(|f| f.axis == axis).map(penalty).sum();
        s.set(axis, 100u32.saturating_sub(p).max(8));
    }
    // 良い仕組みがあれば少し加点する
    let inv = &scan.inventory;
    if inv.count(Kind::Hook) > 0 {
        s.set(Axis::Feedback, (s.feedback + 4).min(100));
    }
    if inv.count(Kind::Agent) > 0 && inv.of_kind(Kind::Agent).all(|a| a.meta.contains_key("tools")) {
        s.set(Axis::Safety, (s.safety + 4).min(100));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::scan;

    fn write(dir: &std::path::Path, rel: &str, text: &str) {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    fn rules(f: &[Finding]) -> Vec<&str> {
        f.iter().filter_map(|x| x.rule.as_deref()).collect()
    }

    #[test]
    fn empty_repo_reports_missing_basics() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "README.md", "hi");
        let s = scan(dir.path());
        let f = lint(&s);
        let r = rules(&f);
        assert!(r.contains(&"context/missing-root"));
        assert!(r.contains(&"skills/none"));
        assert!(r.contains(&"workflows/none"));
        let b = baseline(&s, &f);
        assert!(b.context <= 30);
        assert!(b.overall() < 60);
    }

    #[test]
    fn detects_skill_workflow_and_reference_problems() {
        let dir = tempfile::tempdir().unwrap();
        let r = dir.path();
        write(r, "AGENTS.md", "# A\nNever push to main.\n```sh\ncargo test\n```\n@docs/missing.md\n");
        write(r, "CLAUDE.md", "# A\nNever push to main.\n```sh\ncargo test\n```\n");
        write(r, ".claude/skills/a/SKILL.md", "---\nname: b\ndescription: short\n---\n");
        write(r, ".claude/skills/c/SKILL.md", "---\nname: c\n---\n");
        write(r, ".harness/workflows/w.md", "```mermaid\nflowchart TD\ns([start]) --> x[[ghost]] --> e([end])\nlone[alone]\n```\n");
        let s = scan(r);
        let f = lint(&s);
        let r = rules(&f);
        for rule in [
            "context/broken-ref",
            "context/duplicate",
            "skill/description-short",
            "skill/name-mismatch",
            "skill/no-description",
            "workflow/unknown-ref",
            "workflow/dangling",
            "workflows/no-loop",
            "feedback/no-hooks",
        ] {
            assert!(r.contains(&rule), "{rule} missing in {r:?}");
        }
        assert!(!r.contains(&"feedback/no-commands"));
        assert!(!r.contains(&"safety/no-boundaries"));
        assert_eq!(f[0].severity, Severity::Error);
        let broken = f.iter().find(|x| x.rule.as_deref() == Some("context/broken-ref")).unwrap();
        assert_eq!(broken.line, Some(5));
    }
}
