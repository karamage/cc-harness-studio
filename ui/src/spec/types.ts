// meta-lang 解析エンジン（crates/hc-spec）が返す JSON の型定義

export interface SpecRange {
  from: number;
  to: number;
  line: number;
  col: number;
  end_line: number;
  end_col: number;
}

export type SpecSeverity = 'error' | 'warning';

export interface SpecDiagnostic {
  severity: SpecSeverity;
  code: string;
  message: string;
  range: SpecRange;
  label?: string;
  secondary?: [SpecRange, string];
  help?: string;
  notes?: string[];
  doc_url: string;
}

export type OutlineKind =
  | 'spec'
  | 'include'
  | 'let'
  | 'type'
  | 'fn'
  | 'law'
  | 'decision'
  | 'machine'
  | 'field'
  | 'invariant'
  | 'property'
  | 'reachable'
  | 'transition'
  | 'action'
  | 'adr'
  | 'component'
  | 'waive'
  | 'req'
  | 'check';

export interface OutlineNode {
  kind: OutlineKind;
  name: string;
  detail?: string;
  range: SpecRange;
  selection: SpecRange;
  children?: OutlineNode[];
}

export interface DecisionRowView {
  inputs: string[];
  output: string;
  range: SpecRange;
  line: number;
}

export interface DecisionTableView {
  name: string;
  req_id?: string;
  doc?: string;
  params: [string, string][];
  ret_ty: string;
  policy: 'disjoint' | 'first_match';
  header: string[];
  out_header?: string;
  table_range: SpecRange;
  indent: string;
  rows: DecisionRowView[];
  range: SpecRange;
  bound: boolean;
}

export interface DecisionProof {
  name: string;
  req_id?: string;
  doc?: string;
  params: [string, string][];
  ret_ty: string;
  row_count: number;
  combinations_proved: number;
  policy: string;
  verdict: string;
  vectors: Array<{ row_index: number; row_line: number; args: [string, unknown][]; expected: unknown }>;
  range: SpecRange;
}

export interface StateNodeView {
  id: number;
  label: string;
  depth: number;
  terminal: boolean;
  fields: Record<string, string>;
}

export interface StateEdgeView {
  from: number;
  to: number;
  label: string;
}

export interface TraceStep {
  action: string;
  args: [string, unknown][];
  expect_ok: boolean;
  expected_state?: Record<string, unknown> | null;
  note?: string | null;
}

export interface ConformanceTrace {
  label: string;
  steps: TraceStep[];
}

export interface MarkovSummary {
  absorbing: boolean;
  terminal_probs: [string, number][];
  costs: Array<{ name: string; mean: number; p50?: number | null; p95?: number | null; p99?: number | null }>;
  expects_proved: string[];
}

export interface MachineProof {
  name: string;
  req_id?: string;
  doc?: string;
  verdict: string;
  reachable_states: number;
  transitions_explored: number;
  max_depth_reached: number;
  exhaustive: boolean;
  bounds: string[];
  invariants: string[];
  liveness: string[];
  transitions: string[];
  reachables: Array<{ name: string; steps: number }>;
  actions_reachable: string[];
  actions_declared: string[];
  deadlocks_checked: boolean;
  threads: number | null;
  crashes: boolean;
  symmetry_reduced: boolean;
  state_fields: [string, string][];
  init_state: Record<string, unknown>;
  graph?: { states: StateNodeView[]; edges: StateEdgeView[] };
  diagram: { initial: string; terminals: string[]; edges: Array<{ from: string; to: string; action: string }> };
  traces: ConformanceTrace[];
  markov?: MarkovSummary;
  range: SpecRange;
}

export interface LawProof {
  name: string;
  title?: string | null;
  req_id?: string | null;
  instances_checked: number;
  exhaustive: boolean;
}

