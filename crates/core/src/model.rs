//! ハーネスを構成する要素の型。
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// ハーネスの要素の種類。並び順はサイドバーと全体図の列の順。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// AGENTS.md / CLAUDE.md など、常に読み込まれる文脈
    Context,
    /// `.claude/agents/*.md` のサブエージェント
    Agent,
    /// `.claude/commands/*.md` のスラッシュコマンド
    Command,
    /// `SKILL.md`
    Skill,
    /// mermaid の flowchart を持つワークフロー
    Workflow,
    /// settings.json の hooks
    Hook,
    /// `.mcp.json` のサーバー
    Mcp,
}

impl Kind {
    pub const ALL: [Kind; 7] =
        [Kind::Context, Kind::Agent, Kind::Command, Kind::Skill, Kind::Workflow, Kind::Hook, Kind::Mcp];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Context => "Context",
            Kind::Agent => "Agents",
            Kind::Command => "Commands",
            Kind::Skill => "Skills",
            Kind::Workflow => "Workflows",
            Kind::Hook => "Hooks",
            Kind::Mcp => "MCP",
        }
    }

    pub fn label_ja(self) -> &'static str {
        match self {
            Kind::Context => "文脈",
            Kind::Agent => "エージェント",
            Kind::Command => "コマンド",
            Kind::Skill => "スキル",
            Kind::Workflow => "ワークフロー",
            Kind::Hook => "フック",
            Kind::Mcp => "MCP",
        }
    }

    pub fn singular(self) -> &'static str {
        match self {
            Kind::Context => "context",
            Kind::Agent => "agent",
            Kind::Command => "command",
            Kind::Skill => "skill",
            Kind::Workflow => "workflow",
            Kind::Hook => "hook",
            Kind::Mcp => "mcp",
        }
    }

    /// ファイルとして開いて編集できるか。hooks と MCP は JSON の一部なので元のファイルを開く。
    pub fn is_markdown(self) -> bool {
        !matches!(self, Kind::Hook | Kind::Mcp)
    }
}

/// スキャンで見つけた 1 つの要素。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub kind: Kind,
    /// リポジトリからの相対パス（`/` 区切り）
    pub path: String,
    /// 表示名。frontmatter の name、なければファイル名から
    pub name: String,
    pub description: String,
    pub bytes: usize,
    pub lines: usize,
    /// 推定トークン数
    pub tokens: usize,
    /// frontmatter（単純な key: value のみ）
    pub meta: BTreeMap<String, String>,
    /// 同じファイル内の要素を区別する添字（hooks や MCP のように 1 ファイルに複数あるもの）
    pub anchor: Option<String>,
}

impl Item {
    pub fn id(&self) -> String {
        match &self.anchor {
            Some(a) => format!("{}#{a}", self.path),
            None => self.path.clone(),
        }
    }
}

/// 要素の間の参照。全体図の糸になる。
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Link {
    pub from: String,
    pub to: String,
    pub why: LinkKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkKind {
    /// `@path` の取り込み
    Import,
    /// Markdown のリンクやパスの記述
    Mention,
    /// ワークフローのノードから呼ぶスキルやエージェント
    Calls,
    /// 入れ子の文脈ファイル（親の CLAUDE.md から子へ）
    Nested,
}

/// リポジトリ全体のハーネス目録。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Inventory {
    pub items: Vec<Item>,
    pub links: Vec<Link>,
    /// 走査した Markdown の総数（ハーネス以外も含む）
    pub markdown_files: usize,
    pub scanned_files: usize,
    pub scan_ms: u64,
}

impl Inventory {
    pub fn of_kind(&self, kind: Kind) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(move |i| i.kind == kind)
    }

    pub fn count(&self, kind: Kind) -> usize {
        self.of_kind(kind).count()
    }

    pub fn find(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id() == id)
    }

    pub fn by_path(&self, path: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.path == path)
    }

    /// 常に読み込まれるトークン数の概算。ルートの文脈ファイルと、スキル・エージェントの説明文。
    pub fn always_loaded_tokens(&self) -> usize {
        let context: usize = self
            .of_kind(Kind::Context)
            .filter(|i| !i.path.contains('/') || i.path.starts_with(".claude/"))
            .map(|i| i.tokens)
            .sum();
        let descriptions: usize = self
            .items
            .iter()
            .filter(|i| matches!(i.kind, Kind::Skill | Kind::Agent | Kind::Command))
            .map(|i| crate::tokens::estimate(&i.description) + 12)
            .sum();
        context + descriptions
    }
}

/// 登録したリポジトリ。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RepoEntry {
    pub path: PathBuf,
    pub name: String,
    #[serde(default)]
    pub last_opened: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelChoice {
    #[default]
    Default,
    Fable,
    Opus,
    Sonnet,
    Haiku,
}

impl ModelChoice {
    pub const ALL: [ModelChoice; 5] =
        [ModelChoice::Default, ModelChoice::Fable, ModelChoice::Opus, ModelChoice::Sonnet, ModelChoice::Haiku];

