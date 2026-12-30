export type StudioView = 'console' | 'editor' | 'topology' | 'doctor' | 'review' | 'loops' | 'context' | 'guardrails' | 'lab' | 'spec' | 'prose' | 'mcp';

export type DiagnosticSeverity = 'blocker' | 'warning' | 'optimization';

export type ContextScope =
  | 'global_root'
  | 'directory_scoped'
  | 'glob_rule'
  | 'imported_doc'
  | 'referenced_doc';

export type HookStage =
  | 'SessionStart'
  | 'UserPromptSubmit'
  | 'PreToolUse'
  | 'PostToolUse'
  | 'SubagentStop'
  | 'Stop';

export const HOOK_STAGES: HookStage[] = [
  'SessionStart',
  'UserPromptSubmit',
  'PreToolUse',
  'PostToolUse',
  'SubagentStop',
  'Stop',
];

export interface ImportRef {
  line: number;
  raw_ref: string;
  resolved_path: string;
  exists: boolean;
  tokens: number;
}

export interface ContextLayer {
  id: string;
  name: string;
  rel_path: string;
  scope: ContextScope;
  path_patterns: string[];
  own_tokens: number;
  effective_tokens: number;
  imports: ImportRef[];
  referenced_docs?: string[];
  extracted_commands: string[];
  soft_rule_count: number;
  summary: string;
  content: string;
}

export interface BundledFile {
  rel_path: string;
  name: string;
  kind: 'script' | 'reference' | 'example';
  language: string;
  executable: boolean;
  size_bytes: number;
  tokens: number;
  content: string;
}

export interface SkillBundle {
  id: string;
  name: string;
  dir_path: string;
  skill_md_path: string;
  description: string;
  allowed_tools: string[];
  body: string;
  raw_content: string;
  frontmatter_tokens: number;
  body_tokens: number;
  scripts: BundledFile[];
  references: BundledFile[];
  examples: BundledFile[];
  referenced_by: string[];
  auto_invocation_disabled: boolean;
}

export interface McpServer {
  id: string;
  name: string;
  source_path: string;
  transport: string;
  command_or_url: string;
  args: string[];
  env_keys: string[];
  estimated_token_overhead: number;
}

export interface ToolPermissionMatrix {
  read: boolean;
  grep: boolean;
  glob: boolean;
  edit: boolean;
  write: boolean;
  bash: boolean;
  bash_scope: string | null;
  mcp_tools: string[];
  unrestricted: boolean;
}

export interface AgentRole {
  id: string;
  name: string;
  rel_path: string;
  description: string;
  model: string;
  tools: string[] | null;
  disallowed_tools: string[];
  permission_matrix: ToolPermissionMatrix;
  referenced_skills: string[];
  referenced_contexts: string[];
  handoff_schema: string | null;
  body: string;
  raw_content: string;
  tokens: number;
}

export interface CommandEntry {
  id: string;
  name: string;
  slash: string;
  rel_path: string;
  description: string;
  argument_hint: string | null;
  referenced_skills: string[];
  referenced_agents: string[];
  referenced_workflows: string[];
  body: string;
  raw_content: string;
  tokens: number;
}

export interface GuardrailHook {
  id: string;
  stage: HookStage;
  index: number;
  matcher: string;
  action_type: string;
  command: string;
  script_path: string | null;
  script_exists: boolean | null;
  script_executable: boolean | null;
  timeout_secs: number | null;
  source_path: string;
  issues: string[];
}

export interface PermissionPolicy {
  source_path: string;
  allow: string[];
  deny: string[];
  ask: string[];
}

export type LoopNodeKind =
  | 'trigger'
  | 'context_prime'
  | 'action_step'
  | 'skill_invoke'
  | 'agent_delegate'
  | 'script_gate'
  | 'critic_gate'
  | 'human_gate'
  | 'end';

export interface LoopNode {
  id: string;
  label: string;
  kind: LoopNodeKind;
  body: string;
  target_ref: string | null;
  command: string | null;
  frame_id: string | null;
  position?: { x: number; y: number } | null;
}

export interface LoopEdge {
  id: string;
  from: string;
  to: string;
  label: string | null;
  is_feedback: boolean;
}

export type ContextIsolationMode = 'fresh_subagent' | 'progress_ledger' | 'shared_window';

export interface LoopFrame {
  id: string;
  label: string;
  node_ids: string[];
  max_iterations: number;
  exit_condition: string;
  context_isolation: ContextIsolationMode;
  progress_file: string;
  escalation_target: string;
}

export interface LoopGraph {
  id: string;
  name: string;
  rel_path: string;
  description: string;
  intro: string;
  nodes: LoopNode[];
  edges: LoopEdge[];
  loop_frames: LoopFrame[];
  compiled_command_path: string | null;
  compiled_gate_script_path: string | null;
  raw_content: string;
}

export interface DetectedScript {
  name: string;
  command: string;
  source: string;
  category: string;
}

