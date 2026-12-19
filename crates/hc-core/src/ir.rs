//! Unified Harness Graph IR（統合ハーネス中間表現）。
//!
//! 6つのファーストクラス要素（ContextLayer, CapabilityBundle, AgentRole,
//! GuardrailHook, LoopGraph, ExecutionRun）と型付きエッジを定義する。

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// リポジトリ全体の統合ハーネスグラフ。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HarnessGraph {
    pub repo_root: String,
    pub repo_name: String,
    pub git_branch: Option<String>,
    pub scanned_at: String,
    pub always_on_tokens: usize,
    pub token_budget: usize,
    pub contexts: Vec<ContextLayer>,
    pub skills: Vec<SkillBundle>,
    pub mcps: Vec<McpServer>,
    pub agents: Vec<AgentRole>,
    pub commands: Vec<CommandEntry>,
    pub hooks: Vec<GuardrailHook>,
    pub permissions: PermissionPolicy,
    pub workflows: Vec<LoopGraph>,
    pub detected_scripts: Vec<DetectedScript>,
    pub topology_nodes: Vec<TopologyNode>,
    pub topology_edges: Vec<TopologyEdge>,
    pub diagnostics: Vec<Diagnostic>,
    pub soft_rules: Vec<SoftRule>,
    pub duplication: Option<ContextDuplicationReport>,
}

/// 1. ContextLayer（コンテキスト層）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextLayer {
    pub id: String,
    pub name: String,
    pub rel_path: String,
    pub scope: ContextScope,
    /// 適用されるディレクトリまたは glob パターン。
    pub path_patterns: Vec<String>,
    /// 単体トークン数。
    pub own_tokens: usize,
    /// 再帰 `@import` を合算した実効トークン数。
    pub effective_tokens: usize,
    /// 直接参照する `@path` インポート一覧。
    pub imports: Vec<ImportRef>,
    /// Markdown リンク等で参照するローカル文書パス一覧（オンデマンド参照）。
    #[serde(default)]
    pub referenced_docs: Vec<String>,
    /// 抽出されたコマンド一覧。
    pub extracted_commands: Vec<String>,
    /// 抽出された自然言語ルール数。
    pub soft_rule_count: usize,
    pub summary: String,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextScope {
    GlobalRoot,
    DirectoryScoped,
    GlobRule,
    ImportedDoc,
    ReferencedDoc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportRef {
    pub raw_ref: String,
    #[serde(default)]
    pub line: usize,
    pub resolved_path: String,
    pub exists: bool,
    pub tokens: usize,
}

/// 2a. CapabilityBundle — SkillBundle（SKILL.md + scripts/ + references/ + examples/）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SkillBundle {
    pub id: String,
    pub name: String,
    pub dir_path: String,
    pub skill_md_path: String,
    pub description: String,
    pub allowed_tools: Vec<String>,
    pub body: String,
    pub raw_content: String,
    pub frontmatter_tokens: usize,
    pub body_tokens: usize,
    pub scripts: Vec<BundledFile>,
    pub references: Vec<BundledFile>,
    pub examples: Vec<BundledFile>,
    pub referenced_by: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BundledFile {
    pub rel_path: String,
    pub name: String,
    pub kind: BundledFileKind,
    pub language: String,
    pub executable: bool,
    pub size_bytes: usize,
    pub tokens: usize,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BundledFileKind {
    Script,
    Reference,
    Example,
}

/// 2b. CapabilityBundle — MCP Server。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServer {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub transport: String,
    pub command_or_url: String,
    pub args: Vec<String>,
    /// 環境変数キー名のみ保持（値は秘匿）。
    pub env_keys: Vec<String>,
    pub estimated_token_overhead: usize,
}

/// 3. AgentRole（サブエージェント）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentRole {
    pub id: String,
    pub name: String,
    pub rel_path: String,
    pub description: String,
    pub model: String,
    /// `None` はツール制限なし（親から全権限継承）を意味する。
    pub tools: Option<Vec<String>>,
    pub disallowed_tools: Vec<String>,
    pub permission_matrix: ToolPermissionMatrix,
    pub referenced_skills: Vec<String>,
    pub referenced_contexts: Vec<String>,
    pub handoff_schema: Option<String>,
    pub body: String,
    pub raw_content: String,
    pub tokens: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ToolPermissionMatrix {
    pub read: bool,
    pub grep: bool,
    pub glob: bool,
    pub edit: bool,
    pub write: bool,
    pub bash: bool,
    pub bash_scope: Option<String>,
    pub mcp_tools: Vec<String>,
    pub unrestricted: bool,
}

/// スラッシュコマンド（Entrypoint）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandEntry {
    pub id: String,
    pub name: String,
    pub slash: String,
    pub rel_path: String,
    pub description: String,
    pub argument_hint: Option<String>,
    pub referenced_skills: Vec<String>,
    pub referenced_agents: Vec<String>,
    pub referenced_workflows: Vec<String>,
    pub body: String,
    pub raw_content: String,
    pub tokens: usize,
}

