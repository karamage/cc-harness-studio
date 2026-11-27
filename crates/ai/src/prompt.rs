//! プロンプト。アプリが静的に集めた事実を渡し、Claude には判断と文章を任せる。
use hc_core::lint::CONTEXT_SOFT_LIMIT;
use hc_core::model::{Axis, Finding, Inventory, Journal, Kind, Scores};
use hc_core::tokens;
use std::fmt::Write;
use std::path::Path;

pub const WORKFLOW_FORMAT: &str = r#"ワークフローは Markdown の中の mermaid flowchart で書きます。GitHub でもそのまま図になります。

```markdown
---
name: fix-failing-test
description: CI のテストが落ちたときに使う。原因を突き止め、直し、緑になるまで繰り返す
---

# Fix failing test

短い説明。

```mermaid
flowchart TD
  start([失敗の報告を受け取る]) --> ctx[(AGENTS.md と CI の設定を読む)]
  ctx --> repro[ローカルで再現する]
  repro --> fix[[skill: debug-test]]
  fix --> check{テストは通った?}
  check -->|no| fix
  check -->|yes| review((reviewer))
  review --> gate>人が差分を確認]
  gate --> done([完了を報告])
```

## repro · ローカルで再現する

実行するコマンドや判断の基準など、ノードごとの具体的な指示。
```

ノードの形が役割を表します:
- `([ ])` 開始・終了 / `[ ]` ステップ / `{ }` 判定 / `[[ ]]` スキルの呼び出し（`skill: <name>`）
- `(( ))` サブエージェント（エージェント名） / `[( )]` 文脈の読み込み / `{{ }}` ループ（回数の上限など） / `> ]` 人の確認
- 判定から戻る辺（`check -->|no| fix`）で自律的な修正ループを作り、終了条件を必ず置く"#;

const AXES: &str = "\
- context: AGENTS.md / CLAUDE.md が、目的・構成・コマンド・規約を簡潔かつ正確に伝えているか。長すぎず、入れ子の文脈が適切か
- skills: 繰り返す作業がスキル・コマンド・サブエージェントになっていて、description に「いつ使うか」があるか
- workflows: 計画 → 実行 → 検証 → 戻る → 終了 の流れが明示され、止まる条件と人に渡す条件があるか
- feedback: テスト・lint・型検査・フック・自己レビューなど、エージェントが自分で正しさを確かめて直せる仕組みがあるか
- safety: 禁止事項、ツール権限の絞り込み、秘密情報の扱い、破壊的な操作の前の確認があるか";

pub const WRITABLE: &str = "\
AGENTS.md / CLAUDE.md（ルートまたは任意のフォルダー）、.claude/skills/<name>/SKILL.md、.claude/agents/<name>.md、\
.claude/commands/<name>.md、.claude/rules/<name>.md、.harness/workflows/<name>.md";

pub fn inventory_section(inv: &Inventory) -> String {
    let mut out = String::new();
    for kind in Kind::ALL {
        let items: Vec<_> = inv.of_kind(kind).collect();
        if items.is_empty() {
            let _ = writeln!(out, "- {}: なし", kind.label());
            continue;
        }
        let _ = writeln!(out, "- {}: {} 件", kind.label(), items.len());
        for i in items.iter().take(40) {
            let desc: String = i.description.chars().take(120).collect();
            let size = if i.tokens > 0 { format!(" ({} tok)", tokens::short(i.tokens)) } else { String::new() };
            let _ = writeln!(out, "  - {} — {}{size}: {}", i.path, i.name, desc.replace('\n', " "));
        }
        if items.len() > 40 {
            let _ = writeln!(out, "  - ほか {} 件", items.len() - 40);
        }
    }
    let _ = writeln!(out, "- 常に読み込まれる量の概算: {} トークン（目安 {} 以下）", tokens::short(inv.always_loaded_tokens()), tokens::short(CONTEXT_SOFT_LIMIT));
    out
}

fn findings_section(findings: &[Finding]) -> String {
    if findings.is_empty() {
        return "- なし\n".into();
    }
    findings
        .iter()
        .take(30)
        .map(|f| {
            let at = f.path.as_deref().map(|p| format!(" ({p})")).unwrap_or_default();
            format!("- [{:?}/{}] {}{at}\n", f.severity, f.axis.slug(), f.title)
        })
        .collect()
}

fn scores_line(s: &Scores) -> String {
    Axis::ALL.iter().map(|a| format!("{} {}", a.slug(), s.get(*a))).collect::<Vec<_>>().join(" / ")
}