    pub fn cli_alias(self) -> Option<&'static str> {
        match self {
            ModelChoice::Default => None,
            ModelChoice::Fable => Some("fable"),
            ModelChoice::Opus => Some("opus"),
            ModelChoice::Sonnet => Some("sonnet"),
            ModelChoice::Haiku => Some("haiku"),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ModelChoice::Default => "既定のモデル",
            ModelChoice::Fable => "Fable",
            ModelChoice::Opus => "Opus",
            ModelChoice::Sonnet => "Sonnet",
            ModelChoice::Haiku => "Haiku",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    #[serde(default)]
    pub repos: Vec<RepoEntry>,
    #[serde(default)]
    pub model: ModelChoice,
    /// 改善ループの目標点
    #[serde(default = "default_target")]
    pub evolve_target: u32,
    #[serde(default = "default_rounds")]
    pub evolve_rounds: u32,
}

fn default_target() -> u32 {
    85
}
fn default_rounds() -> u32 {
    3
}

/// 評価の観点。AI の採点と静的な採点の両方で使う。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    Context,
    Skills,
    Workflows,
    Feedback,
    Safety,
}

impl Axis {
    pub const ALL: [Axis; 5] = [Axis::Context, Axis::Skills, Axis::Workflows, Axis::Feedback, Axis::Safety];

    pub fn label(self) -> &'static str {
        match self {
            Axis::Context => "文脈",
            Axis::Skills => "スキル",
            Axis::Workflows => "ワークフロー",
            Axis::Feedback => "検証ループ",
            Axis::Safety => "安全境界",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Axis::Context => "context",
            Axis::Skills => "skills",
            Axis::Workflows => "workflows",
            Axis::Feedback => "feedback",
            Axis::Safety => "safety",
        }
    }

    pub fn from_slug(s: &str) -> Option<Axis> {
        Axis::ALL.into_iter().find(|a| a.slug() == s)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scores {
    pub context: u32,
    pub skills: u32,
    pub workflows: u32,
    pub feedback: u32,
    pub safety: u32,
}

impl Scores {
    pub fn get(&self, axis: Axis) -> u32 {
        match axis {
            Axis::Context => self.context,
            Axis::Skills => self.skills,
            Axis::Workflows => self.workflows,
            Axis::Feedback => self.feedback,
            Axis::Safety => self.safety,
        }
    }

    pub fn set(&mut self, axis: Axis, v: u32) {
        let v = v.min(100);
        match axis {
            Axis::Context => self.context = v,
            Axis::Skills => self.skills = v,
            Axis::Workflows => self.workflows = v,
            Axis::Feedback => self.feedback = v,
            Axis::Safety => self.safety = v,
        }
    }

    pub fn overall(&self) -> u32 {
        let sum: u32 = Axis::ALL.iter().map(|a| self.get(*a)).sum();
        (sum as f32 / Axis::ALL.len() as f32).round() as u32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warn,
    Error,
}

/// 指摘。静的検査と AI の両方が出す。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub axis: Axis,
    pub title: String,
    pub detail: String,
    /// 対象のファイル（相対パス）
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub line: Option<usize>,
    /// 静的検査の規則名。AI の指摘では None
    #[serde(default)]
    pub rule: Option<String>,
}

/// ファイルの変更案。書き込むのは常にアプリで、AI は提案だけを返す。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proposal {
    pub id: String,
    pub title: String,
    pub rationale: String,
    pub axis: Axis,
    pub path: String,
    /// 変更後の全文
    pub content: String,
    /// 期待する点数の伸び
    #[serde(default)]
    pub impact: u32,
    #[serde(default)]
    pub status: ProposalStatus,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProposalStatus {
    #[default]
    Pending,
    Applied,
    Rejected,
    /// 書き込もうとしたが安全確認で止めた
    Blocked,
}

/// AI によるリポジトリの解析結果。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Analysis {
    pub summary: String,
    /// 使っている技術スタックの短い名前
    #[serde(default)]
    pub stack: Vec<String>,
    /// AI が繰り返し行いそうな作業
    #[serde(default)]
    pub recurring_tasks: Vec<String>,
    pub scores: Scores,
    #[serde(default)]
    pub strengths: Vec<String>,
    #[serde(default)]
    pub findings: Vec<Finding>,
    #[serde(default)]
    pub proposals: Vec<Proposal>,
    #[serde(default)]
    pub model: ModelChoice,
    #[serde(default)]
    pub created_at: u64,
    /// 解析したときの HEAD
    #[serde(default)]
    pub head: Option<String>,
}

/// 改善ループの 1 周。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Round {
    pub index: u32,
    pub started_at: u64,
    pub scores: Scores,
    pub summary: String,
    pub proposals: Vec<Proposal>,
    /// 書き換える前のファイルを置いた場所
    #[serde(default)]
    pub backup: Option<PathBuf>,
}

/// 改善ループの記録。リポジトリごとに 1 つ。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Journal {
    pub rounds: Vec<Round>,
}

impl Journal {
    pub fn latest_score(&self) -> Option<u32> {
        self.rounds.last().map(|r| r.scores.overall())
    }
}

pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}