/// 4. GuardrailHook（決定論的ライフサイクルフック＆権限ポリシー）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardrailHook {
    pub id: String,
    pub stage: HookStage,
    pub index: usize,
    pub matcher: String,
    pub action_type: String,
    pub command: String,
    pub script_path: Option<String>,
    pub script_exists: Option<bool>,
    pub script_executable: Option<bool>,
    pub timeout_secs: Option<u64>,
    pub source_path: String,
    pub issues: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum HookStage {
    SessionStart,
    UserPromptSubmit,
    PreToolUse,
    PostToolUse,
    SubagentStop,
    Stop,
}

impl HookStage {
    pub const ALL: [HookStage; 6] = [
        HookStage::SessionStart,
        HookStage::UserPromptSubmit,
        HookStage::PreToolUse,
        HookStage::PostToolUse,
        HookStage::SubagentStop,
        HookStage::Stop,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            HookStage::SessionStart => "SessionStart",
            HookStage::UserPromptSubmit => "UserPromptSubmit",
            HookStage::PreToolUse => "PreToolUse",
            HookStage::PostToolUse => "PostToolUse",
            HookStage::SubagentStop => "SubagentStop",
            HookStage::Stop => "Stop",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "SessionStart" => Some(HookStage::SessionStart),
            "UserPromptSubmit" => Some(HookStage::UserPromptSubmit),
            "PreToolUse" => Some(HookStage::PreToolUse),
            "PostToolUse" => Some(HookStage::PostToolUse),
            "SubagentStop" => Some(HookStage::SubagentStop),
            "Stop" => Some(HookStage::Stop),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PermissionPolicy {
    pub source_path: String,
    pub allow: Vec<String>,
    pub deny: Vec<String>,
    pub ask: Vec<String>,
}

/// 5. LoopGraph（実行セマンティクス付き自律ワークフロー＆反復ループ）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopGraph {
    pub id: String,
    pub name: String,
    pub rel_path: String,
    pub description: String,
    pub intro: String,
    pub nodes: Vec<LoopNode>,
    pub edges: Vec<LoopEdge>,
    pub loop_frames: Vec<LoopFrame>,
    pub compiled_command_path: Option<String>,
    pub compiled_gate_script_path: Option<String>,
    pub raw_content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopNode {
    pub id: String,
    pub label: String,
    pub kind: LoopNodeKind,
    pub body: String,
    /// 参照先（スキル名、エージェント名、コンテキストパス、実行コマンドなど）。
    pub target_ref: Option<String>,
    /// `ScriptGate` 用の実行コマンド。
    pub command: Option<String>,
    /// 所属する `LoopFrame` ID。
    pub frame_id: Option<String>,
    /// レイアウト座標（任意保存）。
    pub position: Option<NodePos>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopNodeKind {
    Trigger,
    ContextPrime,
    ActionStep,
    SkillInvoke,
    AgentDelegate,
    ScriptGate,
    CriticGate,
    HumanGate,
    End,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodePos {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopEdge {
    pub id: String,
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub is_feedback: bool,
}

/// ファーストクラスの自律ループ枠（Loop Frame）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoopFrame {
    pub id: String,
    pub label: String,
    pub node_ids: Vec<String>,
    pub max_iterations: u32,
    pub exit_condition: String,
    pub context_isolation: ContextIsolationMode,
    pub progress_file: String,
    pub escalation_target: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextIsolationMode {
    FreshSubagent,
    ProgressLedger,
    SharedWindow,
}

/// リポジトリ内から自動検出されたテスト・Lint・ビルドスクリプト。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DetectedScript {
    pub name: String,
    pub command: String,
    pub source: String,
    pub category: String,
}

/// View 1: Topology Canvas 用の統合ノード・エッジ表現。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologyNode {
    pub id: String,
    pub label: String,
    pub subtitle: String,
    pub lane: TopologyLane,
    pub entity_kind: String,
    pub rel_path: Option<String>,
    pub tokens: Option<usize>,
    pub badges: Vec<NodeBadge>,
    pub diagnostic_severity: Option<DiagnosticSeverity>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopologyLane {
    ContextHierarchy,
    Entrypoints,
    AgentsAndWorkflows,
    SkillBundles,
    GuardrailsAndMcp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NodeBadge {
    pub text: String,
    pub tone: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TopologyEdge {
    pub id: String,
    pub source: String,
    pub target: String,
    pub kind: TopologyEdgeKind,
    pub label: String,
    pub broken: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TopologyEdgeKind {
    Imports,
    TriggersWorkflow,
    InvokesSkill,
    DelegatesAgent,
    EnforcesHook,
    UsesMcp,
    ExecutesScript,
    ContextRef,
}

/// 診断結果（Actionable Harness Diagnostics）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diagnostic {
    pub id: String,
    pub code: String,
    pub severity: DiagnosticSeverity,
    pub category: String,
    pub title: String,
    pub detail: String,
    pub target_node_id: Option<String>,
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broken_import: Option<ImportRef>,
    pub quick_fix_id: Option<String>,
    pub quick_fix_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiagnosticSeverity {
    Blocker,
    Warning,
    Optimization,
}

/// AGENTS.md / CLAUDE.md から抽出された自然言語ルール（Soft Rule）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SoftRule {
    pub id: String,
    pub source_path: String,
    pub line_number: usize,
    pub text: String,
    pub kind: SoftRuleKind,
    /// 対象ファイルパスやコマンド候補。
    pub target_pattern: Option<String>,
    /// 既存の Hook または permissions.deny で保護されているか。
    pub enforced: bool,
    pub enforced_by: Option<String>,
    pub suggested_stage: HookStage,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SoftRuleKind {
    ForbidEditPath,
    ForbidReadSecret,
    RequireCommandBeforeStop,
    Convention,
}

/// AGENTS.md と CLAUDE.md の重複・矛盾レポート。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextDuplicationReport {
    pub agents_md_path: String,
    pub claude_md_path: String,
    pub overlap_ratio: f64,
    pub duplicated_lines: Vec<String>,
    pub only_in_agents: Vec<String>,
    pub only_in_claude: Vec<String>,
    pub already_imports_agents: bool,
}

/// コンテキスト積層シミュレーション結果。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContextSimulationResult {
    pub target_path: String,
    pub task_prompt: String,
    pub total_tokens: usize,
    pub token_budget: usize,
    pub layers: Vec<SimulatedContextLayer>,
    pub triggered_skills: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulatedContextLayer {
    pub order: usize,
    pub phase: String,
    pub label: String,
    pub rel_path: String,
    pub tokens: usize,
    pub reason: String,
    pub exists: bool,
}

/// マルチファイル変更トランザクション計画（Diff プレビュー用）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransactionPlan {
    pub id: String,
    pub title: String,
    pub description: String,
    pub changes: Vec<PlannedFileChange>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedFileChange {
    pub rel_path: String,
    pub operation: FileOperation,
    pub new_content: String,
    pub old_content: Option<String>,
    pub unified_diff: String,
    pub executable: bool,
    pub validation_warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileOperation {
    Create,
    Update,
    Delete,
}

/// スナップショット履歴エントリ。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotMeta {
    pub id: String,
    pub created_at: String,
    pub title: String,
    pub files: Vec<String>,
}

/// 6. ExecutionRun（実行トレース・検証セッション）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionRun {
    pub id: String,
    pub kind: ExecutionRunKind,
    pub title: String,
    pub status: ExecutionStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_ms: u64,
    pub events: Vec<TraceEvent>,
    pub proposed_plan: Option<TransactionPlan>,
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionRunKind {
    HookTest,
    WorkflowDryRun,
    AiAudit,
    AiImprove,
    AiWorkflowDesign,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionStatus {
    Running,
    Succeeded,
    Blocked,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEvent {
    pub id: String,
    pub timestamp: String,
    pub phase: String,
    pub kind: String,
    pub title: String,
    pub detail: String,
    pub status: String,
    pub duration_ms: Option<u64>,
    pub exit_code: Option<i32>,
}

/// AI モデル選択。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelChoice {
    #[default]
    Default,
    Sonnet,
    Opus,
    Haiku,
}

impl ModelChoice {
    pub fn cli_alias(self) -> Option<&'static str> {
        match self {
            ModelChoice::Default => None,
            ModelChoice::Sonnet => Some("sonnet"),
            ModelChoice::Opus => Some("opus"),
            ModelChoice::Haiku => Some("haiku"),
        }
    }
}