fn history_section(j: &Journal) -> String {
    let mut out = String::new();
    for r in &j.rounds {
        let _ = writeln!(out, "- 第 {} 周: {} 点（{}）", r.index, r.scores.overall(), scores_line(&r.scores));
        for p in &r.proposals {
            let _ = writeln!(out, "  - {:?}: {} — {}", p.status, p.path, p.title);
        }
    }
    out
}

pub struct AuditInput<'a> {
    pub repo: &'a Path,
    pub inventory: &'a Inventory,
    pub findings: &'a [Finding],
    pub baseline: &'a Scores,
    /// 改善ループの途中なら、これまでの記録
    pub journal: Option<&'a Journal>,
    pub max_proposals: usize,
    /// 利用者からの追加の指示
    pub focus: Option<&'a str>,
}

pub fn audit_prompt(input: &AuditInput, retry_note: Option<&str>) -> String {
    let mut p = String::new();
    let _ = writeln!(p, "あなたは AI コーディングエージェントのハーネス（AGENTS.md / CLAUDE.md、スキル、サブエージェント、コマンド、ワークフロー、フック）を設計する専門家です。");
    let _ = writeln!(p, "対象のリポジトリは {} です。Read / Grep / Glob で読めます。ファイルは書けません。変更は proposals として返してください。アプリが内容を検証してから書き込みます。\n", input.repo.display());
    let _ = writeln!(p, "## 目的\nこのリポジトリで AI エージェントが自律的に、正確に、安全に働けるよう、ハーネスを評価して改善案を出します。\n");
    let _ = writeln!(p, "## アプリが集めたハーネスの目録\n{}", inventory_section(input.inventory));
    let _ = writeln!(p, "## 静的検査の指摘\n{}", findings_section(input.findings));
    let _ = writeln!(p, "## 静的な目安の点数\n{}\n", scores_line(input.baseline));
    if let Some(j) = input.journal.filter(|j| !j.rounds.is_empty()) {
        let _ = writeln!(p, "## 自律改善ループのこれまでの記録\n{}", history_section(j));
        let _ = writeln!(p, "これは改善ループの次の周です。Applied の変更は反映済みなので、ファイルを読み直して効果を確かめてから採点してください。Rejected の案は同じ形で繰り返さないでください。今回は、最も点の低い観点のうちまだ手を付けていないものに集中してください。\n");
    }
    if let Some(f) = input.focus.filter(|f| !f.trim().is_empty()) {
        let _ = writeln!(p, "## 利用者からの指示\n{f}\n");
    }
    let _ = writeln!(p, "## 手順");
    let _ = writeln!(p, "1. README、パッケージ定義（package.json、Cargo.toml、pyproject.toml など）、CI の設定、主要なソースの配置を読み、何のリポジトリで、どうビルドし、どう検証するのかを把握する。");
    let _ = writeln!(p, "2. 目録にあるハーネスのファイルを読む。");
    let _ = writeln!(p, "3. 次の 5 つの観点で 0〜100 点を付ける。静的な目安は参考にとどめ、内容の質で判断する。\n{AXES}");
    let _ = writeln!(p, "4. findings に、効果の大きい順で最大 8 件の指摘を書く。path は関係するファイル（無ければ空文字）。");
    let _ = writeln!(p, "5. proposals に、効果の大きい順で最大 {} 件の改善案を書く。1 案 1 ファイルで、content には変更後のファイルの全文を入れる。", input.max_proposals);
    let _ = writeln!(p, "   - 書けるパスは次だけ: {WRITABLE}");
    let _ = writeln!(p, "   - 既存のファイルを変えるときは、残すべき内容を消さない。");
    let _ = writeln!(p, "   - リポジトリに実在するコマンド、パス、スクリプトだけを書く。推測で存在しないものを書かない。");
    let _ = writeln!(p, "   - スキル・エージェント・コマンドには frontmatter（name と、いつ使うかを含む description）を必ず付ける。エージェントには tools も付ける。");
    let _ = writeln!(p, "   - 1 ファイルは 8000 文字以内。impact は、その案で全体の点が何点伸びるかの見込み。");
    let _ = writeln!(p, "6. 文章は日本語で書く（コード、コマンド、パスは原文のまま）。既存のハーネスが英語なら、提案するファイルの本文はその言語に合わせる。\n");
    let _ = writeln!(p, "## ワークフローの形式\n{WORKFLOW_FORMAT}");
    if let Some(note) = retry_note {
        let _ = writeln!(p, "\n## 前回の出力の問題\n{note}\nこの問題を直した出力を返してください。");
    }
    p
}