export type TopologyLane =
  | 'context_hierarchy'
  | 'entrypoints'
  | 'agents_and_workflows'
  | 'skill_bundles'
  | 'guardrails_and_mcp';

export interface NodeBadge {
  text: string;
  tone: string;
}

export interface TopologyNode {
  id: string;
  label: string;
  subtitle: string;
  lane: TopologyLane;
  entity_kind: string;
  rel_path: string | null;
  tokens: number | null;
  badges: NodeBadge[];
  diagnostic_severity: DiagnosticSeverity | null;
}

export interface TopologyEdge {
  id: string;
  source: string;
  target: string;
  kind: string;
  label: string;
  broken: boolean;
}

export type SourceState = 'ready' | 'pending' | 'error';

export interface SourceStatus {
  state: SourceState;
  error?: string | null;
}

export interface SourceStatuses {
  core: SourceStatus;
  doctor: SourceStatus;
  mcp: SourceStatus;
  spec: SourceStatus;
  prose: SourceStatus;
  runs: SourceStatus;
  auto_preview: SourceStatus;
}

export type SourceKind = 'core' | 'doctor' | 'mcp' | 'spec' | 'prose' | 'run';

export type AutoExclusionReason =
  | 'sample_excluded'
  | 'needs_human_judgment'
  | 'permission_or_guardrail'
  | 'mcp_excluded'
  | 'spec_excluded'
  | 'run_excluded'
  | 'unknown_excluded'
  | 'multi_frame_or_missing_frame'
  | 'existing_value_change'
  | 'other_fields_missing'
  | 'limit_mismatch'
  | 'content_mismatch'
  | 'imports_not_preserved'
  | 'not_yet_allowed'
  | 'conflict_or_dirty';

export interface AutoStopConditions {
  max_items: number;
  max_minutes: number;
}

export interface AutoCandidate {
  item_key: string;
  rule_id: string;
  path: string;
  title: string;
  before_sha256: string;
  after_sha256: string;
  verification: string;
  plan: TransactionPlan;
}

export interface AutoExcludedItem {
  item_key: string;
  path: string;
  code: string;
  reason: AutoExclusionReason;
}

export interface AutoPreview {
  dry_run: boolean;
  status: SourceState;
  candidates: AutoCandidate[];
  excluded: AutoExcludedItem[];
  stop_conditions: AutoStopConditions;
}

export type AutoRunStatus = 'running' | 'completed' | 'stopped' | 'failed' | 'interrupted';

export type AutoPhase = 'preparing' | 'applying' | 'verifying' | 'rolling_back' | 'finished';

export type AutoStopReason =
  | 'no_more_candidates'
  | 'user_stopped'
  | 'verification_failed_rolled_back'
  | 'rollback_deferred'
  | 'repeated_failure'
  | 'conflict_or_changed'
  | 'repo_switched'
  | 'max_items_reached'
  | 'max_duration_reached'
  | 'diagnostic_unavailable'
  | 'abnormal_termination';

export type AutoItemStatus =
  | 'resolved'
  | 'needs_human'
  | 'rolled_back'
  | 'rollback_deferred'
  | 'pending'
  | 'unverified';

export interface RollbackConflict {
  rel_path: string;
  reason: string;
  unified_diff: string;
}

export interface ApprovedAutoCandidate {
  item_key: string;
  rule_id: string;
  path: string;
  before_sha256: string;
  after_sha256: string;
  title: string;
  verification: string;
}

export interface AutoCurrentStep {
  item_key: string;
  rule_id: string;
  path: string;
  title: string;
  phase: AutoPhase;
  verification: string;
  snapshot_id?: string | null;
}

export interface AutoStepRecord {
  item_key: string;
  rule_id: string;
  path: string;
  title: string;
  status: AutoItemStatus;
  before_sha256: string;
  after_sha256: string;
  snapshot_id?: string | null;
  verification: string;
  detail?: string | null;
  rollback_conflicts?: RollbackConflict[];
}

export interface AutoRunRecord {
  id: string;
  repo_root: string;
  status: AutoRunStatus;
  phase: AutoPhase;
  started_at: string;
  finished_at?: string | null;
  stop_reason?: AutoStopReason | null;
  stop_detail?: string | null;
  stop_requested: boolean;
  limits: AutoStopConditions;
  planned_count: number;
  remaining_count: number;
  current_item?: AutoCurrentStep | null;
  items: AutoStepRecord[];
  unverified_acknowledged: boolean;
}

export interface AutoStatusResponse {
  repo_root: string;
  active_run?: AutoRunRecord | null;
  latest_run?: AutoRunRecord | null;
  history: AutoRunRecord[];
  unverified_record?: AutoRunRecord | null;
}

