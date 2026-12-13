// Prose Studio（rubicon による Markdown 仕様書エディタ）の型定義
// Rust 側 `hc_prose` のシリアライズ形式と 1 対 1 で対応する。

export interface ProseRange {
  /** UTF-16 オフセット */
  from: number;
  to: number;
  line: number;
  col: number;
}

export type Severity = 'error' | 'warning' | 'note';

export interface ProseDiagnostic {
  code: string;
  severity: Severity;
  message: string;
  range: ProseRange;
  family: string;
  title: string;
  label?: string;
  help?: string;
  notes?: string[];
  related?: Array<{ line: number; message: string; range: ProseRange }>;
  requirement?: string;
}

export type Verification = 'proved' | 'checked' | 'traced' | 'none';
export type VerdictStatus = 'proved' | 'bounded' | 'failed' | 'skipped';

export interface OutlineNode {
  kind: 'section' | 'requirement' | 'decision' | 'machine' | 'scenario';
  name: string;
  detail?: string;
  line: number;
  end_line: number;
  status?: string;
  errors: number;
  warnings: number;
  children?: OutlineNode[];
}

export interface Token {
  kind: 'modal' | 'req' | 'ref';
  from: number;
  to: number;
  value: string;
  flag?: boolean;
}

export interface DomainView {
  kind: 'enum' | 'int' | 'bool' | 'str';
  values?: string[];
  min?: number;
  max?: number;
}

export interface DecisionInsight {
  index: number;
  name: string;
  first_row_line: number;
  last_row_line: number;
  evaluable: boolean;
  domains: DomainView[];
  partitions: number;
  truncated: boolean;
  missing: string[][];
  missing_total: number;
  missing_rows_markdown?: string[];
  ambiguous: Array<{ inputs: string[]; rows: number[] }>;
  ambiguous_total: number;
  row_coverage: number[];
}

export interface MachineInsight {
  index: number;
  name: string;
  initial?: string;
  reachable: string[];
  unreachable: string[];
  dead_ends: string[];
  nondeterministic: Array<[string, string]>;
  depth: Record<string, number>;
}

// ---- rubicon IR（rubicon.spec/v1）の利用する部分 ----

export type Pattern =
  | { kind: 'any' }
  | { kind: 'int'; value: number }
  | { kind: 'bool'; value: boolean }
  | { kind: 'enum'; label: string; ident: string }
  | { kind: 'str'; value: string }
  | { kind: 'range'; min?: number; max?: number }
  | { kind: 'alt'; of: Pattern[] }
  | { kind: 'expr'; source: string };

export type Cell = Pattern & { raw: string };

export interface Column {
  label: string;
  ident: string;
  type: string;
  unit?: string;
}

export interface Verdict {
  status: VerdictStatus;
  detail?: string;
}

export interface Decision {
  name: string;
  ident: string;
  line: number;
  requirement?: string;
  inputs: Column[];
  outputs: Column[];
  rows: Array<{ line: number; inputs: Cell[]; outputs: Cell[] }>;
  policy: string;
  verdict?: Verdict;
}

export interface Variant {
  label: string;
  ident: string;
}

export interface Transition {
  from: string;
  event: string;
  event_ident: string;
  to: string;
  guard?: string;
  line: number;
}

export interface Machine {
  name: string;
  ident: string;
  line: number;
  requirement?: string;
  state_type: string;
  states: Variant[];
  initial?: string;
  terminal: string[];
  transitions: Transition[];
  source: 'table' | 'mermaid';
  verdict?: Verdict;
}

export interface Requirement {
  id: string;
  title?: string;
  text: string;
  strength?: 'must' | 'must_not' | 'should' | 'should_not' | 'may';
  keyword?: string;
  section?: number;
  line: number;
  end_line: number;
  rationale?: string[];
  hints?: string[];
  traces?: string[];
  depends?: string[];
  priority?: string;
  binds?: string[];
  checks?: number[];
  decisions?: number[];
  machines?: number[];
  constraints?: number[];
  scenarios?: number[];
  verification: Verification;
}

export interface Statement {
  text: string;
  strength: string;
  keyword: string;
  line: number;
}

export interface Term {
  term: string;
  aliases?: string[];
  definition: string;
  line: number;
}

export interface TypeDef {
  name: string;
  ident: string;
  kind: 'enum' | 'int' | 'bool';
  variants?: Variant[];
  min?: number;
  max?: number;
  line: number;
  origin: 'declared' | 'inferred' | 'constraint';
}

export interface Bound {
  value: number;
  inclusive: boolean;
}