export interface ProofView {
  summary: string;
  types_checked: number;
  functions_checked: number;
  duration_us: number;
  laws: LawProof[];
  decisions: DecisionProof[];
  machines: MachineProof[];
}

export interface ComponentView {
  id: string;
  title?: string;
  doc?: string;
  parent?: string;
  external: boolean;
  owns: { include: string[]; exclude?: string[] };
  packages?: string[];
  uses?: string[];
  forbids?: Array<{ target: string; per?: string[]; reason?: string; line: number }>;
  lock_symbols?: Array<{ symbol: string; file?: string; line: number }>;
  lock_labels?: string[];
  verified_by?: string[];
  line: number;
}

export interface AdrView {
  id: string;
  title: string;
  statement?: string;
  rationale?: string;
  rejected?: Array<{ slug: string; reason: string }>;
  governs?: string[];
  status: string;
  line: number;
}

export interface WaiverView {
  target: string;
  reason: string;
  expires?: string;
  line: number;
}

export interface RequirementView {
  id: string | null;
  title: string | null;
  doc: string | null;
  line: number;
  synthetic: boolean;
  adrs: string[];
  checks: Array<{ label: string; kind: string; advisory: boolean; executes: boolean }>;
}

export interface ArchitectureView {
  gate: string;
  tier: string;
  protected: string[];
  components: ComponentView[] | null;
  adrs: AdrView[] | null;
  waivers: WaiverView[] | null;
  requirements: RequirementView[];
}

export interface SymbolInfo {
  name: string;
  kind: 'type' | 'variant' | 'function' | 'component' | 'adr' | 'req' | 'machine' | 'field';
  detail?: string;
}

export interface SpecAnalysis {
  ok: boolean;
  diagnostics: SpecDiagnostic[];
  counts: { errors: number; warnings: number };
  outline: OutlineNode[];
  tables: DecisionTableView[];
  proof?: ProofView;
  architecture?: ArchitectureView;
  symbols: SymbolInfo[];
  stats: { lines: number; bytes: number; elapsed_us: number; meta_lang_version: string };
}

export interface SpecFileInfo {
  path: string;
  bytes: number;
}

export interface SpecTemplate {
  id: string;
  title: string;
  description: string;
  file_name: string;
  text: string;
}

export type GateStatus = 'pass' | 'fail' | 'warn' | 'skip';

export interface GateFinding {
  file?: string;
  line?: number;
  column?: number;
  message: string;
  snippet?: string;
}

export interface GateCheckReport {
  kind: string;
  label: string;
  line: number;
  status: GateStatus;
  advisory: boolean;
  summary: string;
  hint: string;
  adrs?: Array<{ id: string; title: string; rationale?: string; rejected?: Array<{ slug: string; reason: string }> }>;
  waived_by?: string;
  findings: GateFinding[];
  omitted_findings: number;
}

export interface GateReport {
  passed: boolean;
  counts: { pass: number; fail: number; warn: number; skip: number };
  duration_ms: number;
  base: string;
  requirements: Array<{
    id: string | null;
    title: string | null;
    line: number;
    synthetic: boolean;
    status: GateStatus;
    checks: GateCheckReport[];
  }>;
}

export interface GateRun {
  report: GateReport;
  skipped_exec: string[];
}

export interface FileContract {
  file: string;
  exists: boolean;
  protected: boolean;
  owner?: string;
  owner_doc?: string;
  layer?: [number, string];
  uses: string[];
  must_not_import: Array<{ target: string; source: string; adrs?: string[]; reason?: string }>;
  rules: string[];
  locked_anchors: Array<{ kind: string; name: string; status: 'matched' | 'changed' | 'unlocked' | 'missing'; line?: number }>;
  verifiers: string[];
  adrs: Array<{ id: string; title: string; statement?: string; rationale?: string; rejected?: Array<{ slug: string; reason: string }> }>;
  verify_command: string;
}

export interface ExportTarget {
  id: string;
  label: string;
  ext: string;
}