export interface Improvement {
  key: string;
  diagnostic_id: string | null;
  preview: boolean;
  rule_id: string | null;
  sources: SourceKind[];
  code?: string | null;
  title?: string | null;
  detail?: string | null;
  path: string;
  field: string | null;
  line: number | null;
  priority: 'critical' | 'warning' | 'improvement' | 'unknown';
  reach: 'root' | 'multiple' | 'local';
  is_new: boolean;
  sample: boolean;
  stale: boolean;
  auto_eligible: boolean;
  auto_exclusion?: AutoExclusionReason | null;
  mcp_selection?: McpSelection | null;
  run_id?: string | null;
}

export interface Overview {
  scan_generation: number;
  graph: HarnessGraph;
  doctor: import('./doctor/types').DoctorReport | null;
  doctor_error: string | null;
  sources: SourceStatuses;
  items: Improvement[];
  auto_preview: AutoPreview;
}

export interface Diagnostic {
  broken_import?: ImportRef;
  id: string;
  code: string;
  severity: DiagnosticSeverity;
  category: string;
  title: string;
  detail: string;
  target_node_id: string | null;
  file_path: string | null;
  quick_fix_id: string | null;
  quick_fix_label: string | null;
}

export interface SoftRule {
  id: string;
  source_path: string;
  line_number: number;
  text: string;
  kind: 'forbid_edit_path' | 'forbid_read_secret' | 'require_command_before_stop' | 'convention';
  target_pattern: string | null;
  enforced: boolean;
  enforced_by: string | null;
  suggested_stage: HookStage;
}

export interface ContextDuplicationReport {
  agents_md_path: string;
  claude_md_path: string;
  overlap_ratio: number;
  duplicated_lines: string[];
  only_in_agents: string[];
  only_in_claude: string[];
  already_imports_agents: boolean;
}

export interface HarnessGraph {
  repo_root: string;
  repo_name: string;
  git_branch: string | null;
  scanned_at: string;
  always_on_tokens: number;
  token_budget: number;
  contexts: ContextLayer[];
  skills: SkillBundle[];
  mcps: McpServer[];
  agents: AgentRole[];
  commands: CommandEntry[];
  hooks: GuardrailHook[];
  permissions: PermissionPolicy;
  workflows: LoopGraph[];
  detected_scripts: DetectedScript[];
  topology_nodes: TopologyNode[];
  topology_edges: TopologyEdge[];
  diagnostics: Diagnostic[];
  soft_rules: SoftRule[];
  duplication: ContextDuplicationReport | null;
}

export interface SimulatedContextLayer {
  order: number;
  phase: string;
  label: string;
  rel_path: string;
  tokens: number;
  reason: string;
  exists: boolean;
}

export interface ContextSimulationResult {
  target_path: string;
  task_prompt: string;
  total_tokens: number;
  token_budget: number;
  layers: SimulatedContextLayer[];
  triggered_skills: string[];
  warnings: string[];
}

export interface PlannedFileChange {
  rel_path: string;
  operation: 'create' | 'update' | 'delete';
  new_content: string;
  old_content: string | null;
  unified_diff: string;
  executable: boolean;
  validation_warnings: string[];
}

export type McpClient = 'claude' | 'codex' | 'gemini';
export interface McpRow {
  name: string;
  present: McpClient[];
  status: 'aligned' | 'missing' | 'conflict' | 'review';
  transport: 'stdio' | 'http' | null;
  issue: 'private' | 'invalid' | 'custom' | 'name' | 'command' | 'arguments' | 'endpoint' | 'transport' | null;
}
export interface McpReport {
  revision: string;
  clients: McpClient[];
  rows: McpRow[];
}
export interface McpSelection {
  revision: string;
  clients: McpClient[];
  additions: { client: McpClient; name: string }[];
}

export interface TransactionPlan {
  mcp?: McpSelection;
  id: string;
  title: string;
  description: string;
  changes: PlannedFileChange[];
}

/** Diff プレビューから作成した PR の結果。 */
export interface CreatePrResult {
  url: string;
  branch: string;
  base: string;
  committed_files: string[];
}

export interface SnapshotMeta {
  id: string;
  created_at: string;
  title: string;
  files: string[];
}

export interface TraceEvent {
  id: string;
  timestamp: string;
  phase: string;
  kind: string;
  title: string;
  detail: string;
  status: string;
  duration_ms: number | null;
  exit_code: number | null;
}

export interface ExecutionRun {
  id: string;
  kind: 'hook_test' | 'workflow_dry_run' | 'ai_audit' | 'ai_improve' | 'ai_workflow_design';
  title: string;
  status: 'running' | 'succeeded' | 'blocked' | 'failed';
  started_at: string;
  finished_at: string | null;
  duration_ms: number;
  events: TraceEvent[];
  proposed_plan: TransactionPlan | null;
  metadata: Record<string, string>;
}

export interface HookTestResult {
  run: ExecutionRun;
  verdict: string;
  outcome: import('./workbench/harnessTests').Outcome;
  outcome_reason: string;
  exit_code: number;
  stdout: string;
  stderr: string;
  payload_sent: string;
  hints: string[];
}

export interface AiPreflightStatus {
  available: boolean;
  binary_path: string | null;
  version: string | null;
  issue: string | null;
}