export interface Constraint {
  subject: string;
  key: string;
  lower?: Bound;
  upper?: Bound;
  unit?: string;
  canonical_unit?: string;
  text: string;
  line: number;
  requirement?: string;
}

export interface ExampleTable {
  name?: string;
  line: number;
  tags?: string[];
  headers: string[];
  rows: Array<{ line: number; cells: string[] }>;
}

export interface Scenario {
  name?: string;
  line: number;
  requirement?: string;
  outline?: boolean;
  rule?: string;
  tags?: string[];
  given: string[];
  when: string[];
  then: string[];
  examples?: ExampleTable[];
}

export interface Section {
  anchor: string;
  title: string;
  level: number;
  line: number;
  parent?: number;
}

export interface Reference {
  from?: string;
  target: string;
  kind: 'requirement' | 'anchor';
  line: number;
  resolved: boolean;
}

export interface Embedded {
  requirement?: string;
  source: string;
  line: number;
  kind: 'inline' | 'block';
  scope: string;
  formal: boolean;
}

export interface Metrics {
  requirements: number;
  by_strength: Record<string, number>;
  normative: number;
  unidentified: number;
  decisions: number;
  machines: number;
  constraints: number;
  scenarios: number;
  terms: number;
  verification: { proved: number; checked: number; traced: number; none: number };
  coverage: number;
}

export interface SpecIR {
  schema: string;
  source: { path: string; sha256: string; lines: number };
  meta: {
    name: string;
    title?: string;
    tier: string;
    lang: 'en' | 'ja';
    version?: string;
    protect: string[];
    trace: string[];
    min_coverage?: number;
    gate?: string;
    disable: string[];
  };
  sections: Section[];
  glossary: Term[];
  types: TypeDef[];
  requirements: Requirement[];
  statements: Statement[];
  decisions: Decision[];
  machines: Machine[];
  constraints: Constraint[];
  scenarios: Scenario[];
  references: Reference[];
  embedded: Embedded[];
  metrics: Metrics;
}

export interface ProseAnalysis {
  ok: boolean;
  lang: 'en' | 'ja';
  diagnostics: ProseDiagnostic[];
  counts: { errors: number; warnings: number; notes: number };
  spec: SpecIR;
  outline: OutlineNode[];
  decisions: DecisionInsight[];
  machines: MachineInsight[];
  tokens: Token[];
  requirement_issues: Record<string, [number, number]>;
  suppressed: number;
  stats: { lines: number; bytes: number; elapsed_us: number; rubicon_version: string; gate_lines: number };
}

export interface ProseFileInfo {
  path: string;
  bytes: number;
  writable: boolean;
}

export interface FileHealth {
  path: string;
  errors: number;
  warnings: number;
  coverage: number;
  requirements: number;
  lang: 'en' | 'ja';
}

export interface ProseTemplate {
  id: string;
  title: string;
  description: string;
  lang: 'en' | 'ja';
  file_name: string;
  text: string;
}

export interface RuleInfo {
  code: string;
  severity: Severity;
  title_en: string;
  title_ja: string;
  why_en: string;
  why_ja: string;
  bad: string;
  good: string;
}

export interface SceneInfo {
  id: string;
  label: string;
  ext: string;
}

export interface SceneOut {
  scene: string;
  text: string;
  source_map?: number[];
}

export interface CompatChange {
  code: string;
  impact: 'breaking' | 'warning' | 'compatible' | string;
  subject: string;
  message: string;
  old_line?: number;
  new_line?: number;
  detail?: string;
  help?: string;
}

export interface CompatReport {
  schema: string;
  old_path: string;
  new_path: string;
  compatible: boolean;
  breaking: number;
  warnings: number;
  additive: number;
  changes: CompatChange[];
}

export interface GateCheck {
  kind: string;
  label: string;
  line: number;
  md_line?: number;
  status: 'pass' | 'fail' | 'warn' | 'skip' | string;
  advisory: boolean;
  summary: string;
  hint: string;
  findings: Array<{ file?: string; line?: number; column?: number; message: string; snippet?: string }>;
  omitted_findings: number;
}

export interface GateRun {
  report: {
    passed: boolean;
    gate: string;
    counts: { pass: number; fail: number; warn: number; skip: number };
    duration_ms: number;
    requirements: Array<{
      id?: string;
      title?: string;
      line: number;
      md_line?: number;
      synthetic: boolean;
      status: string;
      checks: GateCheck[];
    }>;
  };
  skipped_exec: string[];
}

export interface ProseOptions {
  lang?: 'en' | 'ja';
  no_formal?: boolean;
}
