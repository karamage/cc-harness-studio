export type HarnessRole =
  | 'instruction'
  | 'rule'
  | 'skill'
  | 'agent'
  | 'command'
  | 'hook'
  | 'mcp'
  | 'workflow'
  | 'spec'
  | 'harness';

export interface HarnessFile {
  path: string;
  role: HarnessRole;
  tokens: number;
  writable: boolean;
  bundle: string | null;
  link_to: string | null;
  git: string | null;
}

export interface FileListing {
  files: HarnessFile[];
  others: string[];
  others_truncated: boolean;
}

export interface FileView {
  path: string;
  content: string;
  writable: boolean;
  language: string;
  exists: boolean;
}

export interface SearchHit {
  path: string;
  line: number;
  text: string;
  ranges: [number, number][];
}

export interface FileWrite {
  path: string;
  content: string;
  /** 編集を始めた時点の内容。null は新規作成 */
  base?: string | null;
}

export interface ProposedEdit {
  path: string;
  old_content: string | null;
  new_content: string;
  error: string | null;
}

export type ComposerEvent =
  | { type: 'text'; text: string }
  | { type: 'tool'; name: string; target: string }
  | { type: 'editing'; path: string }
  | { type: 'edits'; edits: ProposedEdit[] }
  | { type: 'replacement'; text: string }
  | { type: 'done'; duration_ms: number }
  | { type: 'error'; message: string };

export interface Selection {
  path: string;
  from_line: number;
  to_line: number;
  text: string;
}

export interface ComposerRequest {
  mode: 'ask' | 'edit' | 'inline';
  prompt: string;
  history?: { role: 'user' | 'assistant'; text: string }[];
  files?: { path: string; content: string }[];
  selection?: Selection | null;
}

/** 改善一覧から作る、行に結び付いた指摘。 */
export interface Problem {
  key: string;
  path: string;
  line: number | null;
  severity: 'error' | 'warning' | 'info';
  title: string;
  detail: string;
  code: string;
  fixable: boolean;
}