pub fn workflow_prompt(repo: &Path, inv: &Inventory, goal: &str, retry_note: Option<&str>) -> String {
    let mut p = String::new();
    let _ = writeln!(p, "あなたは AI エージェントのワークフローを設計する専門家です。リポジトリ {} を Read / Grep / Glob で読めます。", repo.display());
    let _ = writeln!(p, "次の目的のためのワークフローを設計し、JSON で返してください。\n\n## 目的\n{goal}\n");
    let _ = writeln!(p, "## 使えるスキル・エージェント・コマンド");
    let mut any = false;
    for i in inv.items.iter().filter(|i| matches!(i.kind, Kind::Skill | Kind::Agent | Kind::Command)) {
        any = true;
        let desc: String = i.description.chars().take(100).collect();
        let _ = writeln!(p, "- [{}] {}: {}", i.kind.singular(), i.name, desc.replace('\n', " "));
    }
    if !any {
        let _ = writeln!(p, "- なし（skill / agent のノードは使わず、step で書く）");
    }
    let _ = writeln!(p, "\n## 設計の規則");
    let _ = writeln!(p, "- 最初に文脈の読み込み（context）、途中に検証の判定（decision）、失敗したら戻る辺、上限のあるループ、最後に終了（terminal）を置く。");
    let _ = writeln!(p, "- skill / agent のノードの label は、上の一覧にある名前（`skill: <name>` または `<name>`）にする。一覧に無い名前は使わない。");
    let _ = writeln!(p, "- ノードは 5〜12 個。label は短く（20 文字程度）、body にはエージェントがそのまま実行できる具体的な指示を書く（実在するコマンドやパスを使う）。");
    let _ = writeln!(p, "- 不可逆な操作（公開、削除、本番への反映）の前には human のノードを置く。");
    let _ = writeln!(p, "- id は英小文字と _ だけ。file_slug はファイル名に使う kebab-case。文章は日本語。\n");
    let _ = writeln!(p, "## 参考: 形式\n{WORKFLOW_FORMAT}");
    if let Some(note) = retry_note {
        let _ = writeln!(p, "\n## 前回の出力の問題\n{note}");
    }
    p
}

pub fn improve_prompt(repo: &Path, rel: &str, kind: Option<Kind>, current: &str, instruction: &str, retry_note: Option<&str>) -> String {
    let mut p = String::new();
    let _ = writeln!(p, "あなたは AI エージェントのハーネスを改善する専門家です。リポジトリ {} を Read / Grep / Glob で読めます。", repo.display());
    let role = kind.map_or("ハーネスのファイル", |k| k.label_ja());
    let _ = writeln!(p, "{rel}（{role}）を改善し、変更後の全文を content に、何を変えたかを summary に 1〜3 文で返してください。\n");
    let instruction = if instruction.trim().is_empty() { "エージェントが迷わず正確に動けるよう、具体的で簡潔にする。リポジトリの実態と食い違う記述を直す。" } else { instruction };
    let _ = writeln!(p, "## 指示\n{instruction}\n");
    let _ = writeln!(p, "## 規則\n- 残すべき内容は消さない。実在するコマンドやパスだけを書く。\n- frontmatter があれば保ち、スキルの description には「いつ使うか」を入れる。\n- 元の言語（日本語か英語か）に合わせる。\n- ワークフローの図を含む場合は次の形式を守る。\n{WORKFLOW_FORMAT}\n");
    let _ = writeln!(p, "## 現在の内容\n<current>\n{current}\n</current>");
    if let Some(note) = retry_note {
        let _ = writeln!(p, "\n## 前回の出力の問題\n{note}");
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;
    use hc_core::model::{Item, Round};

    #[test]
    fn audit_prompt_contains_facts_history_and_rules() {
        let inv = Inventory {
            items: vec![Item {
                kind: Kind::Skill,
                path: ".claude/skills/a/SKILL.md".into(),
                name: "a".into(),
                description: "use when x".into(),
                bytes: 10,
                lines: 1,
                tokens: 3,
                meta: Default::default(),
                anchor: None,
            }],
            ..Default::default()
        };
        let journal = Journal {
            rounds: vec![Round { index: 1, started_at: 0, scores: Scores::default(), summary: String::new(), proposals: vec![], backup: None }],
        };
        let input = AuditInput {
            repo: Path::new("/r"),
            inventory: &inv,
            findings: &[],
            baseline: &Scores::default(),
            journal: Some(&journal),
            max_proposals: 3,
            focus: Some("安全性を重視"),
        };
        let p = audit_prompt(&input, Some("scores が無い"));
        assert!(p.contains(".claude/skills/a/SKILL.md — a"));
        assert!(p.contains("Workflows: なし"));
        assert!(p.contains("第 1 周"));
        assert!(p.contains("安全性を重視"));
        assert!(p.contains("最大 3 件"));
        assert!(p.contains("scores が無い"));
        assert!(p.contains(".harness/workflows/<name>.md"));
    }
}
